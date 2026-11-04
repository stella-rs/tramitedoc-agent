//! Operaciones locales del agente de escritorio (fase 1).
//!
//! Semántica de carpetas heredada del agente Python:
//! - `TEMP`: `documents_path/TEMP` (descargas y archivos firmados).
//! - Año: `documents_path/<año>`; si no se indica, el año actual.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use td_domain::model::{
    AgentInfo, CleanupReport, ConvertedPdf, FileContent, MachineInfo, SavedFile, SignApp,
};
use td_domain::paths::join_inside;
use td_domain::ports::{
    Clock, Downloader, FileStore, Launcher, MachineInfoProvider, PdfConverter, SignAppDetector,
};
use td_domain::{DomainError, Result};
use tracing::{info, warn};

pub const TEMP_DIR: &str = "TEMP";
const TEMP_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

/// Carpeta destino dentro de `documents_path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Folder {
    /// `documents_path/TEMP`.
    Temp,
    /// `documents_path/<año>`; `None` = año actual.
    Year(Option<String>),
}

impl Folder {
    /// Interpreta un valor libre como lo hacía `get_file_path` en Python:
    /// `""` o `"TEMP"` → TEMP; cualquier otro → subcarpeta con ese nombre.
    pub fn from_legacy(value: Option<&str>) -> Self {
        match value {
            None => Folder::Year(None),
            Some("") | Some(TEMP_DIR) => Folder::Temp,
            Some(v) => Folder::Year(Some(v.to_string())),
        }
    }
}

/// Puertos que necesita el agente de escritorio.
#[derive(Clone)]
pub struct DesktopDeps {
    pub files: Arc<dyn FileStore>,
    pub downloader: Arc<dyn Downloader>,
    pub launcher: Arc<dyn Launcher>,
    pub sign_apps: Arc<dyn SignAppDetector>,
    pub machine: Arc<dyn MachineInfoProvider>,
    pub converter: Arc<dyn PdfConverter>,
    pub clock: Arc<dyn Clock>,
}

#[derive(Clone)]
pub struct DesktopUseCases {
    deps: DesktopDeps,
    documents_path: PathBuf,
    version: String,
    platform: String,
}

impl DesktopUseCases {
    pub fn new(
        deps: DesktopDeps,
        documents_path: PathBuf,
        version: impl Into<String>,
        platform: impl Into<String>,
    ) -> Self {
        Self {
            deps,
            documents_path,
            version: version.into(),
            platform: platform.into(),
        }
    }

    pub fn documents_path(&self) -> &Path {
        &self.documents_path
    }

    // -- sistema -----------------------------------------------------------

    pub fn agent_info(&self) -> AgentInfo {
        AgentInfo {
            version: self.version.clone(),
            platform: self.platform.clone(),
            documents_path: self.documents_path.clone(),
        }
    }

    pub fn machine_info(&self) -> MachineInfo {
        self.deps.machine.machine_info()
    }

    pub fn list_sign_apps(&self) -> Vec<SignApp> {
        let apps = self.deps.sign_apps.sign_apps();
        info!("Encontradas {} aplicaciones de firma", apps.len());
        apps
    }

    // -- carpetas -----------------------------------------------------------

    /// Ruta absoluta de una carpeta, creándola si no existe.
    async fn ensure_folder(&self, folder: &Folder) -> Result<PathBuf> {
        let dir = self.folder_path(folder)?;
        if !self.deps.files.exists(&dir).await {
            match folder {
                Folder::Temp => info!("Creando carpeta TEMP"),
                Folder::Year(_) => info!(
                    "Creando carpeta de año: {}",
                    dir.file_name().unwrap_or_default().to_string_lossy()
                ),
            }
            self.deps.files.create_dir_all(&dir).await?;
        }
        Ok(dir)
    }

    fn folder_path(&self, folder: &Folder) -> Result<PathBuf> {
        match folder {
            Folder::Temp => Ok(self.documents_path.join(TEMP_DIR)),
            Folder::Year(Some(year)) => join_inside(&self.documents_path, year),
            Folder::Year(None) => Ok(self
                .documents_path
                .join(self.deps.clock.current_year().to_string())),
        }
    }

    fn file_path(&self, folder: &Folder, filename: &str) -> Result<PathBuf> {
        join_inside(&self.folder_path(folder)?, filename)
    }

    /// Crea `documents_path`, TEMP y la carpeta del año actual.
    pub async fn initialize_folders(&self) -> Result<()> {
        info!(
            "Inicializando estructura de carpetas en: {}",
            self.documents_path.display()
        );
        self.deps.files.create_dir_all(&self.documents_path).await?;
        self.ensure_folder(&Folder::Temp).await?;
        self.ensure_folder(&Folder::Year(None)).await?;
        info!("Estructura de carpetas inicializada correctamente");
        Ok(())
    }

    /// Borra de TEMP los archivos con más de 24 h.
    pub async fn cleanup_temp(&self) -> Result<CleanupReport> {
        info!("Iniciando limpieza de TEMP...");
        let dir = self.documents_path.join(TEMP_DIR);
        if !self.deps.files.is_dir(&dir).await {
            warn!("Carpeta TEMP no existe, omitiendo limpieza");
            return Ok(CleanupReport::default());
        }
        let report = self
            .deps
            .files
            .delete_older_than(&dir, TEMP_MAX_AGE)
            .await?;
        if report.deleted_files > 0 {
            info!(
                "Limpieza TEMP completa: {} archivos eliminados ({:.2} MB liberados)",
                report.deleted_files,
                report.deleted_bytes as f64 / (1024.0 * 1024.0)
            );
        } else {
            info!("Limpieza TEMP completa: sin archivos para eliminar");
        }
        Ok(report)
    }

