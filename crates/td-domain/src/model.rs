//! Entidades del dominio.

use std::path::PathBuf;

/// Algoritmo de digest usado al firmar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestAlgorithm {
    Sha256,
    Sha384,
    Sha512,
}

/// Referencia opaca a un certificado del equipo (almacén del SO, DNIe, PKCS#11).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CertificateId(pub String);

/// Certificado X.509 en DER, tal como lo entrega un almacén.
#[derive(Debug, Clone)]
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
