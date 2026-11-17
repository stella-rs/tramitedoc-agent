//! `tramitedoc-agent update`: installs the channel's newer version (run by the SYSTEM task / root timer the installers create).
//!
//! Windows: the signed installer, only if its Authenticode publisher is the running agent's; then the agent is started
//! again in the console session. macOS/Linux: the binary is replaced in place (same Developer ID team on macOS) and
//! the running agents exit on their own ([`binary_replaced`]) so launchd/systemd restart them on the new one.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tracing::info;

use crate::config::AgentConfig;
use crate::runtime::VERSION;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Disabled,
    UpToDate {
        latest: String,
    },
    /// `--check`: newer version available, nothing installed.
    Available {
        version: String,
    },
    Installed {
        version: String,
    },
}

/// Download key of this build in the channel manifest (`downloads.<key>`).
pub fn platform_key() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows"),
        ("linux", "x86_64") => Some("linux_amd64"),
        ("linux", "aarch64") => Some("linux_arm64"),
        ("macos", "x86_64") => Some("darwin_amd64"),
        ("macos", "aarch64") => Some("darwin_arm64"),
        _ => None,
    }
}

/// SemVer order (`2.0.0-beta.2 < 2.0.0-beta.10 < 2.0.0 < 2.0.1`); build metadata (`+…`) is ignored.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn split(v: &str) -> (Vec<u64>, Option<&str>) {
        let v = v.trim().trim_start_matches('v');
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        let mut nums: Vec<u64> = core.split('.').map(|n| n.parse().unwrap_or(0)).collect();
        nums.resize(3, 0);
        (nums, pre)
    }
    let ((an, ap), (bn, bp)) = (split(a), split(b));
    an.cmp(&bn).then_with(|| match (ap, bp) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => {
            let (xs, ys): (Vec<_>, Vec<_>) = (x.split('.').collect(), y.split('.').collect());
            for (p, q) in xs.iter().zip(&ys) {
                let ord = match (p.parse::<u64>(), q.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => p.cmp(q),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            xs.len().cmp(&ys.len())
        }
    })
}

/// Only signatures from the publisher that signed the installed agent are accepted; unsigned only with the policy flag.
pub fn signature_allowed(
    current: Option<&str>,
    new: Option<&str>,
    allow_unsigned: bool,
) -> Result<(), String> {
    match (current, new) {
        (Some(c), Some(n)) if c == n => Ok(()),
        (Some(c), Some(n)) => Err(format!("firmado por «{n}», no por «{c}»: no se instala")),
        (Some(c), None) => Err(format!("la descarga no está firmada por «{c}»: no se instala")),
        (None, _) if allow_unsigned => Ok(()),
        (None, _) => Err(
            "el agente instalado no está firmado: la actualización automática necesita allow_unsigned_updates en la política"
                .into(),
        ),
    }
}

/// Where the updater downloads: a folder only administrators/root can write, never a shared temp dir (a user could
/// plant a symlink there). Windows: `C:\Tramitedoc\updates`; Unix: the binary's own folder (`/usr/local/bin`).
fn work_dir() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Tramitedoc\updates")
    } else {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("/usr/local/bin"))
    }
}

pub fn log_path() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Tramitedoc\logs\update.log")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Logs/tramitedoc-update.log")
    } else {
        PathBuf::from("/var/log/tramitedoc-update.log")
    }
}

/// Checks the channel and, unless `check_only`, installs a newer version (never an older one: rollback is a reinstall).
pub async fn run(cfg: &AgentConfig, check_only: bool) -> Result<Outcome, String> {
    if !cfg.auto_update && !check_only {
        return Ok(Outcome::Disabled);
    }
    let platform = platform_key().ok_or("plataforma sin actualizaciones publicadas")?;
    let release = td_net::update::fetch_release(&cfg.update_url, &cfg.update_channel, platform)
        .await
        .map_err(|e| e.to_string())?;
    if compare_versions(&release.version, VERSION) != Ordering::Greater {
        return Ok(Outcome::UpToDate {
            latest: release.version,
        });
    }
    if check_only {
        return Ok(Outcome::Available {
            version: release.version,
        });
    }
    let url = release
        .download
        .ok_or_else(|| format!("{} no publica descarga para {platform}", release.version))?;
    info!(
        "Actualizando de v{VERSION} a v{} desde {url}",
        release.version
    );

    let dir = work_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let download = dir.join(if cfg!(windows) {
        "tramitedoc-agent-windows-setup.exe"
    } else {
        ".tramitedoc-agent.download"
    });
    // A leftover (or planted) entry is removed, never followed.
    let _ = std::fs::remove_file(&download);
    td_net::update::download_verified(&url, &download)
        .await
        .map_err(|e| e.to_string())?;
    let result = apply(cfg, &download).await;
    let _ = std::fs::remove_file(&download);
    result?;
    info!("Agente actualizado a v{}", release.version);
    Ok(Outcome::Installed {
        version: release.version,
    })
}

