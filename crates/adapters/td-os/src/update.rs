//! Applying a downloaded release: the Windows installer (silent) or the Unix binary (atomic replace).

use std::path::Path;

use td_domain::{DomainError, Result};

/// Runs the Inno Setup installer silently and waits; it keeps the previous tasks and the machine policy.
pub async fn run_windows_installer(setup: &Path, log: &Path) -> Result<()> {
    let status = tokio::process::Command::new(setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
        .arg(format!("/LOG={}", log.display()))
        .status()
        .await
        .map_err(|e| DomainError::internal(format!("No se pudo ejecutar el instalador: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(DomainError::internal(format!(
            "El instalador terminó con {status} (ver {})",
            log.display()
        )))
    }
}

/// Puts `new` in place of `target` with one rename (a running agent keeps its old inode until it restarts).
pub fn replace_binary(new: &Path, target: &Path) -> Result<()> {
    let io = |what: &str, e: std::io::Error| DomainError::internal(format!("{what}: {e}"));
    let staged = target.with_file_name(format!(
        ".{}.new",
        target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    std::fs::copy(new, &staged).map_err(|e| io(&staged.display().to_string(), e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| io("permisos", e))?;
    }
    std::fs::rename(&staged, target).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        io(&target.display().to_string(), e)
    })
}

/// Apple Developer team of a signed binary (`codesign -dv`); `None` when unsigned or not on macOS.
pub fn macos_team_id(path: &Path) -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let verified = std::process::Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(path)
        .status()
        .ok()?
        .success();
    if !verified {
        return None;
    }
    let out = std::process::Command::new("codesign")
        .args(["-dv", "--verbose=2"])
        .arg(path)
        .output()
        .ok()?;
    team_from_codesign(&String::from_utf8_lossy(&out.stderr))
}

/// `TeamIdentifier=XXXX` from `codesign -dv` output (written to stderr); `not set` counts as none.
pub fn team_from_codesign(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_the_binary_in_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("tramitedoc-agent");
        let new = dir.path().join("download");
        std::fs::write(&target, b"v1").unwrap();
        std::fs::write(&new, b"v2").unwrap();
        replace_binary(&new, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"v2");
        assert!(!dir.path().join(".tramitedoc-agent.new").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[test]
    fn reads_the_team_identifier() {
        let out = "Executable=/usr/local/bin/tramitedoc-agent\nAuthority=Developer ID Application: X (AB12CD34EF)\nTeamIdentifier=AB12CD34EF\n";
        assert_eq!(team_from_codesign(out).as_deref(), Some("AB12CD34EF"));
        assert_eq!(team_from_codesign("TeamIdentifier=not set\n"), None);
        assert_eq!(team_from_codesign(""), None);
    }
}
