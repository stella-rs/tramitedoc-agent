use prost_types::Timestamp;
use td_application::signatures::{self, DocumentRef, SignatureListing};
use td_application::{SignKind, SignOptions, SigningUseCases, ValidationUseCases};
use td_domain::DomainError;
use td_pades::validate::{Coverage as VCoverage, Revocation as VRevocation};
use td_proto::v1::document_service_server::DocumentService;
use td_proto::v1::document_source::Source as DocSource;
use td_proto::v1::pkcs12_signer::Source as PfxSource;
use td_proto::v1::sign_document_request::Appearance;
use td_proto::v1::signer_ref::Signer as SignerKind;
use td_proto::v1::signing_service_server::SigningService;
use td_proto::v1::*;
use tonic::{Request, Response, Status};

use crate::error::to_status;

pub struct SigningApi {
    signing: SigningUseCases,
}

impl SigningApi {
    pub fn new(signing: SigningUseCases) -> Self {
        Self { signing }
    }

    /// Lleva el documento a disco y devuelve su `local_path` (o la URL).
    async fn stage(&self, doc: &DocumentSource) -> Result<(String, String), Status> {
        let cfg = &self.signing.config;
        match &doc.source {
            Some(DocSource::Url(url)) => Ok((url.clone(), String::new())),
            Some(DocSource::LocalPath(p)) => Ok((String::new(), p.clone())),
            Some(DocSource::Stored(f)) => {
                let base = if f.subfolder.is_empty() {
                    cfg.documents_path.clone()
                } else {
                    td_domain::paths::join_inside(&cfg.documents_path, &f.subfolder)
                        .map_err(to_status)?
                };
                Ok((
                    String::new(),
                    td_domain::paths::join_inside(&base, &f.filename)
                        .map_err(to_status)?
                        .display()
                        .to_string(),
                ))
            }
            Some(DocSource::Content(bytes)) => {
                let temp = cfg.documents_path.join("TEMP");
                self.signing
                    .files
                    .create_dir_all(&temp)
                    .await
                    .map_err(to_status)?;
                let path =
                    td_domain::paths::join_inside(&temp, &doc.filename).map_err(to_status)?;
                self.signing
                    .files
                    .write(&path, bytes)
                    .await
                    .map_err(to_status)?;
                Ok((String::new(), path.display().to_string()))
            }
            None => Err(Status::invalid_argument("falta el documento")),
        }
    }
}

fn page_mode(sel: &Option<PageSelection>) -> (String, Vec<i64>) {
    match sel {
        None => ("all".into(), vec![]),
        Some(s) => {
            let mode = match s.mode() {
                PageMode::First => "first",
                PageMode::Last => "last",
                PageMode::List => "list",
                PageMode::All | PageMode::Unspecified => "all",
            };
            (mode.into(), s.pages.iter().map(|p| *p as i64).collect())
        }
    }
}