#[cfg(windows)]
async fn apply(cfg: &AgentConfig, setup: &Path) -> Result<(), String> {
    use td_os::windows::{authenticode_publisher, launch_in_console_session};
    let installed = PathBuf::from(r"C:\Tramitedoc\tramitedoc-agent.exe");
    let current = authenticode_publisher(&installed);
    let new = authenticode_publisher(setup);
    signature_allowed(
        current.as_deref(),
        new.as_deref(),
        cfg.allow_unsigned_updates,
    )?;
    let log = PathBuf::from(r"C:\Tramitedoc\logs\update-install.log");
    td_os::update::run_windows_installer(setup, &log)
        .await
        .map_err(|e| e.to_string())?;
    // The installer stops every agent; the logon/unlock task would only bring it back later.
    if let Err(e) = launch_in_console_session(&installed) {
        tracing::warn!(
            "No se pudo iniciar el agente en la sesión activa ({e}); arrancará al iniciar sesión o desbloquear"
        );
    }
    Ok(())
}

#[cfg(not(windows))]
async fn apply(cfg: &AgentConfig, binary: &Path) -> Result<(), String> {
    let target = std::env::current_exe().map_err(|e| format!("ruta del agente: {e}"))?;
    if cfg!(target_os = "macos") {
        let current = td_os::update::macos_team_id(&target);
        let new = td_os::update::macos_team_id(binary);
        signature_allowed(
            current.as_deref(),
            new.as_deref(),
            cfg.allow_unsigned_updates,
        )?;
    }
    td_os::update::replace_binary(binary, &target).map_err(|e| e.to_string())
}

/// On Windows the updater must not be the `tramitedoc-agent.exe` the installer kills: it re-runs itself from a copy.
#[cfg(windows)]
pub fn relaunch_from_copy(args: &[String]) -> Option<i32> {
    let exe = std::env::current_exe().ok()?;
    if !exe
        .file_name()?
        .to_string_lossy()
        .eq_ignore_ascii_case("tramitedoc-agent.exe")
    {
        return None; // already the copy
    }
    // Recreated by SYSTEM: a folder a user created there earlier (owner = that user) is not reused.
    let dir = work_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let copy = dir.join("tramitedoc-updater.exe");
    if let Err(e) = std::fs::copy(&exe, &copy) {
        eprintln!("No se pudo preparar el actualizador: {e}");
        return Some(1);
    }
    let status = std::process::Command::new(&copy)
        .args(args)
        .creation_flags(td_os::windows::CREATE_NO_WINDOW)
        .status();
    Some(status.ok().and_then(|s| s.code()).unwrap_or(1))
}

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Resolves when the agent binary on disk was replaced (Unix updater): the agent stops cleanly and its service restarts it.
pub async fn binary_replaced() {
    if cfg!(windows) {
        return std::future::pending().await; // the Windows installer stops and restarts it
    }
    let Some(exe) = std::env::current_exe().ok() else {
        return std::future::pending().await;
    };
    let stamp = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .map(|m| (m.len(), m.modified().ok()))
    };
    let start = stamp(&exe);
    loop {
        tokio::time::sleep(Duration::from_secs(300)).await;
        let now = stamp(&exe);
        if now.is_some() && now != start {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_order() {
        use Ordering::*;
        for (a, b, want) in [
            ("2.0.0", "2.0.0", Equal),
            ("2.0.1", "2.0.0", Greater),
            ("2.1.0", "2.0.9", Greater),
            ("10.0.0", "9.9.9", Greater),
            ("2.0.0", "2.0.0-beta.1", Greater),
            ("2.0.0-beta.10", "2.0.0-beta.2", Greater),
            ("2.0.0-beta.1", "2.0.0-alpha.9", Greater),
            ("2.0.0-beta", "2.0.0-beta.1", Less),
            ("v2.0.0+build.5", "2.0.0", Equal),
            ("1.1.8", "2.0.0-beta.1", Less),
        ] {
            assert_eq!(compare_versions(a, b), want, "{a} vs {b}");
        }
    }

    #[test]
    fn only_the_same_publisher_can_update() {
        let p = Some("Gobierno Regional de Ayacucho");
        assert!(signature_allowed(p, p, false).is_ok());
        assert!(signature_allowed(p, Some("Otro"), true).is_err());
        assert!(signature_allowed(p, None, true).is_err());
        assert!(signature_allowed(None, None, false).is_err());
        assert!(signature_allowed(None, None, true).is_ok());
    }

    #[test]
    fn this_build_has_a_download_key() {
        assert!(platform_key().is_some());
    }

    #[tokio::test]
    async fn disabled_does_not_touch_the_network() {
        let cfg = AgentConfig {
            auto_update: false,
            update_url: "https://invalido.invalid".into(),
            ..Default::default()
        };
        assert_eq!(run(&cfg, false).await, Ok(Outcome::Disabled));
    }
}
