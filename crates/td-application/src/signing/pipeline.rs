//! The signing pipeline: load the PDF, build the stamp, sign each page and optionally add LTV.

use std::path::{Path, PathBuf};

use td_domain::{DomainError, Result};
use td_pades::{PdfDocument, SignatureSpec, SigningSession, SigningTime};
use td_stamp::{StampData, StampStyle, render};
use td_x509::ParsedCert;
use tracing::info;

use super::{PERU_OFFSET_MINUTES, SignKind, SignOptions, SignedDocument, SigningUseCases, Storage};
use super::{next_name, resolve_pages};
use crate::desktop::TEMP_DIR;

/// Refuses a certificate whose DNI differs from the one the caller requires.
fn check_expected_dni(leaf: &ParsedCert, expected: &str) -> Result<()> {
    let expected = expected.trim();
    if expected.is_empty() {
        return Ok(());
    }
    let found = td_x509::dni::of_cert(leaf);
    if found == expected {
        Ok(())
    } else if found.is_empty() {
        Err(DomainError::forbidden(
            "El certificado no tiene DNI: se requiere el DNIe del usuario",
        ))
    } else {
        Err(DomainError::forbidden(format!(
            "El certificado pertenece al DNI {found}, no al usuario ({expected})"
        )))
    }
}

