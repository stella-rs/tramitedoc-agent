//! Enrutamiento de comandos: traduce el JSON del protocolo a casos de uso.

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde_json::{Map, Value, json};
use td_application::signatures::{self, DocumentRef};
use td_application::{
    CertificateUseCases, DesktopUseCases, Folder, SignKind, SignOptions, SigningUseCases,
    ValidationUseCases,
};
use td_domain::{DomainError, Result};
use tracing::{error, info, warn};

use crate::protocol::{
    action_text, error as error_msg, ok, py_datetime_str, py_isoformat, to_python_json_ascii,
};

/// Error con tipo propio (casi todos son `handler_error`).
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

/// Comandos del agente Python que llegan en fases posteriores.
const LATER_PHASES: &[&str] = &[];

#[derive(Clone)]
pub struct Dispatcher {
    app: DesktopUseCases,
    certs: CertificateUseCases,
    signing: SigningUseCases,
    validation: ValidationUseCases,
}

impl Dispatcher {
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
        }
    }

    /// Procesa un mensaje de texto y devuelve la respuesta serializada.
    pub async fn handle(&self, raw: &str) -> String {
        let cmd: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(_) => return error_msg("invalid_json", "Failed to parse command"),
        };
        let Value::Object(cmd) = cmd else {
            return error_msg("invalid_json", "Expected JSON object");
        };
        let action = action_text(cmd.get("action"));
        info!("Comando recibido: {action}");

        match self.route(&action, &Payload(&cmd)).await {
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
    ) -> Option<std::result::Result<Map<String, Value>, Failure>> {
        let app = &self.app;
        let result: Result<Map<String, Value>> = match action {
            "health_check" => {
                let info = app.agent_info();
                Ok(obj(json!({
                    "version": info.version,
                    "platform": info.platform,
                    "documents_path": info.documents_path.display().to_string(),
                })))
            }
            "get_machine_info" => {
                let m = app.machine_info();
                info!(
                    "get_machine_info: hostname={:?} ip={:?} user={:?}",
                    m.hostname, m.ip_address, m.username
                );
                Ok(obj(json!({
                    "hostname": m.hostname,
                    "username": m.username,
                    "ip_address": m.ip_address,
                    "mac_address": m.mac_address,
                    "platform": m.platform,
                    "platform_release": m.platform_release,
                    "platform_version": m.platform_version,
                    "architecture": m.architecture,
                    "agent_version": m.agent_version,
                    "websocket_port": m.websocket_port,
                })))
            }
            "list_sign_apps" => {
                let apps: Vec<Value> = app
                    .list_sign_apps()
                    .into_iter()
                    .map(|a| json!({"id": a.id, "name": a.name, "path": a.path, "version": a.version, "is_default": a.is_default}))
                    .collect();
                Ok(obj(json!({ "sign_apps": apps })))
            }
            // `download_and_open` y `open_base64_doc` leen `year` (no `subfolder`).
            "download_and_open" => self.download_and_open(p).await,
            "open_base64_doc" => self.open_base64_doc(p).await,
            // `read_file` y `convert_to_pdf` aceptan `year` o `subfolder`.
            "read_file" => self.read_file(p).await,
            "download_to_temp" => self.download_to_temp(p).await,
            "open_folder" => self.open_folder(p).await,
            "convert_to_pdf" => self.convert_to_pdf(p).await,
            "list_certificates" => self.list_certificates(p).await,
            "sign_document" => self.sign(SignKind::Document, p).await,
            "sign_membrete_document" => self.sign(SignKind::Membrete, p).await,
            "list_document_signatures" => self.list_signatures(p).await,
            "validate_document" => self.validate(p).await,
            "certificate_details" => return Some(self.certificate_details(p).await),
            a if LATER_PHASES.contains(&a) => Err(DomainError::unavailable(format!(
                "El comando '{a}' todavía no está disponible en el agente Rust (llega en una fase posterior)"
            ))),
            _ => return None,
        };
        Some(result.map_err(Failure::from))
    }

    async fn list_certificates(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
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

    async fn sign(&self, kind: SignKind, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let opts = SignOptions {
            url: p.text("url"),
            local_path: p.text("local_path"),
            filename: p.text("filename"),
            certificate_id: p.text("certificate_id"),
            pin: p.text("pin"),
            pfx_url: p.text("pfx_url"),
            pfx_password: p.text("pfx_password"),
            cargo: p.text("cargo"),
            ruc: p.text("ruc"),
            motivo: p
                .0
                .get("motivo")
                .map(|_| p.text("motivo"))
                .unwrap_or_else(|| "Firma Digital".into()),
            lugar: p.text("lugar"),
            logo_url: p.text("logo_url"),
            logo_path: p.text("logo_path"),
            stamp_x: p.number("stamp_x"),
            stamp_y: p.number("stamp_y"),
            visto_bueno: p.truthy("visto_bueno"),
            vb_orden: p.number("vb_orden").max(0.0) as u32,
            page_mode: p
                .0
                .get("page_mode")
                .map(|_| p.text("page_mode"))
                .unwrap_or_else(|| "all".into()),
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
        };
        let signed = self.signing.sign(kind, &opts).await?;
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

    async fn list_signatures(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let doc = DocumentRef {
            url: p.text("url"),
            local_path: p.text("local_path"),
            filename: p.text("filename"),
            subfolder: p
                .0
                .get("subfolder")
                .map(|_| p.text("subfolder"))
                .unwrap_or_else(|| "TEMP".into()),
        };
        let bytes = signatures::load(
            &self.signing.files,
            &self.signing.downloader,
            &self.signing.config.documents_path,
            &doc,
        )
        .await?;
        let list = signatures::list(&bytes)?;
        let size = |r: &[f64], a: usize, b: usize| {
            if r.len() == 4 {
                json!(round1(r[a] - r[b]))
            } else {
                json!(0)
            }
        };
        let items: Vec<Value> = list
            .iter()
            .map(|s| {
                json!({
                    "field_name": s.field_name, "name": s.name, "dni": s.dni, "subject": s.subject,
                    "issuer": s.issuer, "serial": s.serial, "location": s.location, "reason": s.reason,
                    "date": s.date, "rect": s.rect, "is_visto_bueno": s.is_visto_bueno, "valid": s.valid,
                    "width_pt": size(&s.rect, 2, 0), "height_pt": size(&s.rect, 3, 1),
                })
            })
            .collect();
        Ok(obj(json!({"signatures": items, "count": list.len()})))
    }

    /// Mismo formato que el agente Python, pero `crypto_valid` exige que el
    /// documento no haya sido alterado y `trust_chain_verified` es real.
    async fn validate(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let doc = DocumentRef {
            url: p.text("url"),
            local_path: p.text("local_path"),
            filename: p.text("filename"),
            subfolder: p
                .0
                .get("subfolder")
                .map(|_| p.text("subfolder"))
                .unwrap_or_else(|| "TEMP".into()),
        };
        let results = self.validation.validate(&doc).await?;
        let mut overall = true;
        let mut message = "Documento válido".to_string();
        let size = |r: &[f64], a: usize, b: usize| {
            if r.len() == 4 {
                json!(round1(r[a] - r[b]))
            } else {
                json!(0)
            }
        };
        let items: Vec<Value> = results
            .iter()
            .map(|r| {
                let (l, c) = (&r.listing, &r.check);
                let crypto_valid = c.intact && c.signature_valid && c.coverage != td_pades::validate::Coverage::Partial
                    && c.revocation != td_pades::validate::Revocation::Revoked;
                let valid = c.structural_valid && crypto_valid;
                let error = if valid {
                    String::new()
                } else if !c.structural_valid {
                    "Firma estructuralmente inválida".into()
                } else {
                    c.problems.join("; ")
                };
                if !valid {
                    overall = false;
                    message = if c.structural_valid {
                        format!("Signature {} crypto invalid: {error}", l.field_name)
                    } else {
                        format!("Signature {} tampered", l.field_name)
                    };
                }
                json!({
                    "field_name": l.field_name, "name": l.name, "dni": l.dni, "location": l.location,
                    "reason": l.reason, "date": l.date, "is_visto_bueno": l.is_visto_bueno, "valid": valid,
                    "structural_valid": c.structural_valid, "crypto_valid": crypto_valid,
                    "trust_chain_verified": c.trusted, "error": error,
                    "width_pt": size(&l.rect, 2, 0), "height_pt": size(&l.rect, 3, 1),
                })
            })
            .collect();
        Ok(obj(
            json!({"valid": overall, "signatures": items, "count": results.len(), "message": message}),
        ))
    }

    async fn certificate_details(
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

    async fn download_and_open(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let (url, filename) = (p.text("url"), p.text("filename"));
        if url.is_empty() || filename.is_empty() {
            return Err(DomainError::invalid("url y filename son requeridos"));
        }
        let saved = self
            .app
            .download(&url, &Folder::Year(p.opt("year")), &filename, true)
            .await?;
        info!(
            "Descargado y abierto correctamente: {}",
            saved.path.display()
        );
        Ok(obj(
            json!({"path": saved.path.display().to_string(), "filename": saved.filename}),
        ))
    }

    async fn open_base64_doc(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let (filename, data) = (p.text("filename"), p.text("data"));
        if filename.is_empty() || data.is_empty() {
            return Err(DomainError::invalid(
                "filename y data (base64) son requeridos",
            ));
        }
        let bytes = decode_base64_lenient(&data)?;
        let saved = self
            .app
            .save(&bytes, &Folder::Year(p.opt("year")), &filename, true)
            .await?;
        info!("Guardado y abierto correctamente: {}", saved.path.display());
        Ok(obj(json!({
            "path": saved.path.display().to_string(),
            "filename": saved.filename,
            "message": "Documento guardado y abierto correctamente",
        })))
    }

    async fn read_file(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let filename = p.text("filename");
        if filename.is_empty() {
            return Err(DomainError::invalid("filename es requerido"));
        }
        let file = self.app.read(&p.legacy_folder(), &filename).await?;
        info!(
            "Archivo leído correctamente: {} ({} bytes)",
            file.path.display(),
            file.bytes.len()
        );
        Ok(obj(
            json!({"filename": file.filename, "data": encode_base64(&file.bytes), "size": file.bytes.len()}),
        ))
    }

    async fn download_to_temp(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let (url, filename) = (p.text("url"), p.text("filename"));
        if url.is_empty() || filename.is_empty() {
            return Err(DomainError::invalid("url y filename son requeridos"));
        }
        let saved = self
            .app
            .download(&url, &Folder::Temp, &filename, false)
            .await?;
        info!("Descargado a TEMP correctamente: {}", saved.path.display());
        Ok(obj(
            json!({"path": saved.path.display().to_string(), "filename": saved.filename}),
        ))
    }

    async fn open_folder(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let path = self.app.open_folder(&p.text("subfolder")).await?;
        Ok(obj(
            json!({"path": path.display().to_string(), "message": "Carpeta abierta correctamente"}),
        ))
    }

    async fn convert_to_pdf(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let filename = p.text("filename");
        if filename.is_empty() {
            return Err(DomainError::invalid("filename es requerido"));
        }
        let pdf = self
            .app
            .convert_to_pdf(&p.legacy_folder(), &filename)
            .await?;
        Ok(obj(json!({
            "filename": pdf.file.filename,
            "data": encode_base64(&pdf.file.bytes),
            "size": pdf.file.bytes.len(),
        })))
    }
}

/// Acceso a los campos planos del request.
struct Payload<'a>(&'a Map<String, Value>);

impl Payload<'_> {
    /// Campo como texto; `""` si falta o es `null`. Los números se aceptan
    /// como texto (p. ej. `"year": 2026`).
    fn text(&self, key: &str) -> String {
        match self.0.get(key) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        }
    }

    /// `float(payload.get(key, 0))`.
    fn number(&self, key: &str) -> f64 {
        match self.0.get(key) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
            Some(Value::Bool(b)) => *b as u8 as f64,
            _ => 0.0,
        }
    }

    /// `bool(payload.get(key, False))` (verdad de Python).
    fn truthy(&self, key: &str) -> bool {
        match self.0.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64() != Some(0.0),
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(o)) => !o.is_empty(),
        }
    }

    /// Campo no vacío (equivale a `payload.get(key) or ...` en Python).
    fn opt(&self, key: &str) -> Option<String> {
        Some(self.text(key)).filter(|s| !s.is_empty())
    }

    /// `year or subfolder or <año actual>`, con `TEMP` como carpeta temporal.
    fn legacy_folder(&self) -> Folder {
        Folder::from_legacy(
            self.opt("year")
                .or_else(|| self.opt("subfolder"))
                .as_deref(),
        )
    }
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => unreachable!("se construye siempre con json!({{...}})"),
    }
}

/// `round(x, 1)` de Python (redondeo correcto del valor binario).
fn round1(x: f64) -> f64 {
    format!("{x:.1}").parse().unwrap_or(x)
}

pub fn encode_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Como `base64.b64decode` de Python (no estricto): acepta prefijo data-URI,
/// ignora caracteres fuera del alfabeto y tolera el relleno faltante.
pub fn decode_base64_lenient(data: &str) -> Result<Vec<u8>> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let payload = data.split_once(";base64,").map_or(data, |(_, rest)| rest);
    let clean: String = payload
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/')
        .collect();
    LENIENT
        .decode(clean.as_bytes())
        .map_err(|e| DomainError::invalid(format!("Invalid base64-encoded string: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_like_python() {
        assert_eq!(decode_base64_lenient("aG9sYQ==").unwrap(), b"hola");
        assert_eq!(decode_base64_lenient("aG9sYQ").unwrap(), b"hola");
        assert_eq!(
            decode_base64_lenient("data:application/pdf;base64,aG9s\nYQ==").unwrap(),
            b"hola"
        );
    }
}