#[tonic::async_trait]
impl SigningService for SigningApi {
    async fn sign_document(
        &self,
        req: Request<SignDocumentRequest>,
    ) -> Result<Response<SignDocumentResponse>, Status> {
        let req = req.into_inner();
        let doc = req
            .document
            .ok_or_else(|| Status::invalid_argument("falta el documento"))?;
        if doc.filename.is_empty() {
            return Err(Status::invalid_argument("filename es requerido"));
        }
        let (url, local_path) = self.stage(&doc).await?;
        let mut opts = SignOptions {
            url,
            local_path,
            filename: doc.filename.clone(),
            cargo: req.position_title,
            ruc: req.ruc,
            motivo: req.reason,
            lugar: req.place,
            tsa_url: req.tsa_url,
            client_name: req.client_name,
            client_version: req.client_version,
            page_mode: "all".into(),
            ..Default::default()
        };
        match req.signer.and_then(|s| s.signer) {
            Some(SignerKind::Certificate(c)) => {
                opts.certificate_id = c.certificate_id;
                opts.pin = c.pin;
            }
            Some(SignerKind::Pkcs12(p)) => {
                opts.pfx_password = p.password;
                match p.source {
                    Some(PfxSource::Url(u)) => opts.pfx_url = u,
                    // Pendiente: el caso de uso solo recibe el PFX por URL (como el agente Python).
                    Some(PfxSource::Content(_)) => {
                        return Err(Status::unimplemented(
                            "PKCS#12 en bytes: usar pkcs12.url por ahora",
                        ));
                    }
                    None => return Err(Status::invalid_argument("pkcs12 sin origen")),
                }
            }
            None => return Err(Status::invalid_argument("falta el firmante")),
        }
        if let Some(logo) = req.logo.and_then(|l| l.source) {
            match logo {
                td_proto::v1::logo::Source::Url(u) => opts.logo_url = u,
                td_proto::v1::logo::Source::LocalPath(p) => opts.logo_path = p,
                td_proto::v1::logo::Source::Content(_) => {
                    return Err(Status::unimplemented(
                        "logo en bytes: usar url o local_path",
                    ));
                }
            }
        }
        let kind = match req.appearance {
            Some(Appearance::Membrete(m)) => {
                opts.nombre_doc = m.document_name;
                opts.lugar_y_fecha = m.place_and_date;
                SignKind::Membrete
            }
            Some(Appearance::Numerador(n)) => {
                opts.membrete_solo = true;
                opts.nombre_doc = n.document_name;
                opts.lugar_y_fecha = n.place_and_date;
                if let Some(p) = n.position {
                    (opts.stamp_x, opts.stamp_y) = (p.x, p.y);
                }
                SignKind::Document
            }
            Some(Appearance::VistoBueno(v)) => {
                opts.visto_bueno = true;
                opts.vb_orden = v.order;
                if let Some(p) = v.position {
                    (opts.stamp_x, opts.stamp_y) = (p.x, p.y);
                }
                (opts.page_mode, opts.pages) = page_mode(&v.pages);
                SignKind::Document
            }
            Some(Appearance::Standard(s)) => {
                if let Some(p) = s.position {
                    (opts.stamp_x, opts.stamp_y) = (p.x, p.y);
                }
                (opts.page_mode, opts.pages) = page_mode(&s.pages);
                SignKind::Document
            }
            None => SignKind::Document,
        };
        let signed = self.signing.sign(kind, &opts).await.map_err(to_status)?;
        Ok(Response::new(SignDocumentResponse {
            document: Some(Document {
                filename: signed.filename,
                content: signed.bytes,
                path: signed.path.display().to_string(),
            }),
            field_names: signed.field_names,
            pages_stamped: signed.pages_stamped as u32,
            level: if signed.ltv {
                PadesLevel::BLt
            } else if signed.timestamped {
                PadesLevel::BT
            } else {
                PadesLevel::BB
            }
            .into(),
        }))
    }
}

/// `/M` (`YYYYMMDDHHmmss±HH'mm'`) → instante UTC.
fn pdf_time(date: &str) -> Option<Timestamp> {
    let d = date.as_bytes();
    if d.len() < 14 || !d[..14].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let num = |a: usize, b: usize| date[a..b].parse::<i64>().ok();
    let (y, mo, da, h, mi, s) = (
        num(0, 4)?,
        num(4, 6)?,
        num(6, 8)?,
        num(8, 10)?,
        num(10, 12)?,
        num(12, 14)?,
    );
    let offset = match d.get(14) {
        Some(b'+') | Some(b'-') if date.len() >= 20 => {
            let sign = if d[14] == b'-' { -1 } else { 1 };
            sign * (num(15, 17)? * 3600 + num(18, 20)? * 60)
        }
        _ => 0,
    };
    // días desde la época (algoritmo de Howard Hinnant, inverso de `civil`)
    let (y2, m2) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + da - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(Timestamp {
        seconds: days * 86_400 + h * 3600 + mi * 60 + s - offset,
        nanos: 0,
    })
}

fn to_info(s: SignatureListing) -> SignatureInfo {
    let kind = if s.field_name.starts_with("NumeracionDigital") {
        SignatureKind::Numerador
    } else if s.is_visto_bueno {
        SignatureKind::VistoBueno
    } else {
        SignatureKind::Standard
    };
    SignatureInfo {
        signing_time: pdf_time(&s.date),
        rect: (s.rect.len() == 4).then(|| Rect {
            llx: s.rect[0],
            lly: s.rect[1],
            urx: s.rect[2],
            ury: s.rect[3],
        }),
        field_name: s.field_name,
        kind: kind.into(),
        signer_name: s.name,
        dni: s.dni,
        subject: s.subject,
        issuer: s.issuer,
        serial_number: s.serial,
        location: s.location.unwrap_or_default(),
        reason: s.reason.unwrap_or_default(),
        page: 0,
    }
}

