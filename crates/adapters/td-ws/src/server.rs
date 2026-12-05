//! WebSocket server; unlike 1.x it binds loopback only. Any web origin is served unless `allowed_origins` restricts them
//! (one installer for every institution, whatever its domain); remote pages still need the user's approval to sign.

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

/// Same as 1.x's `max_size=20 * 1024 * 1024`.
pub const MAX_MESSAGE_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub addresses: Vec<SocketAddr>,
    /// Web origins allowed: empty or `*` = any; `https://sgd.example.gob.pe` or `https://*.gob.pe` (subdomains) restrict them.
    /// Local apps (localhost, Tauri) always pass.
    pub allowed_origins: Vec<String>,
    /// Only local apps (e.g. an unreadable machine policy): ignores `allowed_origins`.
    pub local_only: bool,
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
            local_only: false,
            bind_attempts: 5,
            bind_retry_delay: Duration::from_millis(1500),
        }
    }
}

pub struct WsServer {
    listeners: Vec<TcpListener>,
    origins: Arc<Origins>,
}

/// Which web pages may connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origins {
    /// Any page (the default): the institution's domain needs no configuration.
    Any,
    /// Only these (lowercase, without trailing `/`; `https://*.x` = subdomains of `x`).
    List(Vec<String>),
    /// Only local apps.
    LocalOnly,
}

impl Origins {
    pub fn from_config(allowed: &[String], local_only: bool) -> Self {
        if local_only {
            return Self::LocalOnly;
        }
        let list: Vec<String> = allowed
            .iter()
            .map(|o| o.trim().trim_end_matches('/').to_ascii_lowercase())
            .filter(|o| !o.is_empty())
            .collect();
        if list.is_empty() || list.iter().any(|o| o == "*") {
            Self::Any
        } else {
            Self::List(list)
        }
    }
}

impl WsServer {
    /// Binds the sockets: the first address is required, others (e.g. `::1` without IPv6) are optional; retries busy ports (Windows).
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
        let origins = Origins::from_config(&cfg.allowed_origins, cfg.local_only);
        match &origins {
            Origins::Any => info!("Se aceptan páginas web de cualquier dominio"),
            Origins::List(l) => info!("Páginas web permitidas: {}", l.join(", ")),
            Origins::LocalOnly => warn!("Solo se aceptan apps locales"),
        }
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

    /// Serves connections until `shutdown` resolves.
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
    origins: Arc<Origins>,
) {
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES));
    let seen: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    // The callback signature is fixed by tungstenite.
    #[allow(clippy::result_large_err)]
    let check_origin = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if origin_allowed(&origins, origin) {
            *seen.lock().unwrap() = origin.map(str::to_string);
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
    let origin = seen.into_inner().unwrap_or(None);
    info!("Nueva conexión WebSocket: {peer} (origen {origin:?})");
    let (mut tx, mut rx) = ws.split();
    // Sequential per connection, like 1.x: responses go out in order.
    while let Some(msg) = rx.next().await {
        let text = match msg {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => continue, // binary, ping, pong: ignored
        };
        let response = dispatcher
            .handle_from(origin.as_deref(), text.as_str())
            .await;
        if tx.send(Message::text(response)).await.is_err() {
            break;
        }
    }
    info!("Conexión cerrada: {peer}");
}

/// Local app origins: the Tauri console and pages served from this PC (localhost, 127.0.0.1, ::1, any port).
pub fn is_local_origin(origin: &str) -> bool {
    let o = origin.trim_end_matches('/').to_ascii_lowercase();
    if o == "tauri://localhost" {
        return true;
    }
    let Some(rest) = o
        .strip_prefix("http://")
        .or_else(|| o.strip_prefix("https://"))
    else {
        return false;
    };
    let host = if rest.starts_with('[') {
        rest.split(']')
            .next()
            .map(|h| format!("{h}]"))
            .unwrap_or_default()
    } else {
        rest.split(':').next().unwrap_or_default().to_string()
    };
    matches!(
        host.as_str(),
        "localhost" | "127.0.0.1" | "[::1]" | "tauri.localhost"
    ) && !rest.contains('/')
}

