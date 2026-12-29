//! Web pages the user allowed: one origin per line in the user's folder. It is read on every use, so deleting a
//! line withdraws the permission without restarting the agent.

use std::path::PathBuf;

use td_domain::ports::{BoxFuture, SitePermissions};
use td_domain::{DomainError, Result};

const HEADER: &str = "# Páginas web que pueden usar el agente de firma, una por línea.\n\
                      # Borre una línea para que el agente vuelva a preguntar.\n";

pub struct FileSites {
    pub path: PathBuf,
}

impl FileSites {
    async fn read(&self) -> Result<String> {
        match tokio::fs::read_to_string(&self.path).await {
            Ok(text) => Ok(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(self.error(&e)),
        }
    }

    fn error(&self, e: &std::io::Error) -> DomainError {
        DomainError::internal(format!("{}: {e}", self.path.display()))
    }
}

fn contains(text: &str, site: &str) -> bool {
    text.lines().any(|l| l.trim() == site)
}

impl SitePermissions for FileSites {
    fn is_allowed<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move { Ok(contains(&self.read().await?, site)) })
    }

    fn ask<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>> {
        Box::pin(crate::confirm::ask_site(site))
    }

    fn allow<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut text = self.read().await?;
            if contains(&text, site) {
                return Ok(());
            }
            if text.is_empty() {
                text = HEADER.into();
            } else if !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(site);
            text.push('\n');
            if let Some(dir) = self.path.parent() {
                tokio::fs::create_dir_all(dir).await.ok();
            }
            // Whole file or nothing: a cut write must not lose the other pages.
            let new = self.path.with_extension("new");
            tokio::fs::write(&new, text)
                .await
                .map_err(|e| self.error(&e))?;
            tokio::fs::rename(&new, &self.path)
                .await
                .map_err(|e| self.error(&e))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn remembers_pages_until_their_line_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let sites = FileSites {
            path: dir.path().join("nuevo/sites.txt"),
        };
        let (a, b) = ("https://sgd.example", "https://otra.example");
        assert!(!sites.is_allowed(a).await.unwrap());
        for site in [a, b, a] {
            sites.allow(site).await.unwrap();
        }
        assert!(sites.is_allowed(a).await.unwrap() && sites.is_allowed(b).await.unwrap());
        // The whole line, not a part of it.
        for other in ["https://sgd.exam", "sgd.example", ""] {
            assert!(!sites.is_allowed(other).await.unwrap(), "{other:?}");
        }

        let text = std::fs::read_to_string(&sites.path).unwrap();
        assert_eq!(text, format!("{HEADER}{a}\n{b}\n"));
        // Edited with Notepad: CRLF and no final line break.
        std::fs::write(&sites.path, format!("# nota\r\n{b}")).unwrap();
        assert!(!sites.is_allowed(a).await.unwrap() && sites.is_allowed(b).await.unwrap());
        sites.allow(a).await.unwrap();
        assert!(sites.is_allowed(a).await.unwrap() && sites.is_allowed(b).await.unwrap());
    }
}