impl SigningUseCases {
    pub async fn sign(&self, kind: SignKind, opts: &SignOptions) -> Result<SignedDocument> {
        if (opts.url.is_empty() && opts.local_path.is_empty() && opts.content.is_none())
            || opts.filename.is_empty()
        {
            return Err(DomainError::invalid(
                "url (o local_path) y filename son requeridos",
            ));
        }
        let memory = self.config.storage == Storage::Memory;
        if memory && opts.content.is_none() && !opts.local_path.is_empty() {
            return Err(DomainError::invalid(
                "local_path no está disponible en el servidor: usar url o el contenido",
            ));
        }
        if opts.certificate_id.is_empty() && opts.pfx_url.is_empty() && opts.pfx_content.is_none() {
            return Err(DomainError::invalid(
                "Se requiere certificate_id (DNIe/Windows) o pfx_url (PFX)",
            ));
        }
        if kind == SignKind::Membrete
            && (opts.lugar_y_fecha.is_empty() || opts.nombre_doc.is_empty())
        {
            return Err(DomainError::invalid(
                "lugar_y_fecha y nombre_doc son requeridos para firma con membrete",
            ));
        }
        let style = StampStyle::parse(&opts.stamp_style, opts.visto_bueno)?;
        info!(
            "sign_document: URL={} LocalPath={} Filename={}",
            opts.url, opts.local_path, opts.filename
        );

        let stem = Path::new(&opts.filename)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = Path::new(&opts.filename)
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_else(|| ".pdf".into());
        let signed_filename = format!("{stem}[F]{ext}");

        let (original, signed_path) = if memory {
            let bytes = match &opts.content {
                Some(c) => c.clone(),
                None => {
                    info!("Descargando archivo desde: {}", opts.url);
                    self.downloader.download(&opts.url).await?
                }
            };
            (bytes, None)
        } else if opts.content.is_none() && !opts.local_path.is_empty() {
            let local = PathBuf::from(&opts.local_path);
            let dir = local.parent().map(Path::to_path_buf).unwrap_or_default();
            (
                self.files.read(&local).await?,
                Some(dir.join(&signed_filename)),
            )
        } else {
            let temp = self.config.documents_path.join(TEMP_DIR);
            self.files.create_dir_all(&temp).await?;
            let original = td_domain::paths::join_inside(&temp, &opts.filename)?;
            let bytes = match &opts.content {
                Some(c) => c.clone(),
                None => {
                    info!("Descargando archivo desde: {}", opts.url);
                    self.downloader.download(&opts.url).await?
                }
            };
            self.files.write(&original, &bytes).await?;
            info!("Descargados {} bytes → {}", bytes.len(), original.display());
            (bytes, Some(temp.join(&signed_filename)))
        };

        let (signer, provider) = self.signer(opts).await?;
        let leaf = ParsedCert::from_der(&signer.certificate_chain()[0].0)?;
        check_expected_dni(&leaf, &opts.expected_dni)?;
        let cn = leaf.common_name();
        let logo = self.logo(opts).await;

        let pdf = PdfDocument::from_bytes(original)?;
        let time = SigningTime {
            unix: self.clock.now_unix(),
            utc_offset_minutes: PERU_OFFSET_MINUTES,
        };
        let document = kind == SignKind::Document;
        let mut data = StampData {
            nombre_completo: cn,
            cargo: opts.cargo.clone(),
            motivo: if opts.motivo.is_empty() {
                "Firma Digital".into()
            } else {
                opts.motivo.clone()
            },
            fecha: time,
            visto_bueno: document && style == StampStyle::VistoBueno,
            stamp_x: opts.stamp_x,
            stamp_y: opts.stamp_y,
            vb_orden: opts.vb_orden,
            lugar_y_fecha: opts.lugar_y_fecha.clone(),
            nombre_doc: opts.nombre_doc.clone(),
            membrete_solo: document && opts.membrete_solo,
            style: if document { style } else { StampStyle::Firma },
            logo_size: None,
            logo_label: opts.logo_label,
        };
        let logo = logo.and_then(|bytes| super::sources::decoded(&bytes).ok());

        let (pages, bounds, appearance, prefix) = match kind {
            SignKind::Membrete => {
                let b = td_stamp::membrete(&pdf);
                let logo = match logo {
                    Some(l) => Some(l),
                    None => self.default_logo(false).await,
                };
                (
                    vec![1],
                    b,
                    render::render_membrete(&data, &b, logo.as_deref()),
                    "FirmaDigital",
                )
            }
            SignKind::Document => {
                let pages = resolve_pages(
                    if opts.page_mode.is_empty() {
                        "all"
                    } else {
                        &opts.page_mode
                    },
                    &opts.pages,
                    pdf.page_count(),
                );
                info!("Páginas a firmar: {pages:?}");
                let logo = if data.membrete_solo {
                    None
                } else if logo.is_some() {
                    logo
                } else {
                    self.default_logo(data.visto_bueno).await
                };
                if data.style == StampStyle::SoloLogo && !data.membrete_solo && logo.is_none() {
                    tracing::warn!("solo_logo sin logo disponible; se usa el sello de firma");
                    data.style = StampStyle::Firma;
                }
                data.logo_size = logo.as_ref().map(|l| (l.width, l.height));
                let b = td_stamp::calculate(&pdf, &data);
                let prefix = if data.membrete_solo {
                    "NumeracionDigital"
                } else if data.visto_bueno {
                    "VistoDigital"
                } else {
                    "FirmaDigital"
                };
                (pages, b, render::render(&data, &b, logo.as_deref()), prefix)
            }
        };

        let mut used: Vec<String> = pdf.signature_fields().into_iter().map(|f| f.name).collect();
        let tsa_url = if opts.tsa_url.is_empty() {
            &self.config.default_tsa_url
        } else {
            &opts.tsa_url
        };
        let timestamper = if tsa_url.is_empty() {
            None
        } else {
            Some(self.timestampers.for_url(tsa_url)?)
        };
        let location = self.audit_location(opts, provider);
        let reason = data.motivo.clone();

        let mut session = SigningSession::new(pdf);
        let mut field_names = Vec::new();
        for page in &pages {
            let field_name = next_name(prefix, &used);
            used.push(field_name.clone());
            field_names.push(field_name.clone());
            let spec = SignatureSpec {
                field_name,
                page_index: page - 1,
                rect: bounds.rect(),
                appearance: appearance.clone(),
                reason: reason.clone(),
                location: location.clone(),
                contact_info: self.config.contact_info.clone(),
                time,
            };
            session = session
                .sign(&spec, signer.as_ref(), timestamper.as_deref())
                .await?;
        }
        let mut current = session.into_bytes();
        // PAdES-B-LT: only with a timestamp and when the validation info is complete.
        let mut ltv = false;
        if timestamper.is_some()
            && let Some(validation) = &self.ltv
        {
            match td_pades::ltv::add_ltv(&current, &validation.context().await).await {
                Ok((with_dss, report)) if report.complete => {
                    info!(
                        "LTV: {} certificados, {} OCSP, {} CRL",
                        report.certs, report.ocsps, report.crls
                    );
                    current = with_dss;
                    ltv = true;
                }
                Ok((_, report)) => tracing::warn!(
                    "LTV incompleto; se entrega PAdES-B-T: {}",
                    report.problems.join("; ")
                ),
                Err(e) => tracing::warn!("No se pudo agregar LTV; se entrega PAdES-B-T: {e}"),
            }
        }
        let path = match signed_path {
            Some(p) => {
                self.files.write(&p, &current).await?;
                info!("Documento firmado exitosamente: {}", p.display());
                p
            }
            None => {
                info!("Documento firmado exitosamente: {signed_filename} (en memoria)");
                PathBuf::new()
            }
        };
        Ok(SignedDocument {
            path,
            filename: signed_filename,
            bytes: current,
            pages_stamped: pages.len(),
            field_names,
            timestamped: timestamper.is_some(),
            ltv,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Embedded at compile time: the core crates do no I/O, not even in tests (CI rule).
    fn cert(name: &str) -> ParsedCert {
        let pem: &[u8] = match name {
            "fir" => include_bytes!("../../../../test/pki/fir.pem"),
            "fau" => include_bytes!("../../../../test/pki/fau.pem"),
            "noku" => include_bytes!("../../../../test/pki/noku.pem"),
            other => panic!("certificado de prueba desconocido: {other}"),
        };
        let der = td_pades::validate::certificates_from(pem).remove(0);
        ParsedCert::from_der(&der).unwrap()
    }

    #[test]
    fn expected_dni_matches_cn_or_serial() {
        assert!(check_expected_dni(&cert("fir"), "").is_ok());
        assert!(check_expected_dni(&cert("fir"), "12345678").is_ok());
        assert!(check_expected_dni(&cert("fau"), "87654321").is_ok());
        let other = check_expected_dni(&cert("fir"), "87654321").unwrap_err();
        assert!(matches!(other, DomainError::Forbidden(_)), "{other}");
        assert!(check_expected_dni(&cert("noku"), "12345678").is_err());
    }
}
