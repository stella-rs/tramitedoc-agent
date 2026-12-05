//! DNIe 3.0 over PC/SC, per RENIEC's APDU manual: IAS applet, PIN reference 03, signing key 0x82.

use td_domain::model::DigestAlgorithm;
use td_domain::{DomainError, Result};
use tracing::warn;

use super::{AID_GENERIC, CardTransport, verify_pin};

/// IDEMIA IAS applet, from RENIEC's "Manual Comandos APDUs" for the new card.
const AID_IAS: &[u8] = &[
    0xa0, 0x00, 0x00, 0x00, 0x77, 0x03, 0x0c, 0x60, 0x00, 0x00, 0x00, 0xfe, 0x00, 0x00, 0x05, 0x00,
];
/// Signing certificate file (CE81 authentication, CE83 encryption).
const SIGNING_CERT: [u8; 2] = [0xce, 0x82];
/// The PIN ("PIN Auth") protecting the three private keys.
pub(super) const PIN_REF: u8 = 0x03;
/// MSE SET DST: signing private key 0x82, algorithm 0x42 (RSA PKCS#1 v1.5 with SHA-256; the
/// card builds the DigestInfo).
const MSE_SIGN: &[u8] = &[0x84, 0x01, 0x82, 0x80, 0x01, 0x42];

/// Shown to the user (error message) when a DNIe 3.0 refuses the commands without a
/// secure channel (PACE with the CAN), which this agent does not open.
pub const DNIE_V3_UNSUPPORTED: &str = "Este DNIe 3.0 pide un canal seguro que este agente todavía \
     no puede abrir en macOS ni Linux. Firme en Windows con el controlador de RENIEC, o con un \
     certificado digital instalado en el equipo.";

/// Selects the signing certificate file and reads it.
pub(super) fn read_certificate(card: &mut dyn CardTransport) -> Result<Vec<u8>> {
    select_pki(card)?;
    let ef = [&[0x00, 0xa4, 0x02, 0x04, 0x02][..], &SIGNING_CERT].concat();
    check(card, &ef, "SELECT EF CE82")?;
    read_binary(card)
}

/// SW of "security status not satisfied" and secure-messaging errors: the card wants PACE.
pub(super) fn needs_secure_channel(sw: u16) -> bool {
    matches!(sw, 0x6982 | 0x6987 | 0x6988)
}

/// Like `check`, but a secure-channel refusal becomes `Unavailable` (shown to the user).
fn check(card: &mut dyn CardTransport, apdu: &[u8], label: &str) -> Result<()> {
    let (_, sw) = card.transmit(apdu)?;
    match sw {
        0x9000 => Ok(()),
        sw if needs_secure_channel(sw) => {
            warn!("DNIe 3.0: {label} rechazado ({sw:04X}), pide canal seguro");
            Err(DomainError::unavailable(DNIE_V3_UNSUPPORTED))
        }
        sw => Err(DomainError::internal(format!("{label} falló: SW={sw:04X}"))),
    }
}

/// Selects the IAS applet and the PKI application inside it.
fn select_pki(card: &mut dyn CardTransport) -> Result<()> {
    let ias = [&[0x00, 0xa4, 0x04, 0x0c, AID_IAS.len() as u8][..], AID_IAS].concat();
    check(card, &ias, "SELECT IAS")?;
    let pki = [
        &[0x00, 0xa4, 0x04, 0x0c, AID_GENERIC.len() as u8][..],
        AID_GENERIC,
    ]
    .concat();
    check(card, &pki, "SELECT PKI")
}

/// Total length of a DER element from its header (`None` if it is not complete yet).
fn der_len(b: &[u8]) -> Option<usize> {
    let first = *b.get(1)? as usize;
    if first < 0x80 {
        return Some(2 + first);
    }
    let n = first & 0x7f;
    if n == 0 || n > 3 || b.len() < 2 + n {
        return None;
    }
    Some(
        2 + n
            + b[2..2 + n]
                .iter()
                .fold(0, |acc, &x| (acc << 8) | x as usize),
    )
}

/// READ BINARY in 255-byte blocks until the certificate's DER length or "end of file" (6282,
/// which still carries the last block).
fn read_binary(card: &mut dyn CardTransport) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let off = out.len();
        if off > 0x7fff {
            return Err(DomainError::internal("Certificado demasiado grande"));
        }
        let (data, sw) = card.transmit(&[0x00, 0xb0, (off >> 8) as u8, off as u8, 0xff])?;
        match sw {
            0x9000 | 0x6282 => out.extend(&data),
            sw if needs_secure_channel(sw) => {
                return Err(DomainError::unavailable(DNIE_V3_UNSUPPORTED));
            }
            // Reading past the end of the file.
            0x6b00 if off > 0 => break,
            sw => {
                return Err(DomainError::internal(format!(
                    "READ BINARY falló: SW={sw:04X}"
                )));
            }
        }
        let complete = der_len(&out).is_some_and(|n| out.len() >= n);
        if sw == 0x6282 || data.is_empty() || complete {
            break;
        }
    }
    Ok(out)
}

/// DNIe 3.0: the card takes the bare SHA-256 hash and adds the DigestInfo itself.
pub(super) fn sign(
    card: &mut dyn CardTransport,
    pin: &str,
    algorithm: DigestAlgorithm,
    digest: &[u8],
) -> Result<Vec<u8>> {
    if algorithm != DigestAlgorithm::Sha256 || digest.len() != 32 {
        return Err(DomainError::InvalidParams(
            "El DNIe 3.0 solo firma con SHA-256".into(),
        ));
    }
    select_pki(card)?;
    verify_pin(card, pin, PIN_REF)?;
    let mse = [
        &[0x00, 0x22, 0x41, 0xb6, MSE_SIGN.len() as u8][..],
        MSE_SIGN,
    ]
    .concat();
    check(card, &mse, "MSE SET V3")?;
    let apdu = [&[0x00, 0x2a, 0x9e, 0x9a, 0x20][..], digest].concat();
    let (sig, sw) = card
        .transmit(&apdu)
        .map_err(|e| DomainError::internal(format!("Token desconectado durante la firma: {e}")))?;
    match sw {
        0x9000 => Ok(sig),
        sw if needs_secure_channel(sw) => Err(DomainError::unavailable(DNIE_V3_UNSUPPORTED)),
        sw => Err(DomainError::internal(format!("PSO:CDS falló: {sw:04X}"))),
    }
}
