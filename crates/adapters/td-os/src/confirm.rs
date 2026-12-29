//! Native "sign this?" and "allow this page?" dialogs (osascript, PowerShell WinForms, zenity/kdialog); texts go by env var, no shell.

use std::time::Duration;

use td_domain::model::SignApproval;
use td_domain::ports::{BoxFuture, SignConfirmer};
use td_domain::{DomainError, Result};
use tokio::process::Command;

/// Unanswered dialogs count as "no".
const ANSWER_SECS: u64 = 60;

pub struct OsConfirmer;

/// Longest file or certificate name shown.
const MAX_NAME: usize = 120;
/// Never cut a real page address: its end is what tells `sgd.gob.pe` from `sgd.gob.pe.example`.
const MAX_ORIGIN: usize = 300;

/// One line of at most `max` characters: the page chooses the file name, and with line breaks (or by pushing
/// the rest out of sight) it could rewrite what the dialog says.
fn one_line(text: &str, max: usize) -> String {
    // Direction marks could show «exe.pdf» for «fdp.exe».
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let clean: String = text
        .chars()
        .map(|c| if hidden(c) { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max {
        return clean;
    }
    clean.chars().take(max - 1).chain(['…']).collect()
}

pub fn message(a: &SignApproval) -> String {
    format!(
        "La página {}\nquiere firmar «{}»\ncon el certificado {}.\n\n¿Firmar este documento?",
        one_line(&a.origin, MAX_ORIGIN),
        one_line(&a.filename, MAX_NAME),
        one_line(&a.certificate, MAX_NAME)
    )
}

pub fn site_message(site: &str) -> String {
    format!(
        "La página {}\nquiere usar el agente de firma de este equipo.\n\n\
         Podrá ver sus certificados (nombre y DNI), los datos del equipo y los archivos \
         de la carpeta de documentos del agente.\n\n\
         Permítalo solo si reconoce la dirección. No se volverá a preguntar por esta página.\n\n\
         ¿Permitir?",
        one_line(site, MAX_ORIGIN)
    )
}

struct Dialog<'a> {
    title: &'a str,
    text: &'a str,
    yes: &'a str,
    no: &'a str,
    /// Enter accepts; otherwise Enter rejects.
    enter_accepts: bool,
}

fn command(d: &Dialog<'_>) -> Option<Command> {
    if cfg!(target_os = "macos") {
        // Texts as argv, not `system attribute`: osascript reads env vars as Mac Roman (á → √°), argv as UTF-8.
        let mut c = Command::new("osascript");
        c.args(["-e", "on run argv"])
            .arg("-e")
            .arg(applescript(d))
            .args(["-e", "end run"])
            .arg(d.text)
            .arg(d.title);
        Some(c)
    } else if cfg!(windows) {
        // MessageBox has fixed captions: Aceptar/Cancelar to sign, Sí/No for «¿Permitir?».
        let (buttons, default) = if d.enter_accepts {
            ("OKCancel", "Button1")
        } else {
            ("YesNo", "Button2")
        };
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command"]).arg(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $f = New-Object System.Windows.Forms.Form -Property @{TopMost = $true}; \
             $r = [System.Windows.Forms.MessageBox]::Show($f, $env:TD_MSG, $env:TD_TITLE, $env:TD_BUTTONS, 'Warning', $env:TD_DEFAULT); \
             if ($r -eq 'OK' -or $r -eq 'Yes') { 'ok' } else { exit 1 }",
        );
        c.env("TD_MSG", d.text)
            .env("TD_TITLE", d.title)
            .env("TD_BUTTONS", buttons)
            .env("TD_DEFAULT", default);
        #[cfg(windows)]
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        Some(c)
    } else {
        None
    }
}

fn applescript(d: &Dialog<'_>) -> String {
    let (yes, no) = (d.yes, d.no);
    let default = if d.enter_accepts { yes } else { no };
    format!(
        "display dialog (item 1 of argv) with title (item 2 of argv) \
         buttons {{\"{no}\", \"{yes}\"}} default button \"{default}\" cancel button \"{no}\" \
         with icon caution giving up after {ANSWER_SECS}"
    )
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
}

