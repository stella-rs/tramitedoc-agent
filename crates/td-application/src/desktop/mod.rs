//! Desktop agent local operations (phase 1); 1.x folders: `documents_path/TEMP` and `documents_path/<year>`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use td_domain::Result;
use td_domain::model::{AgentInfo, CleanupReport, MachineInfo, SignApp};
use td_domain::paths::join_inside;
use td_domain::ports::{
    Clock, Downloader, FileStore, Launcher, MachineInfoProvider, PdfConverter, SignAppDetector,
};
use tracing::{info, warn};

mod files;

pub const TEMP_DIR: &str = "TEMP";
const TEMP_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

/// Target folder inside `documents_path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Folder {
    /// `documents_path/TEMP`.
    Temp,
    /// `documents_path/<year>`; `None` = current year.
    Year(Option<String>),
}

impl Folder {
    /// Parses a free value like 1.x `get_file_path`: `""`/`"TEMP"` is TEMP, anything else a subfolder.
    pub fn from_legacy(value: Option<&str>) -> Self {
        match value {
            None => Folder::Year(None),
            Some("") | Some(TEMP_DIR) => Folder::Temp,
            Some(v) => Folder::Year(Some(v.to_string())),
        }
    }
}

/// Ports the desktop agent needs.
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

    /// Absolute path of a folder, creating it if missing.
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

    /// Creates `documents_path`, TEMP and the current year's folder.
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

    /// Deletes TEMP files older than 24 h.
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
}

/// Python `repr()` of a `str`, used by legacy messages.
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