    // -- archivos -----------------------------------------------------------

    async fn download_into(&self, url: &str, dest: &Path) -> Result<()> {
        info!("Descargando archivo desde: {url}");
        let bytes = self.deps.downloader.download(url).await?;
        if let Some(parent) = dest.parent() {
            self.deps.files.create_dir_all(parent).await?;
        }
        self.deps.files.write(dest, &bytes).await?;
        info!("Descargados {} bytes → {}", bytes.len(), dest.display());
        Ok(())
    }

    /// Descarga a `folder` y, si `open`, abre el archivo con el SO.
    pub async fn download(
        &self,
        url: &str,
        folder: &Folder,
        filename: &str,
        open: bool,
    ) -> Result<SavedFile> {
        self.ensure_folder(folder).await?;
        let path = self.file_path(folder, filename)?;
        self.download_into(url, &path).await?;
        if open {
            self.deps.launcher.open_file(&path)?;
        }
        Ok(SavedFile {
            path,
            filename: filename.to_string(),
        })
    }

    /// Guarda `bytes` en `folder` y, si `open`, abre el archivo con el SO.
    pub async fn save(
        &self,
        bytes: &[u8],
        folder: &Folder,
        filename: &str,
        open: bool,
    ) -> Result<SavedFile> {
        self.ensure_folder(folder).await?;
        let path = self.file_path(folder, filename)?;
        if let Some(parent) = path.parent() {
            self.deps.files.create_dir_all(parent).await?;
        }
        self.deps.files.write(&path, bytes).await?;
        if open {
            self.deps.launcher.open_file(&path)?;
        }
        Ok(SavedFile {
            path,
            filename: filename.to_string(),
        })
    }

    pub async fn read(&self, folder: &Folder, filename: &str) -> Result<FileContent> {
        let path = self.file_path(folder, filename)?;
        info!("Leyendo archivo: {}", path.display());
        if !self.deps.files.exists(&path).await {
            return Err(DomainError::not_found(format!(
                "Archivo no encontrado: {}",
                path.display()
            )));
        }
        let bytes = self.deps.files.read(&path).await?;
        info!("Leídos {} bytes del archivo", bytes.len());
        Ok(FileContent {
            filename: filename.to_string(),
            path,
            bytes,
        })
    }

    /// Abre una subcarpeta de `documents_path` (vacío o "/" = la raíz).
    pub async fn open_folder(&self, subfolder: &str) -> Result<PathBuf> {
        let path = if subfolder.is_empty() || subfolder == "/" {
            self.documents_path.clone()
        } else {
            join_inside(&self.documents_path, subfolder)?
        };
        if !self.deps.files.exists(&path).await {
            return Err(DomainError::not_found(format!(
                "La carpeta no existe: {}",
                py_repr(subfolder)
            )));
        }
        self.deps.launcher.open_folder(&path)?;
        info!("Carpeta abierta correctamente: {}", path.display());
        Ok(path)
    }

    /// Convierte a PDF. Si no hay conversor pero existe un PDF con el mismo
    /// nombre base, lo devuelve (comportamiento heredado).
    pub async fn convert_to_pdf(&self, folder: &Folder, filename: &str) -> Result<ConvertedPdf> {
        let source = self.file_path(folder, filename)?;
        if !self.deps.files.exists(&source).await {
            return Err(DomainError::not_found(format!(
                "El archivo no existe: {}",
                source.display()
            )));
        }
        let existing_pdf = source.with_extension("pdf");
        let output_dir = source
            .parent()
            .unwrap_or(&self.documents_path)
            .to_path_buf();

        info!("Intentando convertir docx a pdf: {filename}");
        let (pdf_path, used_existing_pdf) = match self
            .deps
            .converter
            .convert(&source, &output_dir)
            .await
        {
            Ok(path) => (path, false),
            Err(e) => {
                warn!("La conversión falló o no hay software instalado: {e}");
                if self.deps.files.exists(&existing_pdf).await {
                    info!(
                        "Se encontró un PDF existente '{}'. Usándolo como respaldo.",
                        existing_pdf
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    );
                    (existing_pdf, true)
                } else {
                    let name = existing_pdf
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    return Err(DomainError::unavailable(format!(
                        "No se encontró software de conversión (Word/LibreOffice) ni un archivo PDF previo llamado '{name}'. \
                         Por favor, guarda el documento como PDF manualmente antes de cargar."
                    )));
                }
            }
        };

        let bytes = self.deps.files.read(&pdf_path).await?;
        let pdf_filename = pdf_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        info!(
            "PDF listo para subir: {pdf_filename} ({} bytes)",
            bytes.len()
        );
        Ok(ConvertedPdf {
            file: FileContent {
                filename: pdf_filename,
                path: pdf_path,
                bytes,
            },
            used_existing_pdf,
        })
    }
}

/// `repr()` de Python para un `str`: los mensajes heredados lo usan.
pub fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn py_repr_matches_python() {
        assert_eq!(py_repr("NOPE"), "'NOPE'");
        assert_eq!(py_repr("it's"), "\"it's\"");
        assert_eq!(py_repr("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(py_repr("a\\b\n"), "'a\\\\b\\n'");
        assert_eq!(py_repr("Señal"), "'Señal'");
    }

    #[test]
    fn legacy_folder() {
        assert_eq!(Folder::from_legacy(None), Folder::Year(None));
        assert_eq!(Folder::from_legacy(Some("")), Folder::Temp);
        assert_eq!(Folder::from_legacy(Some("TEMP")), Folder::Temp);
        assert_eq!(
            Folder::from_legacy(Some("2020")),
            Folder::Year(Some("2020".into()))
        );
    }
}