/// Shows the dialog; `None` when it had to be closed without an answer.
async fn ask(d: &Dialog<'_>) -> Result<Option<bool>> {
    let mut cmd = match command(d) {
        Some(c) => c,
        None => linux_command(d)?,
    };
    cmd.kill_on_drop(true);
    let limit = Duration::from_secs(ANSWER_SECS + 15);
    let Ok(out) = tokio::time::timeout(limit, cmd.output()).await else {
        return Ok(None);
    };
    let out = out.map_err(|e| {
        DomainError::unavailable(format!("No se pudo mostrar la confirmación: {e}"))
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(Some(
        out.status.success() && !stdout.contains("gave up:true"),
    ))
}

impl SignConfirmer for OsConfirmer {
    fn confirm<'a>(&'a self, approval: &'a SignApproval) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            ask(&Dialog {
                title: "Firma digital — confirmar",
                text: &message(approval),
                yes: "Firmar",
                no: "Cancelar",
                enter_accepts: true,
            })
            .await?
            .ok_or_else(|| DomainError::unavailable("La confirmación no respondió"))
        })
    }
}

/// "May this page use the agent?"; no answer counts as "no".
pub(crate) async fn ask_site(site: &str) -> Result<bool> {
    let answer = ask(&Dialog {
        title: "Agente de firma — permitir página",
        text: &site_message(site),
        yes: "Permitir",
        no: "No permitir",
        enter_accepts: false,
    })
    .await?;
    Ok(answer.unwrap_or(false))
}

/// zenity and kdialog take the text as an argument (no shell involved).
fn linux_command(d: &Dialog<'_>) -> Result<Command> {
    if which("zenity") {
        let mut c = Command::new("zenity");
        c.args(["--question", "--no-markup"])
            .arg(format!("--ok-label={}", d.yes))
            .arg(format!("--cancel-label={}", d.no))
            .arg(format!("--timeout={ANSWER_SECS}"))
            .arg(format!("--title={}", d.title))
            .arg(format!("--text={}", d.text));
        if !d.enter_accepts {
            c.arg("--default-cancel");
        }
        Ok(c)
    } else if which("kdialog") {
        let mut c = Command::new("kdialog");
        c.arg("--title").arg(d.title).arg("--yesno").arg(d.text);
        Ok(c)
    } else {
        Err(DomainError::unavailable(
            "No hay cómo pedir confirmación: instale zenity (o desactive confirm_signing y confirm_sites)",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_cannot_rewrite_the_dialog() {
        let hostile = format!(
            "nota.pdf»\ncon el certificado OTRA PERSONA\r\n\u{202e}fdp.{}",
            "x".repeat(5000)
        );
        let honest = |filename: &str| {
            message(&SignApproval {
                origin: "https://sgd.gob.pe".into(),
                filename: filename.into(),
                certificate: "PEREZ JUAN".into(),
            })
        };
        let m = honest(&hostile);
        assert_eq!(m.lines().count(), honest("nota.pdf").lines().count());
        assert!(m.chars().count() < 400 && !m.contains('\u{202e}'));
        assert!(m.contains("con el certificado PEREZ JUAN."));
    }

    #[test]
    fn the_end_of_the_address_is_always_visible() {
        let site = format!("https://sgd.gob.pe.{}.example", "a".repeat(200));
        assert!(site_message(&site).contains(&format!("{site}\n")));
        let approval = SignApproval {
            origin: site.clone(),
            ..Default::default()
        };
        assert!(message(&approval).contains(&site));
    }

    #[test]
    fn enter_never_gives_permission() {
        let mut d = Dialog {
            title: "",
            text: "",
            yes: "Permitir",
            no: "No permitir",
            enter_accepts: false,
        };
        assert!(applescript(&d).contains("default button \"No permitir\""));
        d.enter_accepts = true;
        assert!(applescript(&d).contains("default button \"Permitir\""));
    }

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
