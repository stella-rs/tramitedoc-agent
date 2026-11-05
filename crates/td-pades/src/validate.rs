//! Validación de firmas PAdES: integridad, firma, cobertura, cadena de
//! confianza, revocación y sello de tiempo.
//!
//! Corrige dos errores del agente Python: aceptaba PDFs alterados (ignoraba
//! `intact`) y declaraba la cadena verificada aunque no se pudiera construir.

use lopdf::Object;
use td_domain::ports::RevocationSource;
use td_x509::ParsedCert;
use td_x509::ocsp::{self, Status};
use td_x509::path::{self, PathOutcome};
use tracing::debug;

use crate::document::PdfDocument;
use crate::parse::{self, SignedData};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    EntireFile,
    EntireRevision,
    Partial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revocation {
    Good,
    Revoked,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct SignatureValidation {
    pub field_name: String,
    /// El `ByteRange` está dentro del archivo (el criterio de Python).
    pub structural_valid: bool,
    /// El digest de lo firmado coincide con `messageDigest`.
    pub intact: bool,
    /// La firma criptográfica es correcta para el certificado.
    pub signature_valid: bool,
    pub coverage: Coverage,
    /// Hay cadena hasta una raíz de confianza.
    pub trusted: bool,
    pub revocation: Revocation,
    /// Sello de tiempo verificado (segundos Unix).
    pub timestamp: Option<i64>,
    /// El documento tiene DSS (información de validación a largo plazo).
    pub has_ltv: bool,
    pub problems: Vec<String>,
}

impl SignatureValidation {
    /// Válida si está íntegra, bien firmada, sin modificaciones no
    /// incrementales y no revocada. La confianza se informa aparte.
    pub fn valid(&self) -> bool {
        self.structural_valid
            && self.intact
            && self.signature_valid
            && self.coverage != Coverage::Partial
            && self.revocation != Revocation::Revoked
    }
}

pub struct Context<'a> {
    /// Raíces de confianza (TSL de INDECOPI y las que configure la entidad).
    pub anchors: Vec<ParsedCert>,
    /// `None` = sin red (solo lo que trae el PDF).
    pub network: Option<&'a dyn RevocationSource>,
    /// Instante de validación si no hay sello de tiempo.
    pub now: i64,
}

/// Información de validación incrustada (`/DSS`).
#[derive(Debug, Default, Clone)]
pub struct Dss {
    pub certs: Vec<Vec<u8>>,
    pub ocsps: Vec<Vec<u8>>,
    pub crls: Vec<Vec<u8>>,
}

