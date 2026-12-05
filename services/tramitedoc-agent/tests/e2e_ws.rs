//! End-to-end WebSocket: real socket, handshake, Origin and exact format.

mod common;

use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use td_ws::{Dispatcher, ServerConfig, WsServer};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

async fn start(
    origins: &[&str],
) -> (
    SocketAddr,
    tokio::sync::oneshot::Sender<()>,
    common::TestAgent,
) {
    let agent = common::test_agent();
    let cfg = ServerConfig {
        addresses: vec!["127.0.0.1:0".parse().unwrap()],
        allowed_origins: origins.iter().map(|s| s.to_string()).collect(),
        local_only: false,
        bind_attempts: 1,
        bind_retry_delay: Duration::ZERO,
    };
    let server = WsServer::bind(&cfg).await.unwrap();
    let addr = server.local_addrs()[0];
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(server.serve(
        Dispatcher::new(
            agent.app.clone(),
            agent.certs.clone(),
            agent.signing.clone(),
            agent.validation.clone(),
        ),
        async {
            let _ = rx.await;
        },
    ));
    (addr, tx, agent)
}

async fn connect(
    addr: SocketAddr,
    origin: Option<&str>,
) -> Result<
    impl SinkExt<Message>
    + StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
    + Unpin,
    String,
> {
    let mut req = format!("ws://{addr}").into_client_request().unwrap();
    if let Some(o) = origin {
        req.headers_mut().insert("origin", o.parse().unwrap());
    }
    tokio_tungstenite::connect_async(req)
        .await
        .map(|(ws, _)| ws)
        .map_err(|e| e.to_string())
}

#[tokio::test]
async fn health_check_over_socket_uses_python_json_format() {
    let (addr, _stop, agent) = start(&["https://sgd.example"]).await;
    let mut ws = connect(addr, Some("https://sgd.example")).await.unwrap();
    let _ = ws
        .send(Message::text(r#"{"action": "health_check"}"#))
        .await;
    let Some(Ok(Message::Text(reply))) = ws.next().await else {
        panic!("sin respuesta")
    };
    let docs = serde_json::to_string(&agent.docs.display().to_string()).unwrap();
    let platform = td_os::platform::python_platform();
    assert_eq!(
        reply.as_str(),
        format!(
            r#"{{"status": "success", "action": "health_check", "version": "0.1.0", "platform": "{platform}", "documents_path": {docs}}}"#
        )
    );
}

#[tokio::test]
async fn responses_keep_request_order_on_a_connection() {
    let (addr, _stop, _agent) = start(&[]).await;
    let mut ws = connect(addr, None).await.unwrap();
    for i in 0..20 {
        let _ = ws
            .send(Message::text(format!(r#"{{"action": "nope-{i}"}}"#)))
            .await;
    }
    for i in 0..20 {
        let Some(Ok(Message::Text(reply))) = ws.next().await else {
            panic!("sin respuesta {i}")
        };
        assert!(
            reply.as_str().ends_with(&format!("nope-{i}\"}}")),
            "{reply}"
        );
    }
}

#[tokio::test]
async fn origin_allowlist() {
    let (addr, _stop, _agent) = start(&["https://sgd.example"]).await;
    let denied = connect(addr, Some("https://evil.example"))
        .await
        .err()
        .expect("debe rechazarse");
    assert!(denied.contains("403"), "{denied}");
    assert!(connect(addr, Some("https://sgd.example")).await.is_ok());
    assert!(
        connect(addr, None).await.is_ok(),
        "clientes sin Origin (no navegadores) se aceptan"
    );
}

#[tokio::test]
async fn empty_allowlist_admits_any_domain() {
    let (addr, _stop, _agent) = start(&[]).await;
    assert!(
        connect(addr, Some("https://sgd.unsch.edu.pe"))
            .await
            .is_ok()
    );
    assert!(
        connect(addr, Some("https://tramite.otra.gob.pe"))
            .await
            .is_ok()
    );
    assert!(connect(addr, Some("http://localhost:1420")).await.is_ok());
    assert!(connect(addr, None).await.is_ok());
}

#[tokio::test]
async fn subdomain_wildcard() {
    let (addr, _stop, _agent) = start(&["https://*.unsch.edu.pe"]).await;
    assert!(
        connect(addr, Some("https://sgd.unsch.edu.pe"))
            .await
            .is_ok()
    );
    let denied = connect(addr, Some("https://evil.example")).await.err();
    assert!(denied.expect("debe rechazarse").contains("403"));
}

#[tokio::test]
async fn accepts_large_messages_up_to_20_mib() {
    let (addr, _stop, agent) = start(&[]).await;
    let mut ws = connect(addr, None).await.unwrap();
    // ~15 MiB of base64 (≈11 MiB PDF), below the 20 MiB limit.
    use base64::Engine;
    let big = base64::engine::general_purpose::STANDARD.encode(vec![7u8; 11 * 1024 * 1024]);
    let msg = format!(
        r#"{{"action": "open_base64_doc", "filename": "grande.pdf", "year": "2020", "data": "{big}"}}"#
    );
    let _ = ws.send(Message::text(msg)).await;
    let Some(Ok(Message::Text(reply))) = ws.next().await else {
        panic!("sin respuesta")
    };
    assert!(
        reply.as_str().contains(r#""status": "success""#),
        "{}",
        &reply.as_str()[..200.min(reply.len())]
    );
    assert_eq!(
        std::fs::metadata(agent.docs.join("2020/grande.pdf"))
            .unwrap()
            .len(),
        11 * 1024 * 1024
    );
}

#[tokio::test]
async fn rejects_path_traversal() {
    let (addr, _stop, _agent) = start(&[]).await;
    let mut ws = connect(addr, None).await.unwrap();
    let _ = ws
        .send(Message::text(
            r#"{"action": "read_file", "filename": "../../etc/passwd", "subfolder": "2020"}"#,
        ))
        .await;
    let Some(Ok(Message::Text(reply))) = ws.next().await else {
        panic!("sin respuesta")
    };
    assert_eq!(
        reply.as_str(),
        r#"{"status": "error", "error": "handler_error", "message": "Ruta no permitida: \"../../etc/passwd\""}"#
    );
}
