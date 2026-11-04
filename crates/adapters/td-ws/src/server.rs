//! Servidor WebSocket.
//!
//! Diferencias de seguridad respecto al agente Python (que escuchaba en
//! `0.0.0.0` y no validaba `Origin`):
//! - escucha solo en loopback (`127.0.0.1` y `::1`) salvo configuración explícita;
//! - si `allowed_origins` no está vacío, rechaza (HTTP 403) los navegadores
//!   cuyo `Origin` no esté en la lista. Los clientes sin `Origin` (programas
//!   locales, no navegadores) se aceptan.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tracing::{info, warn};

use crate::Dispatcher;

/// Igual que `max_size=20 * 1024 * 1024` del agente Python.
pub const MAX_MESSAGE_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub addresses: Vec<SocketAddr>,
    /// Orígenes permitidos (p. ej. `https://sgd.regionayacucho.gob.pe`).
    /// Vacío = se acepta cualquier origen (compatibilidad), con advertencia.
    pub allowed_origins: Vec<String>,
    pub bind_attempts: u32,
    pub bind_retry_delay: Duration,
}

impl ServerConfig {
    pub fn loopback(port: u16) -> Self {
        Self {
            addresses: vec![
                SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port)),
                SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port)),
            ],
            allowed_origins: Vec::new(),
            bind_attempts: 5,
            bind_retry_delay: Duration::from_millis(1500),
        }
    }
}

pub struct WsServer {
    listeners: Vec<TcpListener>,
    origins: Arc<Vec<String>>,
}

impl WsServer {
    /// Abre los sockets. La primera dirección es obligatoria; las demás (p. ej.
    /// `::1` en equipos sin IPv6) se omiten si fallan. Reintenta si el puerto
    /// está ocupado: en Windows, la sesión anterior puede estar liberándolo.
    pub async fn bind(cfg: &ServerConfig) -> std::io::Result<Self> {
        let (first, rest) = cfg.addresses.split_first().expect("al menos una dirección");
        let mut attempt = 1;
        let primary = loop {
            match TcpListener::bind(first).await {
                Ok(l) => break l,
                Err(e) if attempt < cfg.bind_attempts => {
                    warn!(
                        "Puerto {} en uso (posible sesion anterior aun liberandolo), reintentando {attempt}/{}... ({e})",
                        first.port(),
                        cfg.bind_attempts
                    );
                    attempt += 1;
                    tokio::time::sleep(cfg.bind_retry_delay).await;
                }
                Err(e) => return Err(e),
            }
        };
        let mut listeners = vec![primary];
        for addr in rest {
            match TcpListener::bind(addr).await {
                Ok(l) => listeners.push(l),
                Err(e) => warn!("No se pudo escuchar en {addr}: {e}"),
            }
        }
        if cfg.allowed_origins.is_empty() {
            warn!(
                "allowed_origins está vacío: se acepta cualquier origen (configurar para producción)"
            );
        }
        let origins = cfg
            .allowed_origins
            .iter()
            .map(|o| o.trim_end_matches('/').to_ascii_lowercase())
            .collect();
        Ok(Self {
            listeners,
            origins: Arc::new(origins),
        })
    }

    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.listeners
            .iter()
            .filter_map(|l| l.local_addr().ok())
            .collect()
    }

    /// Atiende conexiones hasta que `shutdown` se resuelva.
    pub async fn serve(self, dispatcher: Dispatcher, shutdown: impl Future<Output = ()>) {
        for addr in self.local_addrs() {
            info!("Servidor WebSocket escuchando en {addr}");
        }
        let mut accept = JoinSet::new();
        for listener in self.listeners {
            let (dispatcher, origins) = (dispatcher.clone(), self.origins.clone());
            accept.spawn(async move {
                let mut connections = JoinSet::new();
                loop {
                    match listener.accept().await {
                        Ok((stream, peer)) => {
                            connections.spawn(handle_connection(
                                stream,
                                peer,
                                dispatcher.clone(),
                                origins.clone(),
                            ));
                        }
                        Err(e) => warn!("Error aceptando conexión: {e}"),
                    }
                }
            });
        }
        shutdown.await;
        accept.shutdown().await;
    }
}

async fn handle_connection(
    stream: TcpStream,
    peer: SocketAddr,
    dispatcher: Dispatcher,
    origins: Arc<Vec<String>>,
) {
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES));
    // La firma del callback la fija tungstenite.
    #[allow(clippy::result_large_err)]
    let check_origin = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if origin_allowed(&origins, origin) {
            Ok(resp)
        } else {
            warn!("Conexión rechazada de {peer}: origen no permitido {origin:?}");
            let mut deny = ErrorResponse::new(Some("Origen no permitido".into()));
            *deny.status_mut() = StatusCode::FORBIDDEN;
            Err(deny)
        }
    };
    let ws =
        match tokio_tungstenite::accept_hdr_async_with_config(stream, check_origin, Some(config))
            .await
        {
            Ok(ws) => ws,
            Err(e) => {
                warn!("Handshake WebSocket fallido ({peer}): {e}");
                return;
            }
        };
    info!("Nueva conexión WebSocket: {peer}");
    let (mut tx, mut rx) = ws.split();
    // Secuencial por conexión, como el agente Python: las respuestas salen en orden.
    while let Some(msg) = rx.next().await {
        let text = match msg {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => continue, // binario, ping, pong: se ignoran
        };
        let response = dispatcher.handle(text.as_str()).await;
        if tx.send(Message::text(response)).await.is_err() {
            break;
        }
    }
    info!("Conexión cerrada: {peer}");
}

/// Sin lista: todo permitido. Con lista: el `Origin` debe coincidir
/// (sin distinguir mayúsculas ni la `/` final). Sin cabecera `Origin`: permitido.
pub fn origin_allowed(allowed: &[String], origin: Option<&str>) -> bool {
    match origin {
        _ if allowed.is_empty() => true,
        None => true,
        Some(o) => {
            let o = o.trim_end_matches('/').to_ascii_lowercase();
            allowed.contains(&o)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        let list = vec!["https://sgd.gob.pe".to_string()];
        assert!(origin_allowed(&[], Some("https://evil.example")));
        assert!(origin_allowed(&list, Some("https://SGD.gob.pe/")));
        assert!(origin_allowed(&list, None));
        assert!(!origin_allowed(&list, Some("https://evil.example")));
        assert!(!origin_allowed(&list, Some("null")));
    }
}
