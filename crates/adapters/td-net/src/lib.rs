//! Network adapters; TLS trusts system + Mozilla roots (like 1.x `certifi` + `load_default_certs()`), proxy from OS or env.

use std::time::Duration;

pub mod revocation;
pub mod sessions;
pub mod tsa;
pub mod tsl;
pub mod update;

use reqwest::StatusCode;
use td_domain::ports::{BoxFuture, Downloader};
use td_domain::{DomainError, Result};

pub const USER_AGENT: &str = "tramitedoc-agent/1.0";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
/// Largest document downloaded.
const MAX_DOWNLOAD_BYTES: usize = 200 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct HttpDownloader {
    client: reqwest::Client,
}

impl HttpDownloader {
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(DOWNLOAD_TIMEOUT)
            .build()
            .map_err(|e| DomainError::internal(format!("cliente HTTP: {e}")))?;
        Ok(Self { client })
    }
}

/// Validates the URL scheme with the same message as 1.x.
pub fn check_scheme(raw: &str) -> Result<url::Url> {
    let scheme = raw
        .split_once(':')
        .map(|(s, _)| s)
        .filter(|s| !s.contains('/'))
        .unwrap_or("");
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(DomainError::invalid(format!(
            "Esquema de URL no permitido: '{scheme}'"
        )));
    }
    url::Url::parse(raw).map_err(|e| DomainError::invalid(format!("URL inválida: {raw} ({e})")))
}

impl Downloader for HttpDownloader {
    fn download<'a>(&'a self, raw_url: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move {
            let url = check_scheme(raw_url)?;
            let resp = self.client.get(url).send().await.map_err(|e| {
                DomainError::unavailable(format!(
                    "No se pudo descargar {raw_url}: {}",
                    root_cause(&e)
                ))
            })?;
            let status = resp.status();
            if status.is_client_error() || status.is_server_error() {
                return Err(DomainError::unavailable(format!(
                    "HTTP Error {}: {}",
                    status.as_u16(),
                    reason(status)
                )));
            }
            if status != StatusCode::OK {
                return Err(DomainError::unavailable(format!(
                    "HTTP {}: {}",
                    status.as_u16(),
                    reason(status)
                )));
            }
            read_body(resp, MAX_DOWNLOAD_BYTES).await.map_err(|e| {
                DomainError::unavailable(format!("No se pudo descargar {raw_url}: {e}"))
            })
        })
    }
}

/// Body of at most `max` bytes: it stops reading there instead of filling the memory first.
pub(crate) async fn read_body(
    mut resp: reqwest::Response,
    max: usize,
) -> std::result::Result<Vec<u8>, String> {
    let too_large = || format!("respuesta demasiado grande (máximo {} MB)", max >> 20);
    let announced = resp.content_length().unwrap_or(0);
    if announced > max as u64 {
        return Err(too_large());
    }
    let mut body = Vec::with_capacity(announced as usize);
    while let Some(chunk) = resp.chunk().await.map_err(|e| root_cause(&e))? {
        if body.len() + chunk.len() > max {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn reason(status: StatusCode) -> &'static str {
    status.canonical_reason().unwrap_or("")
}

pub(crate) fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut cur = e;
    while let Some(next) = cur.source() {
        cur = next;
    }
    cur.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One response of `n` bytes, with or without announcing its size.
    async fn body_of(n: usize, announce: bool, max: usize) -> std::result::Result<usize, String> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let _ = sock.read(&mut [0u8; 2048]).await;
            let length = if announce {
                format!("Content-Length: {n}\r\n")
            } else {
                String::new()
            };
            let head = format!("HTTP/1.1 200 OK\r\n{length}Connection: close\r\n\r\n");
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(&vec![b'x'; n]).await;
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client.get(url).send().await.unwrap();
        read_body(resp, max).await.map(|b| b.len())
    }

    #[tokio::test]
    async fn bodies_are_bounded() {
        for announce in [true, false] {
            assert_eq!(body_of(5000, announce, 5000).await, Ok(5000));
            let error = body_of(5001, announce, 5000).await.unwrap_err();
            assert!(error.contains("demasiado grande"), "{error}");
        }
    }

    #[test]
    fn scheme_messages_match_python() {
        assert!(check_scheme("https://x.pe/a.pdf").is_ok());
        assert!(check_scheme("HTTP://x.pe/a.pdf").is_ok());
        let msg = |u: &str| check_scheme(u).unwrap_err().to_string();
        assert_eq!(msg("ftp://x/a.pdf"), "Esquema de URL no permitido: 'ftp'");
        assert_eq!(
            msg("file:///etc/passwd"),
            "Esquema de URL no permitido: 'file'"
        );
        assert_eq!(msg("/relativo.pdf"), "Esquema de URL no permitido: ''");
    }
}
