//! Reads the signatures of a PDF (`list_document_signatures`).

use std::path::PathBuf;
use std::sync::Arc;

use td_domain::ports::{Downloader, FileStore};
use td_domain::{DomainError, Result};
use td_pades::PdfDocument;
use td_pades::objects::decode_text;
use td_x509::ParsedCert;
use td_x509::name::{OID_CN, OID_SERIAL_NUMBER};

use crate::desktop::TEMP_DIR;

/// Where to read the PDF from (same rules as 1.x).
#[derive(Debug, Clone, Default)]
pub struct DocumentRef {
    pub url: String,
    pub local_path: String,
    pub filename: String,
    /// Defaults to "TEMP".
    pub subfolder: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SignatureListing {
    pub field_name: String,
    pub name: String,
    pub dni: String,
    pub subject: String,
    pub issuer: String,
    /// Certificate serial number in decimal.
    pub serial: String,
    pub location: Option<String>,
    pub reason: Option<String>,
    /// `/M` without the `D:` prefix.
    pub date: String,
    pub rect: Vec<f64>,
    pub is_visto_bueno: bool,
    /// Structural only: the `ByteRange` falls within the file.
    pub valid: bool,
}

/// `_reason_indicates_visto_bueno`.
fn reason_is_vb(reason: &str) -> bool {
    let cleaned = reason.replace(['°', 'º', '.'], "").trim().to_lowercase();
    cleaned.contains("visto bueno")
        || cleaned.contains("vistobueno")
        || cleaned.contains("v b")
        || cleaned
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|w| w == "vb")
}

/// `_detect_visto_bueno`.
pub fn is_visto_bueno(rect: &[f64], field_name: &str, reason: Option<&str>) -> bool {
    if reason.is_some_and(reason_is_vb)
        || field_name.starts_with("VistoDigital")
        || field_name.starts_with("VistoBueno")
    {
        return true;
    }
    rect.len() >= 4 && rect[2] - rect[0] < 100.0 && rect[0] < 50.0
}

pub async fn load(
    files: &Arc<dyn FileStore>,
    downloader: &Arc<dyn Downloader>,
    documents_path: &std::path::Path,
    doc: &DocumentRef,
) -> Result<Vec<u8>> {
    if doc.url.is_empty() && doc.local_path.is_empty() && doc.filename.is_empty() {
        return Err(DomainError::invalid(
            "url, local_path o filename son requeridos",
        ));
    }
    if !doc.local_path.is_empty() {
        return files.read(&PathBuf::from(&doc.local_path)).await;
    }
    let temp = documents_path.join(TEMP_DIR);
    if !doc.url.is_empty() {
        let bytes = downloader.download(&doc.url).await?;
        if !doc.filename.is_empty() {
            files.create_dir_all(&temp).await?;
            files
                .write(
                    &td_domain::paths::join_inside(&temp, &doc.filename)?,
                    &bytes,
                )
                .await?;
        }
        return Ok(bytes);
    }
    let path = if !doc.subfolder.is_empty() && doc.subfolder != TEMP_DIR {
        td_domain::paths::join_inside(
            &td_domain::paths::join_inside(documents_path, &doc.subfolder)?,
            &doc.filename,
        )?
    } else {
        td_domain::paths::join_inside(&temp, &doc.filename)?
    };
    if !files.exists(&path).await {
        return Err(DomainError::not_found(format!(
            "[Errno 2] No such file or directory: '{}'",
            path.display()
        )));
    }
    files.read(&path).await
}

/// PDF signatures in `/AcroForm /Fields` order.
pub fn list(bytes: &[u8]) -> Result<Vec<SignatureListing>> {
    Ok(list_pdf(&PdfDocument::parse(bytes)?))
}

/// Like [`list`], for a document already read.
pub fn list_pdf(pdf: &PdfDocument) -> Vec<SignatureListing> {
    let mut out = Vec::new();
    for field in pdf.signature_fields() {
        let Some(sig) = field.value else { continue };
        let get_text = |k: &[u8]| {
            sig.get(k)
                .ok()
                .and_then(|o| o.as_str().ok())
                .map(decode_text)
        };
        let contents = sig
            .get(b"Contents")
            .ok()
            .and_then(|o| o.as_str().ok())
            .unwrap_or_default();
        let Some(cert) = td_pades::cms::signer_certificate(contents)
            .and_then(|der| ParsedCert::from_der(&der).ok())
        else {
            continue;
        };
        let cn = cert.subject_attr(OID_CN).unwrap_or_default();
        let serial_attr = cert.subject_attr(OID_SERIAL_NUMBER).unwrap_or_default();
        let (name, dni) = td_x509::dni::signer_name_and_dni(&cn, &serial_attr);
        let rect: Vec<f64> = field.rect.map(|r| r.to_vec()).unwrap_or_default();
        let byte_range: Vec<i64> = sig
            .get(b"ByteRange")
            .ok()
            .and_then(|o| o.as_array().ok())
            .map(|a| a.iter().filter_map(|v| v.as_i64().ok()).collect())
            .unwrap_or_default();
        let valid = byte_range.len() == 4
            && byte_range[2]
                .checked_add(byte_range[3])
                .is_some_and(|end| end as usize <= pdf.bytes.len());
        let reason = get_text(b"Reason");
        out.push(SignatureListing {
            is_visto_bueno: is_visto_bueno(&rect, &field.name, reason.as_deref()),
            field_name: field.name,
            name,
            dni,
            subject: cert.subject_human(),
            issuer: cert.issuer_human(),
            serial: cert.serial_decimal(),
            location: get_text(b"Location"),
            reason,
            date: get_text(b"M")
                .map(|d| d.strip_prefix("D:").map(str::to_string).unwrap_or(d))
                .unwrap_or_default(),
            rect,
            valid,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visto_bueno_detection_like_python() {
        assert!(is_visto_bueno(&[], "X", Some("Doy V° B°")));
        assert!(is_visto_bueno(&[], "X", Some("VºBº")));
        assert!(is_visto_bueno(&[], "X", Some("Visto Bueno")));
        assert!(is_visto_bueno(&[], "X", Some("conforme vb")));
        assert!(!is_visto_bueno(
            &[],
            "FirmaDigital1",
            Some("Soy el autor del documento")
        ));
        assert!(is_visto_bueno(&[5.0, 50.0, 90.0, 125.0], "Firma", None));
        assert!(!is_visto_bueno(&[400.0, 50.0, 590.0, 125.0], "Firma", None));
    }
}
