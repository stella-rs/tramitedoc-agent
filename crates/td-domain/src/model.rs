//! Entidades del dominio.

use std::path::PathBuf;

/// Algoritmo de digest usado al firmar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestAlgorithm {
    Sha256,
    Sha384,
    Sha512,
}

impl DigestAlgorithm {
    /// Longitud del digest en bytes.
    pub fn output_len(self) -> usize {
        match self {
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    /// Prefijo DER de `DigestInfo` (PKCS#1 v1.5) para este algoritmo.
    pub fn digest_info_prefix(self) -> &'static [u8] {
        match self {
            Self::Sha256 => &[
                0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x01, 0x05, 0x00, 0x04, 0x20,
            ],
            Self::Sha384 => &[
                0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x02, 0x05, 0x00, 0x04, 0x30,
            ],
            Self::Sha512 => &[
                0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
                0x03, 0x05, 0x00, 0x04, 0x40,
            ],
        }
    }

    /// `DigestInfo` completo: prefijo + digest.
    pub fn digest_info(self, digest: &[u8]) -> Vec<u8> {
        [self.digest_info_prefix(), digest].concat()
    }
}

/// Certificado X.509 en DER, tal como lo entrega un almacén.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDer(pub Vec<u8>);

/// Datos del agente para `health_check` / `SystemService.GetInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInfo {
    pub version: String,
    /// "windows" | "darwin" | "linux" (mismos valores que `platform.system().lower()`).
    pub platform: String,
    pub documents_path: PathBuf,
}

/// Información del equipo para `get_machine_info`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MachineInfo {
    pub hostname: String,
    pub username: String,
    pub ip_address: String,
    pub mac_address: String,
    pub platform: String,
    pub platform_release: String,
    pub platform_version: String,
    pub architecture: String,
    pub agent_version: String,
    pub websocket_port: u16,
}

/// Aplicación de firma instalada (ReFirma, Firma Perú, Firma ONPE).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignApp {
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: String,
    pub is_default: bool,
}

/// Archivo guardado en `documents_path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedFile {
    pub path: PathBuf,
    pub filename: String,
}

/// Archivo leído, con su contenido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileContent {
    pub filename: String,
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

/// Resultado de convertir a PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedPdf {
    pub file: FileContent,
    /// La conversión falló y se devolvió un PDF previo con el mismo nombre.
    pub used_existing_pdf: bool,
}

/// Resultado de la limpieza de TEMP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CleanupReport {
    pub deleted_files: usize,
    pub deleted_bytes: u64,
}

// ---------------------------------------------------------------------------
// Fase 2: certificados
// ---------------------------------------------------------------------------

/// Certificado de firma disponible en el equipo, como lo devuelve
/// `list_certificates`. Las fechas son segundos Unix (UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateInfo {
    pub id: String,
    /// RFC 4514 con el mismo formato que `cryptography` (orden invertido).
    pub subject: String,
    pub issuer: String,
    /// Número de serie en hexadecimal, sin ceros a la izquierda.
    pub serial_number: String,
    pub not_before: i64,
    pub not_after: i64,
    pub common_name: String,
    pub is_valid: bool,
    /// Origen: `dnie-v2-native`, `macos-keychain`, `windows-capi-my-store`, ...
    pub source: String,
    pub dni: String,
    pub der: CertificateDer,
}

/// Detalle técnico de un certificado (`certificate_details`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateDetails {
    pub subject: String,
    pub issuer: String,
    /// Número de serie en decimal.
    pub serial_number: String,
    pub not_before: i64,
    pub not_after: i64,
    /// Hash del algoritmo de firma del certificado ("sha256", ...) o "unknown".
    pub signature_hash: String,
}

/// Emisores acreditados por INDECOPI (TSL), en los tres niveles de
/// comparación del agente Python. Vacío = TSL no disponible (fail-open).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedIssuers {
    /// DER del `Name` del sujeto de cada CA.
    pub subject_ders: std::collections::HashSet<Vec<u8>>,
    /// RFC 4514 en minúsculas.
    pub subject_strings: std::collections::HashSet<String>,
    /// Valores de `O=` en minúsculas (CAs antiguas de un mismo prestador).
    pub organizations: std::collections::HashSet<String>,
    /// Certificados (DER) de las CAs de la TSL: raíces de confianza para validar.
    pub certificates: Vec<Vec<u8>>,
}

impl TrustedIssuers {
    pub fn is_empty(&self) -> bool {
        self.subject_ders.is_empty()
            && self.subject_strings.is_empty()
            && self.organizations.is_empty()
    }
}
