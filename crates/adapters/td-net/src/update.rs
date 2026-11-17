//! Release channel of the update server (`<base>/<channel>.json`, `<base>/v<version>/SHA256SUMS`) and verified downloads.

use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use td_domain::{DomainError, Result};
use tokio::io::AsyncWriteExt;

use crate::{USER_AGENT, root_cause};

const MANIFEST_TIMEOUT: Duration = Duration::from_secs(20);
/// The Windows installer is ~10 MB; slow links get a generous limit.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// What a channel points to: the version and one download URL per platform key (`windows`, `linux_amd64`...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub download: Option<String>,
}

/// Only https, except loopback (tests and a local mirror).
pub fn check_update_url(raw: &str) -> Result<url::Url> {
    let url = crate::check_scheme(raw)?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if url.scheme() != "https" && !local {
        return Err(DomainError::invalid(format!(
            "El servidor de actualizaciones debe usar https: {raw}"
        )));
    }
    Ok(url)
}

fn client(timeout: Duration) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .build()
        .map_err(|e| DomainError::internal(format!("cliente HTTP: {e}")))
}

async fn get(client: &reqwest::Client, url: &str) -> Result<reqwest::Response> {
    let resp = client
        .get(url)
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .map_err(|e| {
            DomainError::unavailable(format!("No se pudo consultar {url}: {}", root_cause(&e)))
        })?;
    if !resp.status().is_success() {
        return Err(DomainError::unavailable(format!(
            "{url} respondió {}",
            resp.status().as_u16()
        )));
    }
    Ok(resp)
}

/// Reads `<base>/<channel>.json` and the download of `platform` (absent when that platform has none).
pub async fn fetch_release(base: &str, channel: &str, platform: &str) -> Result<Release> {
    if !matches!(channel, "latest" | "beta") {
        return Err(DomainError::invalid(format!(
            "Canal no soportado: {channel} (latest|beta)"
        )));
    }
    let url = format!("{}/{channel}.json", base.trim_end_matches('/'));
    check_update_url(&url)?;
    let body = get(&client(MANIFEST_TIMEOUT)?, &url)
        .await?
        .text()
        .await
        .map_err(|e| DomainError::unavailable(format!("{url}: {}", root_cause(&e))))?;
    parse_release(&body, platform)
}

pub fn parse_release(body: &str, platform: &str) -> Result<Release> {
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| DomainError::invalid(format!("Manifiesto de versión inválido: {e}")))?;
    let version = json["version"]
        .as_str()
        .map(|v| v.trim().trim_start_matches('v').to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| DomainError::invalid("El manifiesto no tiene \"version\""))?;
    let download = json["downloads"][platform].as_str().map(str::to_string);
    Ok(Release { version, download })
}

