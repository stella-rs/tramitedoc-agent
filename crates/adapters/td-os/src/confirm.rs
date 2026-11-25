//! Native "sign this?" dialog (osascript, PowerShell WinForms, zenity/kdialog); texts go by env var, no shell.

use std::time::Duration;

use td_domain::model::SignApproval;
use td_domain::ports::{BoxFuture, SignConfirmer};
use td_domain::{DomainError, Result};
use tokio::process::Command;

const TITLE: &str = "Firma digital — confirmar";
/// Unanswered dialogs count as "no".
const ANSWER_SECS: u64 = 60;

pub struct OsConfirmer;

pub fn message(a: &SignApproval) -> String {
    format!(
        "La página {}\nquiere firmar «{}»\ncon el certificado {}.\n\n¿Firmar este documento?",
        a.origin, a.filename, a.certificate
    )
}

fn command(text: &str) -> Option<Command> {
    if cfg!(target_os = "macos") {
        // Texts as argv, not `system attribute`: osascript reads env vars as Mac Roman (á → √°), argv as UTF-8.
        let mut c = Command::new("osascript");
        c.args(["-e", "on run argv"]).arg("-e").arg(format!(
            "display dialog (item 1 of argv) with title (item 2 of argv) \
             buttons {{\"Cancelar\", \"Firmar\"}} default button \"Firmar\" cancel button \"Cancelar\" \
             with icon caution giving up after {ANSWER_SECS}"
        ));
        c.args(["-e", "end run"]).arg(text).arg(TITLE);
        Some(c)
    } else if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command"]).arg(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $f = New-Object System.Windows.Forms.Form -Property @{TopMost = $true}; \
             $r = [System.Windows.Forms.MessageBox]::Show($f, $env:TD_MSG, $env:TD_TITLE, 'OKCancel', 'Warning'); \
             if ($r -eq 'OK') { 'Firmar' } else { exit 1 }",
        );
        #[cfg(windows)]
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        Some(c)
    } else {
        None
    }
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
}

impl SignConfirmer for OsConfirmer {
    fn confirm<'a>(&'a self, approval: &'a SignApproval) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let text = message(approval);
            // zenity and kdialog take the text as an argument (no shell involved).
            let mut cmd = match command(&text) {
                Some(c) => c,
                None => linux_command(&text)?,
            };
            cmd.env("TD_MSG", &text)
                .env("TD_TITLE", TITLE)
                .kill_on_drop(true);
            let out = tokio::time::timeout(Duration::from_secs(ANSWER_SECS + 15), cmd.output())
                .await
                .map_err(|_| DomainError::unavailable("La confirmación no respondió"))?
                .map_err(|e| {
                    DomainError::unavailable(format!("No se pudo mostrar la confirmación: {e}"))
                })?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            Ok(out.status.success() && !stdout.contains("gave up:true"))
        })
    }
}

fn linux_command(text: &str) -> Result<Command> {
    if which("zenity") {
        let mut c = Command::new("zenity");
        c.args(["--question", "--ok-label=Firmar", "--cancel-label=Cancelar"])
            .arg(format!("--timeout={ANSWER_SECS}"))
            .arg(format!("--title={TITLE}"))
            .arg(format!("--text={text}"));
        Ok(c)
    } else if which("kdialog") {
        let mut c = Command::new("kdialog");
        c.arg("--title").arg(TITLE).arg("--yesno").arg(text);
        Ok(c)
    } else {
        Err(DomainError::unavailable(
            "No hay cómo pedir confirmación (instalar zenity) o desactivar confirm_signing",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_names_page_document_and_certificate() {
        let m = message(&SignApproval {
            origin: "https://sgd.gob.pe".into(),
            filename: "oficio.pdf".into(),
            certificate: "PEREZ JUAN".into(),
        });
        assert!(
            m.contains("https://sgd.gob.pe")
                && m.contains("«oficio.pdf»")
                && m.contains("PEREZ JUAN")
        );
    }
}
