//! gRPC de punta a punta: token, SystemService y DesktopService.

mod common;

use td_proto::v1::desktop_service_client::DesktopServiceClient;
use td_proto::v1::system_service_client::SystemServiceClient;
use td_proto::v1::{
    GetInfoRequest, ReadDocumentRequest, SaveDocumentRequest, StoredFile, save_document_request,
};
use tonic::Request;

const TOKEN: &str = "token-de-prueba";

async fn start() -> (String, common::TestAgent) {
    let agent = common::test_agent();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let app = agent.app.clone();
    tokio::spawn(td_grpc::serve(
        listener,
        app,
        TOKEN.into(),
        std::future::pending(),
    ));
    (addr, agent)
}

fn authed<T>(msg: T) -> Request<T> {
    let mut r = Request::new(msg);
    r.metadata_mut()
        .insert("authorization", format!("Bearer {TOKEN}").parse().unwrap());
    r
}

#[tokio::test]
async fn requires_token() {
    let (addr, _agent) = start().await;
    let mut client = SystemServiceClient::connect(addr).await.unwrap();
    let err = client.get_info(GetInfoRequest {}).await.unwrap_err();
    assert_eq!(err.code(), tonic::Code::Unauthenticated);
    let info = client
        .get_info(authed(GetInfoRequest {}))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        (info.mode.as_str(), info.version.as_str()),
        ("agent", "0.1.0")
    );
}

#[tokio::test]
async fn save_then_read_document() {
    let (addr, agent) = start().await;
    let mut client = DesktopServiceClient::connect(addr).await.unwrap();
    let dest = StoredFile {
        subfolder: "TEMP".into(),
        filename: "g.pdf".into(),
    };
    let saved = client
        .save_document(authed(SaveDocumentRequest {
            source: Some(save_document_request::Source::Content(
                b"%PDF-1.7 prueba".to_vec(),
            )),
            destination: Some(dest.clone()),
            open: true,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        saved.path,
        agent.docs.join("TEMP").join("g.pdf").display().to_string()
    );
    assert_eq!(agent.opened.lock().unwrap().len(), 1);

    let doc = client
        .read_document(authed(ReadDocumentRequest { file: Some(dest) }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(doc.document.unwrap().content, b"%PDF-1.7 prueba");

    let missing = StoredFile {
        subfolder: "TEMP".into(),
        filename: "nope.pdf".into(),
    };
    let err = client
        .read_document(authed(ReadDocumentRequest {
            file: Some(missing),
        }))
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::NotFound);

    let escape = StoredFile {
        subfolder: "../..".into(),
        filename: "x".into(),
    };
    let err = client
        .read_document(authed(ReadDocumentRequest { file: Some(escape) }))
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::InvalidArgument);
}
