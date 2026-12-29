//! Permission per web page: any domain can reach the agent, so the user says once which ones may use it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use td_domain::ports::SitePermissions;
use td_domain::{DomainError, Result};
use tokio::sync::Mutex;
use tracing::{info, warn};

/// After a "no" the page is not asked about again for a while: it can't insist, and a wrong click is not forever.
const ASK_AGAIN: Duration = Duration::from_secs(5 * 60);

/// Longer than any real origin (a host name has at most 253 characters).
const MAX_ORIGIN: usize = 300;

pub(super) struct SiteGate {
    sites: Arc<dyn SitePermissions>,
    /// Held while the dialog is open: one question at a time, and tabs of the same page share the answer.
    answers: Mutex<Answers>,
    ask_again: Duration,
}

#[derive(Default)]
struct Answers {
    /// Allowed but not saved (disk error): valid until the agent restarts.
    granted: HashSet<String>,
    refused: HashMap<String, Instant>,
}

/// `null` (sandboxed frames, local files) is shared by unrelated pages: it can't be given permission.
fn site(origin: &str) -> Result<String> {
    let origin = origin.trim_end_matches('/').to_ascii_lowercase();
    let valid = origin.len() <= MAX_ORIGIN
        && origin.contains("://")
        && origin.chars().all(|c| c.is_ascii_graphic());
    if valid {
        Ok(origin)
    } else {
        Err(DomainError::forbidden(
            "La página no se identifica: no se le puede dar permiso para usar el agente",
        ))
    }
}

impl SiteGate {
    pub(super) fn new(sites: Arc<dyn SitePermissions>) -> Self {
        Self {
            sites,
            answers: Mutex::default(),
            ask_again: ASK_AGAIN,
        }
    }

    async fn saved(&self, site: &str) -> bool {
        self.sites.is_allowed(site).await.unwrap_or_else(|e| {
            warn!("No se pudieron leer los sitios permitidos: {e}");
            false
        })
    }

    /// Whether the page already has permission; never asks.
    pub(super) async fn allowed(&self, origin: &str) -> bool {
        match site(origin) {
            Ok(site) => {
                self.saved(&site).await
                    || self
                        .answers
                        .try_lock()
                        .is_ok_and(|a| a.granted.contains(&site))
            }
            Err(_) => false,
        }
    }

    /// Lets the page through, asking the user the first time.
    pub(super) async fn check(&self, origin: &str) -> Result<()> {
        let site = site(origin)?;
        if self.saved(&site).await {
            return Ok(());
        }
        let mut answers = self.answers.lock().await;
        // Another tab may have asked while this one waited.
        if answers.granted.contains(&site) || self.saved(&site).await {
            return Ok(());
        }
        let refusal = || {
            DomainError::forbidden(format!(
                "No se permitió que {site} use el agente de firma. Para volver a decidir, espere {} minutos y recargue la página",
                self.ask_again.as_secs().div_ceil(60)
            ))
        };
        answers
            .refused
            .retain(|_, at| at.elapsed() < self.ask_again);
        if answers.refused.contains_key(&site) {
            return Err(refusal());
        }
        if !self.sites.ask(&site).await? {
            info!("Sitio rechazado por el usuario: {site}");
            answers.refused.insert(site.clone(), Instant::now());
            return Err(refusal());
        }
        info!("Sitio permitido por el usuario: {site}");
        if let Err(e) = self.sites.allow(&site).await {
            warn!("No se pudo guardar el permiso de {site}, vale hasta reiniciar el agente: {e}");
            answers.granted.insert(site);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use td_domain::ports::BoxFuture;

    use super::*;

    #[derive(Default)]
    struct Fake {
        yes: bool,
        disk_full: bool,
        asked: StdMutex<Vec<String>>,
        saved: StdMutex<Vec<String>>,
    }

    impl SitePermissions for Fake {
        fn is_allowed<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>> {
            Box::pin(async move { Ok(self.saved.lock().unwrap().iter().any(|s| s == site)) })
        }
        fn ask<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<bool>> {
            Box::pin(async move {
                self.asked.lock().unwrap().push(site.into());
                tokio::time::sleep(Duration::from_millis(20)).await;
                Ok(self.yes)
            })
        }
        fn allow<'a>(&'a self, site: &'a str) -> BoxFuture<'a, Result<()>> {
            Box::pin(async move {
                if self.disk_full {
                    return Err(DomainError::internal("disco lleno"));
                }
                self.saved.lock().unwrap().push(site.into());
                Ok(())
            })
        }
    }

    fn gate(fake: Fake) -> (SiteGate, Arc<Fake>) {
        let fake = Arc::new(fake);
        (SiteGate::new(fake.clone()), fake)
    }

    const SGD: &str = "https://sgd.example";

    #[tokio::test]
    async fn several_tabs_ask_once_and_the_answer_is_remembered() {
        let (gate, fake) = gate(Fake {
            yes: true,
            ..Default::default()
        });
        assert!(!gate.allowed(SGD).await);
        let (a, b, c) = tokio::join!(
            gate.check(SGD),
            gate.check(SGD),
            gate.check("https://SGD.example/")
        );
        assert!(a.is_ok() && b.is_ok() && c.is_ok());
        assert!(gate.allowed(SGD).await);
        assert_eq!(*fake.asked.lock().unwrap(), [SGD]);
        // Another port or scheme is another page.
        for other in ["https://sgd.example:8443", "http://sgd.example"] {
            assert!(!gate.allowed(other).await, "{other}");
        }
    }

    #[tokio::test]
    async fn a_refused_page_cannot_insist() {
        let (mut gate, fake) = gate(Fake::default());
        for _ in 0..3 {
            let e = gate.check(SGD).await.unwrap_err().to_string();
            assert!(e.contains(SGD) && e.contains("5 minutos"), "{e}");
        }
        assert_eq!(fake.asked.lock().unwrap().len(), 1);
        gate.ask_again = Duration::ZERO;
        assert!(gate.check(SGD).await.is_err());
        assert_eq!(fake.asked.lock().unwrap().len(), 2, "luego puede decidir");
    }

    #[tokio::test]
    async fn permission_works_without_disk_until_restart() {
        let (gate, fake) = gate(Fake {
            yes: true,
            disk_full: true,
            ..Default::default()
        });
        assert!(gate.check(SGD).await.is_ok() && gate.check(SGD).await.is_ok());
        assert!(gate.allowed(SGD).await);
        assert_eq!(fake.asked.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn pages_without_identity_are_never_asked_about() {
        let (gate, fake) = gate(Fake {
            yes: true,
            ..Default::default()
        });
        let long = format!("https://{}.example", "a".repeat(400));
        for origin in ["null", "", "https://a\nb", "https://ñ.example", &long] {
            assert!(gate.check(origin).await.is_err(), "{origin:?}");
        }
        assert!(fake.asked.lock().unwrap().is_empty());
    }
}