/// Expected SHA-256 of `file` in a `SHA256SUMS` listing (`<hex>  <name>`, as `sha256sum` writes it).
pub fn expected_sha256(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file && hash.len() == 64)
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Downloads `url` to `dest` and checks it against the `SHA256SUMS` next to it; `dest` is removed on mismatch.
pub async fn download_verified(url: &str, dest: &Path) -> Result<()> {
    let parsed = check_update_url(url)?;
    let file = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|f| !f.is_empty())
        .ok_or_else(|| DomainError::invalid(format!("URL de descarga sin archivo: {url}")))?
        .to_string();
    let sums_url = parsed
        .join("SHA256SUMS")
        .map_err(|e| DomainError::invalid(format!("{url}: {e}")))?;

    let http = client(DOWNLOAD_TIMEOUT)?;
    let sums = get(&http, sums_url.as_str())
        .await?
        .text()
        .await
        .map_err(|e| DomainError::unavailable(format!("{sums_url}: {}", root_cause(&e))))?;
    let expected = expected_sha256(&sums, &file).ok_or_else(|| {
        DomainError::invalid(format!("{file} no figura en {sums_url}: no se instala"))
    })?;

    let mut resp = get(&http, url).await?;
    let mut out = tokio::fs::File::create(dest)
        .await
        .map_err(|e| DomainError::internal(format!("{}: {e}", dest.display())))?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| DomainError::unavailable(format!("{url}: {}", root_cause(&e))))?
    {
        hasher.update(&chunk);
        out.write_all(&chunk)
            .await
            .map_err(|e| DomainError::internal(format!("{}: {e}", dest.display())))?;
    }
    out.flush()
        .await
        .map_err(|e| DomainError::internal(format!("{}: {e}", dest.display())))?;
    drop(out);

    let got: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if got != expected {
        let _ = tokio::fs::remove_file(dest).await;
        return Err(DomainError::invalid(format!(
            "{file}: el SHA-256 no coincide con SHA256SUMS (esperado {expected}, obtenido {got})"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_manifest_written_by_manifest_sh() {
        let body = r#"{"version": "v2.1.0", "release_date": "2026-11-17",
            "downloads": {"windows": "https://sign.stella.org.pe/v2.1.0/tramitedoc-agent-windows-setup.exe"}}"#;
        let r = parse_release(body, "windows").unwrap();
        assert_eq!(r.version, "2.1.0");
        assert!(r.download.unwrap().ends_with("windows-setup.exe"));
        assert_eq!(parse_release(body, "linux_amd64").unwrap().download, None);
        assert!(parse_release("{}", "windows").is_err());
    }

    #[test]
    fn finds_hashes_in_sha256sums() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  tramitedoc-agent.exe\n{}  tramitedoc-agent-windows-setup.exe\n",
            "B".repeat(64)
        );
        assert_eq!(expected_sha256(&sums, "tramitedoc-agent.exe"), Some(h));
        assert_eq!(
            expected_sha256(&sums, "tramitedoc-agent-windows-setup.exe"),
            Some("b".repeat(64))
        );
        assert_eq!(expected_sha256(&sums, "otro"), None);
        assert_eq!(
            expected_sha256("corto  tramitedoc-agent.exe", "tramitedoc-agent.exe"),
            None
        );
    }

    /// Minimal HTTP server: `GET /<path>` answers `routes[path]`, anything else 404.
    async fn serve(routes: Vec<(&'static str, Vec<u8>)>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let body = routes
                        .iter()
                        .find(|(p, _)| *p == path)
                        .map(|(_, b)| b.clone());
                    let head = match &body {
                        Some(b) => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()),
                        None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
                    };
                    let _ = sock.write_all(head.as_bytes()).await;
                    if let Some(b) = body {
                        let _ = sock.write_all(&b).await;
                    }
                });
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[tokio::test]
    async fn download_checks_the_published_hash() {
        let payload = b"binario nuevo".to_vec();
        let good: String = Sha256::digest(&payload)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let base = serve(vec![
            (
                "/v2/SHA256SUMS",
                format!("{good}  agent\n{}  bad\n", "0".repeat(64)).into_bytes(),
            ),
            ("/v2/agent", payload.clone()),
            ("/v2/bad", payload.clone()),
            ("/v2/missing", payload.clone()),
        ])
        .await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("dl");

        download_verified(&format!("{base}/v2/agent"), &dest)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), payload);

        let err = download_verified(&format!("{base}/v2/bad"), &dest)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no coincide"), "{err}");
        assert!(!dest.exists(), "un archivo alterado no queda en disco");

        let err = download_verified(&format!("{base}/v2/missing"), &dest)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no figura"), "{err}");
    }

    #[test]
    fn update_url_must_be_https() {
        assert!(check_update_url("https://sign.stella.org.pe/latest.json").is_ok());
        assert!(check_update_url("http://127.0.0.1:9000/latest.json").is_ok());
        assert!(check_update_url("http://sign.stella.org.pe/latest.json").is_err());
        assert!(check_update_url("file:///etc/passwd").is_err());
    }
}
