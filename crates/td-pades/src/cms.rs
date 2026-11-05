//! CMS `SignedData` desacoplado con atributos firmados PAdES (CAdES-BES).
//!
//! Atributos firmados: `content-type`, `message-digest` y
//! `signing-certificate-v2` (ESS). PAdES baseline **no** permite
//! `signing-time` en los atributos: la fecha va en `/M` del diccionario.

use sha2::{Digest, Sha256};
use td_domain::model::{CertificateDer, DigestAlgorithm};
use td_domain::{DomainError, Result};
use td_x509::ParsedCert;
use td_x509::cert::KeyKind;
use x509_cert::der::Encode;

use crate::der::{ctx, null, octets, oid, seq, set_of, small_int, tlv, uint};

pub const OID_DATA: &str = "1.2.840.113549.1.7.1";
pub const OID_SIGNED_DATA: &str = "1.2.840.113549.1.7.2";
const OID_CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
const OID_MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
const OID_SIGNING_CERT_V2: &str = "1.2.840.113549.1.9.16.2.47";
pub const OID_SIGNATURE_TIMESTAMP: &str = "1.2.840.113549.1.9.16.2.14";
pub const OID_SHA256: &str = "2.16.840.1.101.3.4.2.1";
const OID_RSA: &str = "1.2.840.113549.1.1.1";
const OID_ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";

fn attribute(oid_str: &str, value: Vec<u8>) -> Vec<u8> {
    seq(&[oid(oid_str), set_of(vec![value])])
}

fn sha256_alg() -> Vec<u8> {
    // RFC 5754: para SHA-2 los parámetros se omiten.
    seq(&[oid(OID_SHA256)])
}

/// Firma CMS en preparación: ya tiene los atributos firmados.
pub struct PreparedCms {
    signer: ParsedCert,
    chain: Vec<CertificateDer>,
    /// `SignedAttributes` codificados como SET (lo que se firma).
    signed_attrs_set: Vec<u8>,
}

impl PreparedCms {
    /// `content_digest`: SHA-256 de los rangos firmados del PDF.
    pub fn new(chain: &[CertificateDer], content_digest: &[u8]) -> Result<Self> {
        let leaf = chain
            .first()
            .ok_or_else(|| DomainError::internal("el firmante no tiene certificado"))?;
        let signer = ParsedCert::from_der(&leaf.0)?;
        let tbs = &signer.cert.tbs_certificate;
        let issuer = tbs
            .issuer
            .to_der()
            .map_err(|e| DomainError::internal(e.to_string()))?;
        let serial = uint(tbs.serial_number.as_bytes());

        // ESSCertIDv2 { certHash, issuerSerial { GeneralNames{ [4] Name }, serial } }
        let ess = seq(&[seq(&[seq(&[
            octets(&Sha256::digest(&signer.der)),
            seq(&[seq(&[ctx(4, &issuer)]), serial.clone()]),
        ])])]);

        let signed_attrs_set = set_of(vec![
            attribute(OID_CONTENT_TYPE, oid(OID_DATA)),
            attribute(OID_MESSAGE_DIGEST, octets(content_digest)),
            attribute(OID_SIGNING_CERT_V2, ess),
        ]);
        Ok(Self {
            signer,
            chain: chain.to_vec(),
            signed_attrs_set,
        })
    }

    /// Lo que debe firmar el `Signer`: SHA-256 de los atributos firmados.
    pub fn digest_to_sign(&self) -> (DigestAlgorithm, Vec<u8>) {
        (
            DigestAlgorithm::Sha256,
            Sha256::digest(&self.signed_attrs_set).to_vec(),
        )
    }

    /// `ContentInfo` final. `timestamp_token`: token RFC 3161 sobre `signature`.
    pub fn finish(&self, signature: &[u8], timestamp_token: Option<&[u8]>) -> Result<Vec<u8>> {
        let sig_alg = match self.signer.key_kind() {
            KeyKind::Rsa => seq(&[oid(OID_RSA), null()]),
            KeyKind::EcP256 | KeyKind::EcP384 => seq(&[oid(OID_ECDSA_SHA256)]),
            KeyKind::Other => {
                return Err(DomainError::invalid(
                    "tipo de clave no soportado para firmar",
                ));
            }
        };
        let tbs = &self.signer.cert.tbs_certificate;
        let issuer = tbs
            .issuer
            .to_der()
            .map_err(|e| DomainError::internal(e.to_string()))?;
        let sid = seq(&[issuer, uint(tbs.serial_number.as_bytes())]);

        // [0] IMPLICIT SET: mismo contenido, etiqueta 0xA0.
        let signed_attrs = tlv(
            0xa0,
            crate::der::read(&self.signed_attrs_set)
                .expect("SET propio")
                .0
                .content,
        );
        let mut signer_info = vec![
            small_int(1),
            sid,
            sha256_alg(),
            signed_attrs,
            sig_alg,
            octets(signature),
        ];
        if let Some(token) = timestamp_token {
            let unsigned = set_of(vec![attribute(OID_SIGNATURE_TIMESTAMP, token.to_vec())]);
            signer_info.push(tlv(
                0xa1,
                crate::der::read(&unsigned).expect("SET propio").0.content,
            ));
        }

        let certs: Vec<Vec<u8>> = self.chain.iter().map(|c| c.0.clone()).collect();
        let certs_set = set_of(certs);
        let signed_data = seq(&[
            small_int(1),
            set_of(vec![sha256_alg()]),
            seq(&[oid(OID_DATA)]),
            tlv(
                0xa0,
                crate::der::read(&certs_set).expect("SET propio").0.content,
            ),
            set_of(vec![seq(&signer_info)]),
        ]);
        Ok(seq(&[oid(OID_SIGNED_DATA), ctx(0, &signed_data)]))
    }
}

/// Certificado del firmante de un `ContentInfo` CMS (el que coincide con el
/// `sid` del primer `SignerInfo`; si no se encuentra, el primero).
pub fn signer_certificate(contents: &[u8]) -> Option<Vec<u8>> {
    use crate::der::{children, read};
    let (ci, _) = read(contents)?;
    let ci = children(ci.content)?;
    let signed_data = read(ci.get(1)?.content)?.0;
    let sd = children(signed_data.content)?;
    let certs: Vec<Vec<u8>> = sd
        .iter()
        .find(|t| t.tag == 0xa0)
        .and_then(|t| children(t.content))
        .map(|c| c.iter().map(|t| t.raw.to_vec()).collect())
        .unwrap_or_default();
    let signer_infos = sd.iter().rev().find(|t| t.tag == 0x31)?;
    let first = children(signer_infos.content)?.into_iter().next()?;
    let sid = children(first.content)?.get(1).map(|t| t.raw.to_vec());
    let matches = |cert: &Vec<u8>| {
        let Some(sid) = &sid else { return false };
        // issuerAndSerialNumber = SEQ { issuer, serial }: ambos aparecen en el TBS.
        let Some(parts) = children(read(sid).map(|t| t.0.content).unwrap_or_default()) else {
            return false;
        };
        parts.len() == 2
            && [parts[0].raw, parts[1].raw]
                .iter()
                .all(|p| cert.windows(p.len()).any(|w| w == *p))
    };
    certs.iter().find(|c| matches(c)).or(certs.first()).cloned()
}
