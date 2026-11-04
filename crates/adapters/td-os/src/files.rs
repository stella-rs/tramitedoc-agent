use std::path::Path;
use std::time::{Duration, SystemTime};

use td_domain::Result;
use td_domain::model::CleanupReport;
use td_domain::ports::{BoxFuture, FileStore};
use tracing::{info, warn};

/// Sistema de archivos local (`tokio::fs`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalFileStore;

impl FileStore for LocalFileStore {
    fn create_dir_all<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { Ok(tokio::fs::create_dir_all(path).await?) })
    }

    fn write<'a>(&'a self, path: &'a Path, bytes: &'a [u8]) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { Ok(tokio::fs::write(path, bytes).await?) })
    }

    fn read<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, Result<Vec<u8>>> {
        Box::pin(async move { Ok(tokio::fs::read(path).await?) })
    }

    fn exists<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool> {
        Box::pin(async move { tokio::fs::try_exists(path).await.unwrap_or(false) })
    }

    fn is_dir<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            tokio::fs::metadata(path)
                .await
                .map(|m| m.is_dir())
                .unwrap_or(false)
        })
    }

    fn delete_older_than<'a>(
        &'a self,
        dir: &'a Path,
        max_age: Duration,
    ) -> BoxFuture<'a, Result<CleanupReport>> {
        Box::pin(async move {
            let now = SystemTime::now();
            let mut report = CleanupReport::default();
            let mut entries = tokio::fs::read_dir(dir).await?;
            while let Some(entry) = entries.next_entry().await? {
                let name = entry.file_name().to_string_lossy().into_owned();
                let meta = match entry.metadata().await {
                    Ok(m) => m,
                    Err(e) => {
                        warn!("Error accediendo a {name}: {e}");
                        continue;
                    }
                };
                if meta.is_dir() {
                    continue;
                }
                let age = meta
                    .modified()
                    .ok()
                    .and_then(|m| now.duration_since(m).ok())
                    .unwrap_or_default();
                if age <= max_age {
                    continue;
                }
                match tokio::fs::remove_file(entry.path()).await {
                    Ok(()) => {
                        report.deleted_files += 1;
                        report.deleted_bytes += meta.len();
                        info!(
                            "Eliminado: {name} ({:.2} KB, {:.1}h)",
                            meta.len() as f64 / 1024.0,
                            age.as_secs_f64() / 3600.0
                        );
                    }
                    Err(e) => warn!("No se pudo eliminar {name}: {e}"),
                }
            }
            Ok(report)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn deletes_only_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.pdf");
        let new = dir.path().join("new.pdf");
        std::fs::write(&old, b"1234").unwrap();
        std::fs::write(&new, b"12").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let past = SystemTime::now() - Duration::from_secs(48 * 3600);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(past)
            .unwrap();

        let report = LocalFileStore
            .delete_older_than(dir.path(), Duration::from_secs(24 * 3600))
            .await
            .unwrap();
        assert_eq!(
            report,
            CleanupReport {
                deleted_files: 1,
                deleted_bytes: 4
            }
        );
        assert!(!old.exists() && new.exists() && dir.path().join("sub").exists());
    }
}
