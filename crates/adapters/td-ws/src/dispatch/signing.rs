//! Certificate, signing and validation handlers.

use serde_json::{Map, Value, json};
use td_application::signatures::{self, DocumentRef};
use td_application::{SessionRequest, SignKind, SignOptions};
use td_domain::{DomainError, Result};

use super::codec::encode_base64;
use super::logo::inline_logo;
use super::params::Payload;
use super::{Dispatcher, Failure, obj};
use crate::protocol::{py_datetime_str, py_isoformat, to_python_json_ascii};

impl Dispatcher {
    pub(super) async fn list_certificates(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let certs = self.certs.list(&p.text("can")).await?;
        let list: Vec<Value> = certs
            .iter()
            .map(|c| {
                json!({
                    "id": c.id, "subject": c.subject, "issuer": c.issuer, "serial_number": c.serial_number,
                    "not_before": py_datetime_str(c.not_before), "not_after": py_datetime_str(c.not_after),
                    "common_name": c.common_name, "is_valid": c.is_valid, "source": c.source, "dni": c.dni,
                })
            })
            .collect();
        Ok(obj(json!({"certificates": list, "count": certs.len()})))
    }

    pub(super) async fn sign(
        &self,
        kind: SignKind,
        p: &Payload<'_>,
        origin: Option<&str>,
    ) -> std::result::Result<Map<String, Value>, Failure> {
        // `logo_base64` wins: `logo_url`/`logo_path` are neither read nor downloaded.
        let logo_content = inline_logo(p)?;
        let (logo_url, logo_path) = match logo_content {
            Some(_) => (String::new(), String::new()),
            None => (
                p.text("logo_url"),
                self.disk_path(p.text("logo_path"), origin)?,
            ),
        };
        let opts = SignOptions {
            url: p.text("url"),
            local_path: self.disk_path(p.text("local_path"), origin)?,
            filename: p.text("filename"),
            certificate_id: p.text("certificate_id"),
            pin: p.text("pin"),
            pfx_url: p.text("pfx_url"),
            pfx_password: p.text("pfx_password"),
            cargo: p.text("cargo"),
            ruc: p.text("ruc"),
            motivo: p.text_or("motivo", "Firma Digital"),
            lugar: p.text("lugar"),
            logo_url,
            logo_path,
            logo_content,
            stamp_x: p.number("stamp_x"),
            stamp_y: p.number("stamp_y"),
            visto_bueno: p.truthy("visto_bueno"),
            vb_orden: p.number("vb_orden").max(0.0) as u32,
            stamp_style: p.text("stamp_style"),
            logo_label: p.truthy("logo_label"),
            page_mode: p.text_or("page_mode", "all"),
            pages: p
                .0
                .get("pages")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default(),
            lugar_y_fecha: p.text("lugar_y_fecha"),
            nombre_doc: p.text("nombre_doc"),
            membrete_solo: p.truthy("membrete_solo"),
            tsa_url: p.text("tsa_url"),
            client_name: p.text("client_name"),
            client_version: p.text("client_version"),
            ..Default::default()
        };
        let action = match kind {
            SignKind::Document => "sign_document",
            SignKind::Membrete => "sign_membrete_document",
        };
        let label = self
            .certificate_label(&opts.certificate_id, &opts.pfx_url)
            .await;
        let approved = self.approve(origin, &opts.filename, label).await;
        let result = match approved {
            Ok(()) => self.signing.sign(kind, &opts).await,
            Err(e) => Err(e),
        };
        let outcome = result
            .as_ref()
            .map(|s| (s.bytes.as_slice(), s.pages_stamped));
        self.journal(origin, action, &opts.filename, outcome).await;
        let signed = result?;
        let message = match kind {
            SignKind::Document => "Documento firmado correctamente",
            SignKind::Membrete => "Documento firmado con membrete correctamente",
        };
        Ok(obj(json!({
            "path": signed.path.display().to_string(),
            "filename": signed.filename,
            "message": message,
            "data": encode_base64(&signed.bytes),
            "size": signed.bytes.len(),
            "pages_stamped": signed.pages_stamped,
        })))
    }

    /// 2.x: signs a tramitedoc-api session with the user's certificate; the API verifies the DNI and the result.
    pub(super) async fn sign_session(
        &self,
        p: &Payload<'_>,
        origin: Option<&str>,
    ) -> Result<Map<String, Value>> {
        let sessions = self.sessions.as_ref().ok_or_else(|| {
            DomainError::unavailable("La firma por sesión no está habilitada en este agente")
        })?;
        let req = SessionRequest {
            api_url: p.text("api_url"),
            session_id: p.text("session_id"),
            ticket: p.text("ticket"),
            certificate_id: p.text("certificate_id"),
            pin: p.text("pin"),
            origin: origin
                .filter(|o| !crate::server::is_local_origin(o))
                .map(str::to_string),
        };
        let result = sessions.sign(&req).await;
        let outcome = result
            .as_ref()
            .map(|o| (o.signed.as_slice(), o.pages_stamped));
        let name = result.as_ref().map(|o| o.filename.as_str()).unwrap_or("");
        self.journal(origin, "sign_session", name, outcome).await;
        let out = result?;
        Ok(obj(json!({
            "session_id": out.session_id,
            "session_status": out.status,
            "filename": out.filename,
            "pages_stamped": out.pages_stamped,
            "message": "Documento firmado y verificado por la API",
        })))
    }

    pub(super) async fn list_signatures(
        &self,
        p: &Payload<'_>,
        origin: Option<&str>,
    ) -> Result<Map<String, Value>> {
        let mut doc = document_ref(p);
        doc.local_path = self.disk_path(doc.local_path, origin)?;
        let bytes = signatures::load(
            &self.signing.files,
            &self.signing.downloader,
            &self.signing.config.documents_path,
            &doc,
        )
        .await?;
        Ok(td_legacy_json::signatures(&signatures::list(&bytes)?))
    }

    /// Same shape as 1.x, but `crypto_valid` requires an unaltered document and `trust_chain_verified` is real.
    pub(super) async fn validate(
        &self,
        p: &Payload<'_>,
        origin: Option<&str>,
    ) -> Result<Map<String, Value>> {
        let mut doc = document_ref(p);
        doc.local_path = self.disk_path(doc.local_path, origin)?;
        Ok(td_legacy_json::validation(
            &self.validation.validate(&doc).await?,
        ))
    }

    pub(super) async fn certificate_details(
        &self,
        p: &Payload<'_>,
    ) -> std::result::Result<Map<String, Value>, Failure> {
        let id = p.text("certificate_id");
        if id.is_empty() {
            return Err(Failure {
                kind: "invalid_params",
                message: "Certificate ID is required".into(),
            });
        }
        let d = self.certs.details(&id).await?;
        let details = json!({
            "subject": d.subject, "issuer": d.issuer, "serial_number": d.serial_number,
            "not_before": py_isoformat(d.not_before), "not_after": py_isoformat(d.not_after),
            "signature_algo": d.signature_hash,
        });
        Ok(obj(
            json!({"message": "Certificate details", "data": to_python_json_ascii(&details)}),
        ))
    }
}

/// Document reference from `url`/`local_path`/`filename`, with `subfolder` defaulting to `TEMP`.
fn document_ref(p: &Payload<'_>) -> DocumentRef {
    DocumentRef {
        url: p.text("url"),
        local_path: p.text("local_path"),
        filename: p.text("filename"),
        subfolder: p.text_or("subfolder", "TEMP"),
    }
}