/// No `Origin` (not a browser) or a local app: allowed; a web page per `origins` (case- and trailing-`/`-insensitive).
pub fn origin_allowed(origins: &Origins, origin: Option<&str>) -> bool {
    match origin {
        None => true,
        Some(o) if is_local_origin(o) => true,
        Some(o) => match origins {
            Origins::Any => true,
            Origins::LocalOnly => false,
            Origins::List(list) => {
                let o = o.trim_end_matches('/').to_ascii_lowercase();
                list.iter().any(|p| pattern_matches(p, &o))
            }
        },
    }
}

/// `https://*.gob.pe` matches `https://sgd.gob.pe` and `https://a.b.gob.pe` (not `https://gob.pe`, another scheme or a port).
fn pattern_matches(pattern: &str, origin: &str) -> bool {
    let Some((scheme, suffix)) = pattern.split_once("://*.") else {
        return pattern == origin;
    };
    let Some(host) = origin
        .strip_prefix(scheme)
        .and_then(|r| r.strip_prefix("://"))
    else {
        return false;
    };
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    host.strip_suffix(suffix)
        .and_then(|sub| sub.strip_suffix('.'))
        .is_some_and(|sub| !sub.is_empty() && sub.chars().all(valid) && !sub.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &[&str]) -> Origins {
        Origins::from_config(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>(), false)
    }

    #[test]
    fn any_origin_by_default() {
        let any = list(&[]);
        assert_eq!(any, Origins::Any);
        assert_eq!(list(&["*"]), Origins::Any);
        assert_eq!(list(&["https://a.pe", "*"]), Origins::Any);
        assert!(origin_allowed(&any, Some("https://sgd.unsch.edu.pe")));
        assert!(origin_allowed(
            &any,
            Some("https://tramite.otra-entidad.gob.pe")
        ));
        assert!(origin_allowed(&any, None));
    }

    #[test]
    fn local_only() {
        let local = Origins::from_config(&["*".into()], true);
        assert_eq!(local, Origins::LocalOnly);
        assert!(!origin_allowed(&local, Some("https://evil.example")));
        assert!(origin_allowed(&local, Some("http://localhost:1420")));
        assert!(origin_allowed(&local, Some("tauri://localhost")));
        assert!(origin_allowed(&local, Some("http://127.0.0.1:5173/")));
        assert!(origin_allowed(&local, Some("http://[::1]:8080")));
        assert!(!origin_allowed(
            &local,
            Some("http://localhost.evil.example")
        ));
        assert!(!origin_allowed(
            &local,
            Some("https://evil.example:443@localhost")
        ));
        assert!(origin_allowed(&local, None));
    }

    #[test]
    fn restricted_list() {
        let l = list(&["https://sgd.gob.pe/"]);
        assert!(origin_allowed(&l, Some("https://SGD.gob.pe/")));
        assert!(origin_allowed(&l, None));
        assert!(!origin_allowed(&l, Some("https://evil.example")));
        assert!(!origin_allowed(&l, Some("null")));
    }

    #[test]
    fn subdomain_wildcard() {
        let l = list(&["https://*.unsch.edu.pe"]);
        assert!(origin_allowed(&l, Some("https://sgd.unsch.edu.pe")));
        assert!(origin_allowed(&l, Some("https://a.b.unsch.edu.pe")));
        assert!(!origin_allowed(&l, Some("https://unsch.edu.pe")));
        assert!(!origin_allowed(&l, Some("http://sgd.unsch.edu.pe")));
        assert!(!origin_allowed(&l, Some("https://sgd.unsch.edu.pe:8443")));
        assert!(!origin_allowed(&l, Some("https://evilunsch.edu.pe")));
        assert!(!origin_allowed(
            &l,
            Some("https://sgd.unsch.edu.pe.evil.example")
        ));
    }
}
