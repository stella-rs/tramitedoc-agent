//! Conversión de ofimática a PDF con LibreOffice o, en Windows, Microsoft Word.

use std::path::{Path, PathBuf};
use std::time::Duration;

use td_domain::ports::{BoxFuture, PdfConverter};
use td_domain::{DomainError, Result};
use tokio::process::Command;
use tracing::warn;

const TIMEOUT: Duration = Duration::from_secs(30);

const LIBREOFFICE: &[&str] = &[
    "libreoffice",
    "soffice",
    r"C:\Program Files\LibreOffice\program\soffice.exe",
    r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
    "/Applications/LibreOffice.app/Contents/MacOS/soffice",
];

/// Diferencia con la 1.x: allí la salida de LibreOffice quedaba como
/// `conv_temp_<nombre>.pdf` (se convertía la copia temporal). Aquí el PDF
/// siempre se llama `<nombre>.pdf`, igual que con Word.
#[derive(Debug, Default, Clone, Copy)]
pub struct OfficeConverter;

impl PdfConverter for OfficeConverter {
    fn convert<'a>(
        &'a self,
        source: &'a Path,
        output_dir: &'a Path,
    ) -> BoxFuture<'a, Result<PathBuf>> {
        Box::pin(async move {
            let work = std::env::temp_dir().join(format!("td-conv-{}", std::process::id()));
            tokio::fs::create_dir_all(&work).await?;
            let result = convert_in(source, output_dir, &work).await;
            let _ = tokio::fs::remove_dir_all(&work).await;
            result
        })
    }
}

async fn convert_in(source: &Path, output_dir: &Path, work: &Path) -> Result<PathBuf> {
    let name = source
        .file_name()
        .ok_or_else(|| DomainError::invalid("nombre de archivo inválido"))?;
    let stem = source
        .file_stem()
        .unwrap_or(name)
        .to_string_lossy()
        .into_owned();
    let target = output_dir.join(format!("{stem}.pdf"));

    // Copia temporal: Word deja el archivo bloqueado mientras está abierto.
    let copy = work.join(name);
    let input = match tokio::fs::copy(source, &copy).await {
        Ok(_) => copy,
        Err(e) => {
            warn!("No se pudo crear copia temporal (archivo bloqueado): {e}");
            source.to_path_buf()
        }
    };

    for lo in LIBREOFFICE {
        let Some(exe) = which(lo) else { continue };
        let mut cmd = Command::new(&exe);
        cmd.args(["--headless", "--convert-to", "pdf", "--outdir"])
            .arg(work)
            .arg(&input);
        if run(cmd).await {
            let produced = work.join(format!(
                "{}.pdf",
                input.file_stem().unwrap_or_default().to_string_lossy()
            ));
            if move_file(&produced, &target).await.is_ok() {
                return Ok(target);
            }
        }
    }

    if cfg!(windows) {
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", WORD_SCRIPT])
            .env("TD_SRC", &input)
            .env("TD_DST", &target);
        if run(cmd).await && tokio::fs::try_exists(&target).await.unwrap_or(false) {
            return Ok(target);
        }
        warn!("Word COM falló");
    }

    Err(DomainError::unavailable(
        "No se pudo convertir el documento. Intenta cerrando el archivo si el problema persiste.",
    ))
}

/// Word por COM (FileFormat 17 = wdFormatPDF). Rutas por variables de entorno
/// para no lidiar con el escapado de comillas.
const WORD_SCRIPT: &str = "$ErrorActionPreference='Stop'; \
    $w = New-Object -ComObject Word.Application; $w.Visible = $false; \
    try { $d = $w.Documents.Open($env:TD_SRC, $false, $true); $d.SaveAs([ref]$env:TD_DST, [ref]17); $d.Close() } \
    finally { $w.Quit() }";

async fn run(mut cmd: Command) -> bool {
    #[cfg(windows)]
    cmd.creation_flags(crate::windows::CREATE_NO_WINDOW);
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    match tokio::time::timeout(TIMEOUT, cmd.status()).await {
        Ok(Ok(status)) => status.success(),
        Ok(Err(e)) => {
            warn!("No se pudo ejecutar el conversor: {e}");
            false
        }
        Err(_) => {
            warn!("El conversor superó {}s", TIMEOUT.as_secs());
            false
        }
    }
}

async fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if tokio::fs::rename(from, to).await.is_err() {
        tokio::fs::copy(from, to).await?;
        tokio::fs::remove_file(from).await?;
    }
    Ok(())
}

/// Busca un ejecutable: ruta absoluta existente o nombre en `PATH`.
fn which(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|dir| {
        exts.iter()
            .map(|ext| dir.join(format!("{name}{ext}")))
            .find(|c| c.is_file())
    })
}
