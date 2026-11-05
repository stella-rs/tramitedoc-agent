//! Enrutamiento de comandos: traduce el JSON del protocolo a casos de uso.

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde_json::{Map, Value, json};
use td_application::{CertificateUseCases, DesktopUseCases, Folder};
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
const LATER_PHASES: &[&str] = &[
    "sign_document",
    "sign_membrete_document",
    "list_document_signatures",
    "validate_document",
];

#[derive(Clone)]
pub struct Dispatcher {
    app: DesktopUseCases,
    certs: CertificateUseCases,
}

impl Dispatcher {
    pub fn new(app: DesktopUseCases, certs: CertificateUseCases) -> Self {
        Self { app, certs }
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
