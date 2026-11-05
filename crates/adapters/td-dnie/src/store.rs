//! El DNIe como `CertificateStore` (macOS y Linux; en Windows el DNIe entra
//! por el almacén MY a través del minidriver de RENIEC).

use std::sync::Arc;

use td_domain::model::{CertificateDer, CertificateInfo, DigestAlgorithm};
use td_domain::ports::{BoxFuture, Clock, Signer};
use td_domain::{DomainError, Result};
use td_x509::{ParsedCert, models};
use tracing::{info, warn};

use crate::apdu::{self, CardTransport, DnieVersion};
use crate::pcsc_card::PcscCard;

/// Abre la tarjeta. Reemplazable en pruebas.
pub type CardOpener = Arc<dyn Fn() -> Result<Box<dyn CardTransport + Send>> + Send + Sync>;

pub struct DnieStore {
    open: CardOpener,
    clock: Arc<dyn Clock>,
}

impl DnieStore {
    pub fn pcsc(clock: Arc<dyn Clock>) -> Self {
        Self::with_opener(
            Arc::new(|| {
                PcscCard::open_first().map(|c| Box::new(c) as Box<dyn CardTransport + Send>)
            }),
            clock,
        )
    }

    pub fn with_opener(open: CardOpener, clock: Arc<dyn Clock>) -> Self {
        Self { open, clock }
    }

    /// Lee el certificado de firma: (versión, DER recortado).
    fn read(open: &CardOpener) -> Result<(DnieVersion, ParsedCert)> {
        let mut card = open()?;
        let version = apdu::detect_version(&card.atr());
        match version {
            DnieVersion::V1 => info!("DNIe V1 detectado."),
            DnieVersion::V2 => info!("DNIe V2 detectado."),
            DnieVersion::V3 => warn!("DNIe V3 detectado. No soportado."),
            DnieVersion::Unknown => {}
        }
        let raw = apdu::read_certificate(card.as_mut(), version)?;
        // Python construía un certificado "sintético" con una clave falsa si el
        // DER no se podía parsear; eso produce firmas inválidas. Aquí es un error.
        let cert = ParsedCert::from_der(&raw)
            .map_err(|_| DomainError::internal("No se pudo leer el certificado de la tarjeta"))?;
        Ok((version, cert))
    }

    async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(CardOpener) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let open = self.open.clone();
        tokio::task::spawn_blocking(move || f(open))
            .await
            .map_err(|e| DomainError::internal(e.to_string()))?
    }
}

impl td_domain::ports::CertificateStore for DnieStore {
    fn name(&self) -> &'static str {
        "DNIe"
    }

    fn best_effort(&self) -> bool {
        true
    }

    fn list<'a>(&'a self, _can: &'a str) -> BoxFuture<'a, Result<Vec<CertificateInfo>>> {
        Box::pin(async move {
            info!("Iniciando detección de hardware DNIe...");
            let now = self.clock.now_unix();
            let (version, cert) = self.blocking(|open| Self::read(&open)).await?;
            let source = if version == DnieVersion::V1 {
                "dnie-v1-native"
            } else {
                "dnie-v2-native"
            };
            // El agente Python no filtra el DNIe por CAN.
            Ok(vec![models::dnie(&cert, source, now)])
        })
    }

    /// El DNIe tiene un solo certificado de firma: responde a cualquier id
    /// (igual que el agente Python, que no compara el id).
    fn find<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<Option<CertificateDer>>> {
        Box::pin(async move {
            let (_, cert) = self.blocking(|open| Self::read(&open)).await?;
            Ok(Some(CertificateDer(cert.der)))
        })
    }

    fn signer<'a>(
        &'a self,
        _id: &'a str,
        pin: &'a str,
    ) -> BoxFuture<'a, Result<Option<Box<dyn Signer>>>> {
        Box::pin(async move {
            let (_, cert) = self.blocking(|open| Self::read(&open)).await?;
            Ok(Some(Box::new(DnieSigner {
                open: self.open.clone(),
                pin: pin.to_string(),
                chain: vec![CertificateDer(cert.der)],
            }) as Box<dyn Signer>))
        })
    }
}

/// Abre la tarjeta en cada firma, como el agente Python (la tarjeta puede
/// retirarse entre el listado y la firma).
pub struct DnieSigner {
    open: CardOpener,
    pin: String,
    chain: Vec<CertificateDer>,
}

impl Signer for DnieSigner {
    fn certificate_chain(&self) -> &[CertificateDer] {
        &self.chain
    }

    fn sign_digest<'a>(
        &'a self,
        algorithm: DigestAlgorithm,
        digest: &'a [u8],
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        let (open, pin, digest) = (self.open.clone(), self.pin.clone(), digest.to_vec());
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let mut card = open()?;
                let version = apdu::detect_version(&card.atr());
                apdu::sign(card.as_mut(), version, &pin, algorithm, &digest)
            })
            .await
            .map_err(|e| DomainError::internal(e.to_string()))?
        })
    }
}
