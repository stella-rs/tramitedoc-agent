//! Detección de aplicaciones de firma instaladas (`launcher/detector.py`).

use std::path::{Path, PathBuf};
use std::process::Command;

use td_domain::model::SignApp;
use td_domain::ports::SignAppDetector;
use tracing::info;

const REFIRMA: (&str, &str) = ("refirma", "ReFirma RENIEC");
const ONPE: (&str, &str) = ("firma_onpe", "Firma ONPE");
const FIRMA_PERU: (&str, &str) = ("firma_peru", "Plataforma Firma Perú");

/// Rutas conocidas en todas las plataformas (se prueban en este orden).
const COMMON: &[((&str, &str), &[&str])] = &[
    (
        REFIRMA,
        &[
            r"C:\Program Files\RENIEC\ReFirma\refirma.exe",
            r"C:\Program Files (x86)\RENIEC\ReFirma\refirma.exe",
            r"C:\RENIEC\ReFirma\refirma.exe",
        ],
    ),
    (ONPE, &[r"C:\FirmaONPE\AppFirmaONPE.exe"]),
    (
        FIRMA_PERU,
        &[
            "/Applications/Plataforma Firma Perú.app",
            r"C:\Program Files\PCM\Firma Peru\FirmaPeru.exe",
            r"C:\Program Files (x86)\PCM\Firma Peru\FirmaPeru.exe",
            r"C:\Program Files\Plataforma Firma Peru\FirmaPeru.exe",
            "/usr/bin/firmaperu",
            "/usr/local/bin/firmaperu",
            "/opt/firmaperu/firmaperu",
        ],
    ),
];

/// Detecta las apps una vez (al iniciar) y las mantiene en memoria.
#[derive(Debug, Clone)]
pub struct SignAppScanner {
    apps: Vec<SignApp>,
}

impl SignAppScanner {
    pub fn detect() -> Self {
        info!("Inicializando detección de apps de firma...");
        Self {
            apps: detect_sign_apps(),
        }
    }

    /// Para pruebas: lista fija.
    pub fn fixed(apps: Vec<SignApp>) -> Self {
        Self { apps }
    }
}

impl SignAppDetector for SignAppScanner {
    fn sign_apps(&self) -> Vec<SignApp> {
        self.apps.clone()
    }
}

fn app((id, name): (&str, &str), path: String) -> SignApp {
    SignApp {
        id: id.into(),
        name: name.into(),
        path,
        version: String::new(),
        is_default: false,
    }
}

fn first_existing(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|p| p.exists())
}

pub fn detect_sign_apps() -> Vec<SignApp> {
    info!("Detectando aplicaciones de firma...");
    let mut apps: Vec<SignApp> = Vec::new();

    for (meta, paths) in COMMON {
        if let Some(found) = first_existing(paths.iter().map(PathBuf::from)) {
            info!("Encontrada: {} en {}", meta.1, found.display());
            apps.push(app(*meta, found.display().to_string()));
        }
    }

    if cfg!(target_os = "macos")
        && !apps.iter().any(|a| a.id == FIRMA_PERU.0)
        && let Some(home) = std::env::var_os("HOME")
    {
        let user_app = Path::new(&home).join("Applications/Plataforma Firma Perú.app");
        if user_app.exists() {
            apps.push(app(FIRMA_PERU, user_app.display().to_string()));
        }
    }

    if cfg!(windows) {
        for (meta, paths) in extra_windows_paths() {
            if apps.iter().any(|a| a.id == meta.0) {
                continue;
            }
            if let Some(found) = first_existing(paths) {
                info!("Encontrada (ext): {} en {}", meta.1, found.display());
                apps.push(app(meta, found.display().to_string()));
            }
        }
    }

    if !apps.is_empty() {
        let default_app = default_pdf_app().to_lowercase();
        if !default_app.is_empty()
            && let Some(a) = apps
                .iter_mut()
                .find(|a| a.path.to_lowercase().contains(&default_app))
        {
            a.is_default = true;
            info!("App PDF por defecto: {}", a.name);
        }
    }

    info!("Detectadas {} aplicaciones de firma", apps.len());
    apps
}

fn extra_windows_paths() -> Vec<((&'static str, &'static str), Vec<PathBuf>)> {
    let env = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_default());
    let (appdata, local, progdata) = (env("APPDATA"), env("LOCALAPPDATA"), env("PROGRAMDATA"));
    vec![
        (
            REFIRMA,
            vec![
                appdata.join(r"RENIEC\ReFirma\refirma.exe"),
                appdata.join(r"RENIEC\ReFirma\ReFirma.exe"),
                local.join(r"RENIEC\ReFirma\refirma.exe"),
                r"C:\Program Files\RENIEC\ReFirma Suite\refirma.exe".into(),
                r"C:\Program Files (x86)\RENIEC\ReFirma Suite\refirma.exe".into(),
            ],
        ),
        (
            ONPE,
            vec![
                r"C:\AppFirmaONPE.exe".into(),
                r"C:\FirmaONPE\AppFirmaONPE.exe".into(),
                r"C:\Program Files\ONPE\Firma ONPE\AppFirmaONPE.exe".into(),
                r"C:\Program Files (x86)\ONPE\Firma ONPE\AppFirmaONPE.exe".into(),
                progdata.join(r"ONPE\Firma ONPE\AppFirmaONPE.exe"),
            ],
        ),
        (
            FIRMA_PERU,
            vec![
                appdata.join(r"PCM\Plataforma Firma Peru\FirmaPeru.exe"),
                appdata.join(r"PCM\Firma Peru\FirmaPeru.exe"),
                r"C:\Program Files\PCM\Plataforma Firma Peru\FirmaPeru.exe".into(),
                r"C:\Program Files (x86)\PCM\Plataforma Firma Peru\FirmaPeru.exe".into(),
            ],
        ),
    ]
}

/// Etiqueta de la app PDF predeterminada ("Adobe", "Foxit", ...) o vacío.
fn default_pdf_app() -> String {
    let run = |cmd: &mut Command| -> Option<String> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(crate::windows::CREATE_NO_WINDOW);
        }
        let out = cmd.stderr(std::process::Stdio::null()).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let pick = |out: &str, table: &[(&str, &str)]| -> String {
        table
            .iter()
            .find(|(k, _)| out.contains(k))
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    };

    if cfg!(target_os = "macos") {
        let Some(out) = run(Command::new("defaults").args([
            "read",
            "com.apple.LaunchServices/com.apple.launchservices.secure",
            "LSHandlers",
        ])) else {
            return String::new();
        };
        let label = pick(&out, &[("Adobe", "Adobe"), ("Foxit", "Foxit")]);
        return if label.is_empty() {
            "Preview".into()
        } else {
            label
        };
    }
    if cfg!(windows) {
        let out = run(Command::new("cmd").args(["/c", "assoc", ".pdf"])).unwrap_or_default();
        return pick(
            &out,
            &[
                ("AcroExch", "Adobe"),
                ("Adobe", "Adobe"),
                ("Foxit", "Foxit"),
                ("ReFirma", "ReFirma"),
            ],
        );
    }
    let out = run(Command::new("xdg-mime").args(["query", "default", "application/pdf"]))
        .unwrap_or_default();
    pick(
        &out.to_lowercase(),
        &[
            ("acroread", "Adobe"),
            ("foxit", "Foxit"),
            ("evince", "Evince"),
        ],
    )
}