pub struct DocumentApi {
    signing: SigningUseCases,
    validation: ValidationUseCases,
}

impl DocumentApi {
    pub fn new(signing: SigningUseCases, validation: ValidationUseCases) -> Self {
        Self {
            signing,
            validation,
        }
    }

    async fn bytes(&self, doc: Option<DocumentSource>) -> Result<Vec<u8>, Status> {
        let doc = doc.ok_or_else(|| Status::invalid_argument("falta el documento"))?;
        let r = match doc.source {
            Some(DocSource::Content(b)) => return Ok(b),
            Some(DocSource::Url(url)) => DocumentRef {
                url,
                ..Default::default()
            },
            Some(DocSource::LocalPath(p)) => DocumentRef {
                local_path: p,
                ..Default::default()
            },
            Some(DocSource::Stored(f)) => DocumentRef {
                filename: f.filename,
                subfolder: if f.subfolder.is_empty() {
                    "TEMP".into()
                } else {
                    f.subfolder
                },
                ..Default::default()
            },
            None => return Err(to_status(DomainError::invalid("falta el documento"))),
        };
        signatures::load(
            &self.signing.files,
            &self.signing.downloader,
            &self.signing.config.documents_path,
            &r,
        )
        .await
        .map_err(to_status)
    }
}

#[tonic::async_trait]
impl DocumentService for DocumentApi {
    async fn list_signatures(
        &self,
        req: Request<ListSignaturesRequest>,
    ) -> Result<Response<ListSignaturesResponse>, Status> {
        let bytes = self.bytes(req.into_inner().document).await?;
        let signatures = signatures::list(&bytes)
            .map_err(to_status)?
            .into_iter()
            .map(to_info)
            .collect();
        Ok(Response::new(ListSignaturesResponse { signatures }))
    }

    async fn validate_document(
        &self,
        req: Request<ValidateDocumentRequest>,
    ) -> Result<Response<ValidateDocumentResponse>, Status> {
        let bytes = self.bytes(req.into_inner().document).await?;
        let results = self
            .validation
            .validate_bytes(&bytes)
            .await
            .map_err(to_status)?;
        let signatures: Vec<SignatureValidation> = results
            .into_iter()
            .map(|r| {
                let c = r.check;
                SignatureValidation {
                    valid: c.valid(),
                    intact: c.intact,
                    signature_valid: c.signature_valid,
                    trusted: c.trusted,
                    // Las raíces de confianza son las de la TSL (más las que configure la entidad).
                    issuer_accredited: c.trusted,
                    coverage: match c.coverage {
                        VCoverage::EntireFile => Coverage::EntireFile,
                        VCoverage::EntireRevision => Coverage::EntireRevision,
                        VCoverage::Partial => Coverage::Partial,
                    }
                    .into(),
                    revocation: match c.revocation {
                        VRevocation::Good => RevocationStatus::Good,
                        VRevocation::Revoked => RevocationStatus::Revoked,
                        VRevocation::Unknown => RevocationStatus::Unknown,
                    }
                    .into(),
                    timestamp: c.timestamp.map(|s| Timestamp {
                        seconds: s,
                        nanos: 0,
                    }),
                    has_ltv: c.has_ltv,
                    problems: c.problems,
                    signature: Some(to_info(r.listing)),
                }
            })
            .collect();
        Ok(Response::new(ValidateDocumentResponse {
            valid: !signatures.is_empty() && signatures.iter().all(|s| s.valid),
            signatures,
        }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pdf_time_utc() {
        // 2026-05-06 15:53:57 -05:00 == 20:53:57 UTC
        assert_eq!(
            super::pdf_time("20260506155357-05'00'").unwrap().seconds,
            1_778_100_837
        );
        assert!(super::pdf_time("x").is_none());
    }
}
