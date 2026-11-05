//! Adaptadores de red.
//!
//! TLS: raíces del sistema **y** las de Mozilla (webpki), como hacía el agente
//! Python con `certifi` + `load_default_certs()`. En redes del Estado con la
//! actualización de raíces de Windows deshabilitada, el almacén del SO puede
//! estar desactualizado. Proxy: el del sistema (registro en Windows, System
//! Configuration en macOS) o las variables `HTTPS_PROXY`/`HTTP_PROXY`.

use std::time::Duration;

pub mod revocation;
pub mod tsa;
pub mod tsl;
#[cfg(feature = "zitadel")]
pub mod zitadel;

use reqwest::StatusCode;
use td_domain::ports::{BoxFuture, Downloader};
use td_domain::{DomainError, Result};

pub const USER_AGENT: &str = "tramitedoc-agent/1.0";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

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

/// Valida el esquema con el mismo mensaje que el agente Python.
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
            let body = resp.bytes().await.map_err(|e| {
                DomainError::unavailable(format!(
                    "No se pudo descargar {raw_url}: {}",
                    root_cause(&e)
                ))
            })?;
            Ok(body.to_vec())
        })
    }
}

fn reason(status: StatusCode) -> &'static str {
    status.canonical_reason().unwrap_or("")
}

fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut cur = e;
    while let Some(next) = cur.source() {
        cur = next;
    }
    cur.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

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
