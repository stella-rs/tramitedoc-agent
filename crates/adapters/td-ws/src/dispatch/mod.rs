//! Command routing: translates protocol JSON into use-case calls.

mod codec;
mod documents;
mod guard;
mod logo;
mod params;
mod signing;
mod sites;
mod system;

use serde_json::{Map, Value};
use std::sync::Arc;
use td_application::{
    CertificateUseCases, DesktopUseCases, SessionSigning, SignKind, SigningUseCases,
    ValidationUseCases,
};

use td_domain::ports::{SignConfirmer, SignatureJournal, SitePermissions};
use td_domain::{DomainError, Result};
use tracing::{error, info, warn};

use crate::protocol::{action_text, error as error_msg, ok};

pub use codec::{decode_base64_lenient, encode_base64};
use params::Payload;

/// Error with its own kind (almost always `handler_error`).
#[derive(Debug)]
struct Failure {
    kind: &'static str,
    message: String,
}

impl From<DomainError> for Failure {
    fn from(e: DomainError) -> Self {
        Self {
            kind: "handler_error",
            message: e.to_string(),
        }
    }
}

/// 1.x commands that arrive in later phases.
const LATER_PHASES: &[&str] = &[];

#[derive(Clone)]
pub struct Dispatcher {
    app: DesktopUseCases,
    certs: CertificateUseCases,
    signing: SigningUseCases,
    validation: ValidationUseCases,
    /// DNIe sign sessions from tramitedoc-api (`sign_session`).
    sessions: Option<SessionSigning>,
    /// Native approval before a web page signs (`confirm_signing`).
    confirmer: Option<Arc<dyn SignConfirmer>>,
    /// Pages the user lets use the agent (`confirm_sites`).
    sites: Option<Arc<sites::SiteGate>>,
    /// Local signature log.
    journal: Option<Arc<dyn SignatureJournal>>,
}

impl Dispatcher {
    /// Enables `sign_session` for the configured trusted APIs.
    pub fn with_sessions(mut self, sessions: SessionSigning) -> Self {
        self.sessions = Some(sessions);
        self
    }

    /// Asks the user before remote web pages sign.
    pub fn with_confirmer(mut self, confirmer: Arc<dyn SignConfirmer>) -> Self {
        self.confirmer = Some(confirmer);
        self
    }

    /// Asks the user, once per page, before a remote web page uses the agent.
    pub fn with_sites(mut self, sites: Arc<dyn SitePermissions>) -> Self {
        self.sites = Some(Arc::new(sites::SiteGate::new(sites)));
        self
    }

    /// Records every signature attempt.
    pub fn with_journal(mut self, journal: Arc<dyn SignatureJournal>) -> Self {
        self.journal = Some(journal);
        self
    }

    pub fn new(
        app: DesktopUseCases,
        certs: CertificateUseCases,
        signing: SigningUseCases,
        validation: ValidationUseCases,
    ) -> Self {
        Self {
            app,
            certs,
            signing,
            validation,
            sessions: None,
            confirmer: None,
            sites: None,
            journal: None,
        }
    }

    /// Handles one text message and returns the serialized response.
    pub async fn handle(&self, raw: &str) -> String {
        self.handle_from(None, raw).await
    }

    /// Like [`handle`](Self::handle), knowing the page's `Origin` (confirmation and local audit).
    pub async fn handle_from(&self, origin: Option<&str>, raw: &str) -> String {
        let cmd: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(_) => return error_msg("invalid_json", "Failed to parse command"),
        };
        let Value::Object(cmd) = cmd else {
            return error_msg("invalid_json", "Expected JSON object");
        };
        let action = action_text(cmd.get("action"));
        info!("Comando recibido: {action}");

        // `health_check` only tells the page that there is an agent.
        if action != "health_check"
            && let (Some(gate), Some(site)) = (&self.sites, guard::remote(origin))
            && let Err(e) = gate.check(site).await
        {
            warn!("Comando '{action}' rechazado: {e}");
            return error_msg("site_not_allowed", &e.to_string());
        }

        match self.route(&action, &Payload(&cmd), origin).await {
            Some(Ok(fields)) => ok(&action, fields),
            Some(Err(f)) => {
                error!("Error en handler '{action}': {}", f.message);
                error_msg(f.kind, &f.message)
            }
            None => {
                warn!("Comando no reconocido: {action}");
                error_msg(
                    "unknown_command",
                    &format!("Command not recognized: {action}"),
                )
            }
        }
    }

    async fn route(
        &self,
        action: &str,
        p: &Payload<'_>,
        origin: Option<&str>,
    ) -> Option<std::result::Result<Map<String, Value>, Failure>> {
        let result: Result<Map<String, Value>> = match action {
            "health_check" => Ok(self.health_check(origin).await),
            "get_machine_info" => Ok(self.machine_info()),
            "list_sign_apps" => Ok(self.list_sign_apps()),
            // `download_and_open` and `open_base64_doc` read `year` (not `subfolder`).
            "download_and_open" => self.download_and_open(p).await,
            "open_base64_doc" => self.open_base64_doc(p).await,
            // `read_file` and `convert_to_pdf` accept `year` or `subfolder`.
            "read_file" => self.read_file(p).await,
            "download_to_temp" => self.download_to_temp(p).await,
            "open_folder" => self.open_folder(p).await,
            "convert_to_pdf" => self.convert_to_pdf(p).await,
            "list_certificates" => self.list_certificates(p).await,
            "sign_document" => return Some(self.sign(SignKind::Document, p, origin).await),
            "sign_membrete_document" => {
                return Some(self.sign(SignKind::Membrete, p, origin).await);
            }
            "sign_session" => self.sign_session(p, origin).await,
            "list_document_signatures" => self.list_signatures(p, origin).await,
            "validate_document" => self.validate(p, origin).await,
            "certificate_details" => return Some(self.certificate_details(p).await),
            a if LATER_PHASES.contains(&a) => Err(DomainError::unavailable(format!(
                "El comando '{a}' todavía no está disponible en el agente Rust (llega en una fase posterior)"
            ))),
            _ => return None,
        };
        Some(result.map_err(Failure::from))
    }
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => unreachable!("se construye siempre con json!({{...}})"),
    }
}
