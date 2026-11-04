use std::path::Path;
use std::process::Command;

use td_domain::ports::Launcher;
use td_domain::{DomainError, Result};
use tracing::info;

/// Abre archivos y carpetas con la aplicación predeterminada del SO.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemLauncher;

impl Launcher for SystemLauncher {
    fn open_file(&self, path: &Path) -> Result<()> {
        info!("Abriendo archivo: {}", path.display());
        open(path, false)?;
        info!("Archivo abierto correctamente");
        Ok(())
    }

    fn open_folder(&self, path: &Path) -> Result<()> {
        info!("Abriendo carpeta: {}", path.display());
        open(path, true)?;
        info!("Carpeta abierta correctamente");
        Ok(())
    }
}

#[cfg(windows)]
fn open(path: &Path, folder: bool) -> Result<()> {
    // El agente corre en segundo plano: sin esto Windows no deja que la app
    // abierta pase al frente (solo parpadea en la barra de tareas).
    crate::windows::allow_foreground();
    if folder {
        spawn(Command::new("explorer").arg(path))
    } else {
        crate::windows::shell_open(path)
    }
}

#[cfg(target_os = "macos")]
fn open(path: &Path, _folder: bool) -> Result<()> {
    spawn(Command::new("open").arg(path))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open(path: &Path, _folder: bool) -> Result<()> {
    spawn(Command::new("xdg-open").arg(path))
}

pub(crate) fn spawn(cmd: &mut Command) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::windows::CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map(drop)
        .map_err(|e| DomainError::internal(e.to_string()))
}
