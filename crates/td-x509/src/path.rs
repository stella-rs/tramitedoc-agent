//! Construcción de la cadena de certificación (sin red: el llamador agrega
//! los certificados que descargue por AIA y vuelve a intentar).

use crate::ParsedCert;

#[derive(Debug, Clone)]
pub enum PathOutcome {
    /// Cadena desde el certificado hasta una raíz de confianza (incluida).
    Trusted(Vec<ParsedCert>),
    /// No se encontró el emisor de este certificado (se puede buscar por AIA).
    MissingIssuer {
        chain: Vec<ParsedCert>,
        of: Box<ParsedCert>,
    },
    /// La cadena termina en un certificado autofirmado que no es de confianza.
    UntrustedRoot(Vec<ParsedCert>),
    /// Algún certificado no estaba vigente en el instante de validación.
    Expired {
        chain: Vec<ParsedCert>,
        subject: String,
    },
}

fn is_anchor(cert: &ParsedCert, anchors: &[ParsedCert]) -> bool {
    anchors.iter().any(|a| {
        a.der == cert.der
            || (a.subject_der() == cert.subject_der() && a.spki_der() == cert.spki_der())
    })
}

/// Cadena de `leaf` con emisores de `pool` y `anchors`, vigentes en `at`.
pub fn build(
    leaf: &ParsedCert,
    pool: &[ParsedCert],
    anchors: &[ParsedCert],
    at: i64,
) -> PathOutcome {
    let mut chain = vec![leaf.clone()];
    for _ in 0..10 {
        let current = chain.last().unwrap().clone();
        if !current.is_valid_at(at) {
            return PathOutcome::Expired {
                subject: current.subject_rfc4514(),
                chain,
            };
        }
        if is_anchor(&current, anchors) {
            return PathOutcome::Trusted(chain);
        }
        let issuer = anchors
            .iter()
            .chain(pool)
            .find(|c| c.der != current.der && current.is_issued_by(c));
        match issuer {
            Some(i) if !chain.iter().any(|c| c.der == i.der) => chain.push(i.clone()),
            _ if current.is_self_signed() => return PathOutcome::UntrustedRoot(chain),
            _ => {
                return PathOutcome::MissingIssuer {
                    chain,
                    of: Box::new(current),
                };
            }
        }
    }
    PathOutcome::UntrustedRoot(chain)
}
