//! Desktop file operations: download, save, read, open folders and convert to PDF.

use std::path::{Path, PathBuf};

use td_domain::model::{ConvertedPdf, FileContent, SavedFile};
use td_domain::paths::{check_document_type, join_inside};
use td_domain::{DomainError, Result};
use tracing::{info, warn};

use super::{DesktopUseCases, Folder, py_repr};

impl DesktopUseCases {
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

    /// Downloads into `folder` and, if `open`, opens the file with the OS.
    pub async fn download(
        &self,
        url: &str,
        folder: &Folder,
        filename: &str,
        open: bool,
    ) -> Result<SavedFile> {
        check_document_type(filename)?;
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

    /// Saves `bytes` into `folder` and, if `open`, opens the file with the OS.
    pub async fn save(
        &self,
        bytes: &[u8],
        folder: &Folder,
        filename: &str,
        open: bool,
    ) -> Result<SavedFile> {
        check_document_type(filename)?;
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

    /// Opens a subfolder of `documents_path` (empty or "/" means the root).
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

    /// Converts to PDF; without a converter, falls back to an existing same-stem PDF (legacy behaviour).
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
