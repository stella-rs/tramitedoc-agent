//! Incremental PAdES signing with a classic `/Prev` xref (as 1.x: Firma ONPE broke on chained xref streams).

mod prepare;
mod xobject;

use lopdf::ObjectId;
use sha2::{Digest, Sha256};
use td_domain::model::DigestAlgorithm;
use td_domain::ports::{Signer, Timestamper};
use td_domain::{DomainError, Result};

use crate::appearance::Appearance;
use crate::cms::PreparedCms;
use crate::der::civil;
use crate::document::PdfDocument;
use crate::revision;
use prepare::{BYTE_RANGE_PLACEHOLDER, Prepared, prepare};

/// Signing time with its UTC offset (Peru: -300 minutes).
#[derive(Debug, Clone, Copy)]
pub struct SigningTime {
    pub unix: i64,
    pub utc_offset_minutes: i32,
}

impl SigningTime {
    /// `D:YYYYMMDDHHmmss-05'00'`
    pub fn pdf_date(&self) -> String {
        let (y, mo, d, h, mi, s) = civil(self.unix + self.utc_offset_minutes as i64 * 60);
        let off = self.utc_offset_minutes.abs();
        let sign = if self.utc_offset_minutes < 0 {
            '-'
        } else {
            '+'
        };
        format!(
            "D:{y:04}{mo:02}{d:02}{h:02}{mi:02}{s:02}{sign}{:02}'{:02}'",
            off / 60,
            off % 60
        )
    }
}

pub struct SignatureSpec {
    pub field_name: String,
    /// Page (0-based).
    pub page_index: usize,
    /// `[llx, lly, urx, ury]` in unrotated page space.
    pub rect: [f64; 4],
    pub appearance: Appearance,
    pub reason: String,
    pub location: String,
    pub contact_info: String,
    pub time: SigningTime,
}

/// Bytes reserved for the CMS: chain + signature + timestamp, with slack.
fn reserved_bytes(chain_len: usize, with_timestamp: bool) -> usize {
    8192 + chain_len + if with_timestamp { 12_288 } else { 0 }
}

/// A document being signed: it is parsed and hashed once, however many signatures it gets
/// (each one only adds its own revision).
pub struct SigningSession {
    pdf: PdfDocument,
    pages: Vec<ObjectId>,
    /// SHA-256 state after `pdf.bytes`.
    file_hash: Sha256,
}

impl SigningSession {
    pub fn new(pdf: PdfDocument) -> Self {
        Self {
            pages: pdf.page_ids(),
            file_hash: Sha256::new_with_prefix(&pdf.bytes),
            pdf,
        }
    }

    /// The document with every signature added so far.
    pub fn into_bytes(self) -> Vec<u8> {
        self.pdf.bytes
    }

    /// Adds one signature. Takes the session by value: after an error there is no half-signed document.
    pub async fn sign(
        self,
        spec: &SignatureSpec,
        signer: &dyn Signer,
        timestamper: Option<&dyn Timestamper>,
    ) -> Result<Self> {
        let Self {
            mut pdf,
            pages,
            file_hash,
        } = self;
        let page_id = *pages.get(spec.page_index).ok_or_else(|| {
            DomainError::invalid(format!("El PDF no tiene la página {}", spec.page_index + 1))
        })?;
        let chain = signer.certificate_chain().to_vec();
        let chain_len: usize = chain.iter().map(|c| c.0.len()).sum();
        let reserved = reserved_bytes(chain_len, timestamper.is_some());

        let Prepared {
            rev,
            sig_id,
            contents_rel,
        } = prepare(&pdf, page_id, spec, reserved)?;
        let seed = [spec.field_name.as_bytes(), &spec.time.unix.to_be_bytes()].concat();
        let signed_len = pdf.bytes.len();
        let body = revision::append(&mut pdf, rev, file_hash.clone(), &seed)[&sig_id];
        let out = &mut pdf.bytes;
        let contents_at = body + contents_rel;
        let byte_range_at = body + b"<</ByteRange ".len();

        // ByteRange and digest
        let contents_end = contents_at + reserved * 2 + 2; // `<` + hex + `>`
        let byte_range = format!(
            "[0 {contents_at} {contents_end} {}",
            out.len() - contents_end
        );
        if byte_range.len() + 1 > BYTE_RANGE_PLACEHOLDER.len() {
            return Err(DomainError::internal("ByteRange no cabe en el marcador"));
        }
        let padded = format!(
            "{byte_range}{}]",
            " ".repeat(BYTE_RANGE_PLACEHOLDER.len() - byte_range.len() - 1)
        );
        out[byte_range_at..byte_range_at + padded.len()].copy_from_slice(padded.as_bytes());

        let content_digest = file_hash
            .clone()
            .chain_update(&out[signed_len..contents_at])
            .chain_update(&out[contents_end..])
            .finalize();

        // CMS
        let cms = PreparedCms::new(&chain, &content_digest)?;
        let (alg, to_sign) = cms.digest_to_sign();
        let signature = signer.sign_digest(alg, &to_sign).await?;
        let token = match timestamper {
            Some(tsa) => Some(
                tsa.timestamp(DigestAlgorithm::Sha256, &Sha256::digest(&signature))
                    .await?,
            ),
            None => None,
        };
        let der = cms.finish(&signature, token.as_deref())?;
        if der.len() > reserved {
            return Err(DomainError::internal(format!(
                "La firma ({} bytes) no cabe en el espacio reservado ({reserved})",
                der.len()
            )));
        }
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let slot = &mut out[contents_at + 1..contents_at + 1 + der.len() * 2];
        for (pair, b) in slot.as_chunks_mut::<2>().0.iter_mut().zip(&der) {
            pair[0] = HEX[(b >> 4) as usize];
            pair[1] = HEX[(b & 0x0f) as usize];
        }
        let file_hash = file_hash.chain_update(&pdf.bytes[signed_len..]);
        Ok(Self {
            pdf,
            pages,
            file_hash,
        })
    }
}

/// Signs `pdf` once and returns the PDF with the new revision.
pub async fn sign_pdf(
    pdf_bytes: &[u8],
    spec: &SignatureSpec,
    signer: &dyn Signer,
    timestamper: Option<&dyn Timestamper>,
) -> Result<Vec<u8>> {
    let session = SigningSession::new(PdfDocument::parse(pdf_bytes)?);
    Ok(session.sign(spec, signer, timestamper).await?.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_date_peru() {
        let t = SigningTime {
            unix: 1_778_100_837,
            utc_offset_minutes: -300,
        };
        assert_eq!(t.pdf_date(), "D:20260506155357-05'00'");
    }
}
