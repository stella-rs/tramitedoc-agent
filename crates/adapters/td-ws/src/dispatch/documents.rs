//! Document file handlers: download, save, read, open and convert.

use serde_json::{Map, Value, json};
use td_application::Folder;
use td_domain::{DomainError, Result};
use tracing::info;

use super::codec::{decode_base64_lenient, encode_base64};
use super::params::Payload;
use super::{Dispatcher, obj};

impl Dispatcher {
    pub(super) async fn download_and_open(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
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

    pub(super) async fn open_base64_doc(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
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

    pub(super) async fn read_file(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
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

    pub(super) async fn download_to_temp(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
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

    pub(super) async fn open_folder(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
        let path = self.app.open_folder(&p.text("subfolder")).await?;
        Ok(obj(
            json!({"path": path.display().to_string(), "message": "Carpeta abierta correctamente"}),
        ))
    }

    pub(super) async fn convert_to_pdf(&self, p: &Payload<'_>) -> Result<Map<String, Value>> {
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