pub fn read_dss(pdf: &PdfDocument) -> Option<Dss> {
    let (_, catalog) = pdf.catalog().ok()?;
    let dss = pdf.resolve(catalog.get(b"DSS").ok()?).as_dict().ok()?;
    let streams = |key: &[u8]| -> Vec<Vec<u8>> {
        dss.get(key)
            .ok()
            .map(|o| pdf.resolve(o))
            .and_then(|o| o.as_array().ok())
            .map(|a| {
                a.iter()
                    .filter_map(|r| pdf.resolve(r).as_stream().ok())
                    .filter_map(|s| {
                        s.decompressed_content()
                            .ok()
                            .or_else(|| Some(s.content.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    Some(Dss {
        certs: streams(b"Certs"),
        ocsps: streams(b"OCSPs"),
        crls: streams(b"CRLs"),
    })
}

/// ¿`bytes[..end]` termina en un `%%EOF` (fin de una revisión)?
fn ends_revision(bytes: &[u8], end: usize) -> bool {
    let head = &bytes[..end.min(bytes.len())];
    let trimmed = head
        .iter()
        .rposition(|b| !b" \r\n\t\0".contains(b))
        .map(|i| &head[..=i])
        .unwrap_or(head);
    trimmed.ends_with(b"%%EOF")
}

fn coverage(bytes: &[u8], br: &[i64]) -> Coverage {
    if br.len() != 4 || br[0] != 0 || br[1] < 0 || br[2] < br[1] || br[3] < 0 {
        return Coverage::Partial;
    }
    let (a, b, end) = (br[1] as usize, br[2] as usize, (br[2] + br[3]) as usize);
    // El hueco sin firmar debe ser exactamente el `/Contents <…>`.
    if bytes.get(a) != Some(&b'<') || bytes.get(b.wrapping_sub(1)) != Some(&b'>') {
        return Coverage::Partial;
    }
    if end == bytes.len() {
        Coverage::EntireFile
    } else if end < bytes.len() && ends_revision(bytes, end) {
        Coverage::EntireRevision
    } else {
        Coverage::Partial
    }
}

/// Completa la cadena descargando emisores por AIA (máximo 4 intentos).
pub async fn build_chain(
    leaf: &ParsedCert,
    pool: &mut Vec<ParsedCert>,
    ctx: &Context<'_>,
    at: i64,
) -> PathOutcome {
    for _ in 0..4 {
        let outcome = path::build(leaf, pool, &ctx.anchors, at);
        let PathOutcome::MissingIssuer { of, .. } = &outcome else {
            return outcome;
        };
        let Some(net) = ctx.network else {
            return outcome;
        };
        let mut added = false;
        for uri in of
            .ca_issuer_uris()
            .into_iter()
            .filter(|u| u.starts_with("http"))
        {
            if let Ok(bytes) = net.fetch(&uri).await {
                for der in certificates_from(&bytes) {
                    if let Ok(c) = ParsedCert::from_der(&der) {
                        debug!("AIA: emisor descargado de {uri}");
                        pool.push(c);
                        added = true;
                    }
                }
            }
        }
        if !added {
            return outcome;
        }
    }
    path::build(leaf, pool, &ctx.anchors, at)
}

/// Certificados de una respuesta AIA: DER, PEM o PKCS#7 "certs-only".
pub fn certificates_from(bytes: &[u8]) -> Vec<Vec<u8>> {
    if let Some(text) = std::str::from_utf8(bytes)
        .ok()
        .filter(|t| t.contains("-----BEGIN"))
    {
        use base64::Engine;
        return text
            .split("-----BEGIN CERTIFICATE-----")
            .skip(1)
            .filter_map(|b| b.split("-----END").next())
            .filter_map(|b| {
                base64::engine::general_purpose::STANDARD
                    .decode(b.chars().filter(|c| !c.is_whitespace()).collect::<String>())
                    .ok()
            })
            .collect();
    }
    if ParsedCert::from_der(bytes).is_ok() {
        return vec![bytes.to_vec()];
    }
    parse::parse_signed_data(bytes)
        .map(|sd| sd.certificates)
        .unwrap_or_default()
}

/// Estado de revocación de `cert`: primero lo incrustado, luego OCSP y CRL en línea.
/// Devuelve también los datos usados (para incrustarlos en LTV).
pub async fn revocation(
    cert: &ParsedCert,
    issuer: &ParsedCert,
    dss: &Dss,
    ctx: &Context<'_>,
) -> (Status, Option<RevocationData>) {
    for resp in &dss.ocsps {
        if let Ok((s, _)) = ocsp::parse_response(resp, cert, issuer) {
            return (s, None);
        }
    }
    for crl in &dss.crls {
        if let Ok(s) = ocsp::crl_status(crl, cert, issuer) {
            return (s, None);
        }
    }
    let Some(net) = ctx.network else {
        return (Status::Unknown, None);
    };
    let request = ocsp::request(cert, issuer);
    for uri in cert
        .ocsp_uris()
        .into_iter()
        .filter(|u| u.starts_with("http"))
    {
        if let Ok(resp) = net.ocsp(&uri, &request).await
            && let Ok((s, raw)) = ocsp::parse_response(&resp, cert, issuer)
        {
            return (s, Some(RevocationData::Ocsp(raw)));
        }
    }
    for uri in cert
        .crl_uris()
        .into_iter()
        .filter(|u| u.starts_with("http"))
    {
        if let Ok(crl) = net.fetch(&uri).await
            && let Ok(s) = ocsp::crl_status(&crl, cert, issuer)
        {
            return (s, Some(RevocationData::Crl(crl)));
        }
    }
    (Status::Unknown, None)
}

#[derive(Debug, Clone)]
pub enum RevocationData {
    Ocsp(Vec<u8>),
    Crl(Vec<u8>),
}

pub async fn validate(
    bytes: &[u8],
    ctx: &Context<'_>,
) -> td_domain::Result<Vec<SignatureValidation>> {
    let pdf = PdfDocument::parse(bytes)?;
    let dss = read_dss(&pdf);
    let has_ltv = dss.is_some();
    let dss = dss.unwrap_or_default();
    let mut out = Vec::new();
    for field in pdf.signature_fields() {
        let Some(sig) = field.value else { continue };
        let mut v = SignatureValidation {
            field_name: field.name.clone(),
            structural_valid: false,
            intact: false,
            signature_valid: false,
            coverage: Coverage::Partial,
            trusted: false,
            revocation: Revocation::Unknown,
            timestamp: None,
            has_ltv,
            problems: Vec::new(),
        };
        let br: Vec<i64> = sig
            .get(b"ByteRange")
            .ok()
            .and_then(|o| pdf.resolve(o).as_array().ok())
            .map(|a| a.iter().filter_map(|x| x.as_i64().ok()).collect())
            .unwrap_or_default();
        v.structural_valid =
            br.len() == 4 && br.iter().all(|x| *x >= 0) && (br[2] + br[3]) as usize <= bytes.len();
        v.coverage = coverage(bytes, &br);
        let contents = match sig.get(b"Contents").ok().map(|o| pdf.resolve(o)) {
            Some(Object::String(s, _)) => s.clone(),
            _ => Vec::new(),
        };
        let Some(sd) = parse::parse_signed_data(&contents) else {
            v.problems.push("la firma no es un CMS legible".into());
            out.push(v);
            continue;
        };
        if !v.structural_valid {
            v.problems
                .push("el ByteRange no está dentro del archivo".into());
            out.push(v);
            continue;
        }
        check_signature(&mut v, bytes, &br, &sd, &dss, ctx).await;
        out.push(v);
    }
    Ok(out)
}

async fn check_signature(
    v: &mut SignatureValidation,
    bytes: &[u8],
    br: &[i64],
    sd: &SignedData,
    dss: &Dss,
    ctx: &Context<'_>,
) {
    let Some(hash) = sd.signer.digest else {
        v.problems.push("algoritmo de digest no soportado".into());
        return;
    };
    let (a, b, c) = (br[1] as usize, br[2] as usize, br[3] as usize);
    let digest = hash.digest_parts(&[&bytes[..a], &bytes[b..b + c]]);
    let Some(cert) = sd
        .signer_certificate()
        .and_then(|c| ParsedCert::from_der(c).ok())
    else {
        v.problems
            .push("la firma no incluye el certificado del firmante".into());
        return;
    };
    (v.intact, v.signature_valid) = sd.verify(&cert.spki_der(), &digest);
    if !v.intact {
        v.problems
            .push("el documento fue modificado después de firmarse".into());
    }
    if !v.signature_valid {
        v.problems
            .push("la firma criptográfica no es válida".into());
    }
    if v.coverage == Coverage::Partial {
        v.problems
            .push("la firma no cubre su revisión completa".into());
    }

    if let Some(token) = &sd.signer.timestamp_token {
        match parse::verify_timestamp(token, &sd.signer.signature) {
            Ok(ts) => v.timestamp = Some(ts.time),
            Err(e) => v.problems.push(format!("sello de tiempo: {e}")),
        }
    }
    let at = v.timestamp.unwrap_or(ctx.now);

    let mut pool: Vec<ParsedCert> = sd
        .certificates
        .iter()
        .chain(&dss.certs)
        .filter_map(|c| ParsedCert::from_der(c).ok())
        .collect();
    match build_chain(&cert, &mut pool, ctx, at).await {
        PathOutcome::Trusted(chain) => {
            v.trusted = true;
            if let Some(issuer) = chain.get(1) {
                let (status, _) = revocation(&cert, issuer, dss, ctx).await;
                v.revocation = match status {
                    Status::Good => Revocation::Good,
                    // Revocado después del sello de tiempo: la firma sigue siendo válida.
                    Status::Revoked(when) if v.timestamp.is_some_and(|t| when > t) => {
                        Revocation::Good
                    }
                    Status::Revoked(_) => Revocation::Revoked,
                    Status::Unknown => Revocation::Unknown,
                };
                if v.revocation == Revocation::Revoked {
                    v.problems
                        .push("el certificado del firmante está revocado".into());
                }
            }
        }
        PathOutcome::MissingIssuer { of, .. } => v.problems.push(format!(
            "no se encontró el emisor de {}",
            of.subject_rfc4514()
        )),
        PathOutcome::UntrustedRoot(chain) => v.problems.push(format!(
            "la raíz {} no es de confianza",
            chain
                .last()
                .map(|c| c.subject_rfc4514())
                .unwrap_or_default()
        )),
        PathOutcome::Expired { subject, .. } => v.problems.push(format!(
            "certificado no vigente en la fecha de validación: {subject}"
        )),
    }
}
