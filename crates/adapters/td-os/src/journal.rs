//! Local signature log: one JSON object per line (`signatures.jsonl` next to the agent log), append-only.

use std::path::PathBuf;

use td_domain::model::JournalEntry;
use td_domain::ports::{BoxFuture, SignatureJournal};
use td_domain::{DomainError, Result};
use tokio::io::AsyncWriteExt;

pub struct JsonlJournal {
    pub path: PathBuf,
}

/// JSON string literal (quotes, backslashes and control characters escaped).
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn line(e: &JournalEntry) -> String {
    // RFC 3339 in UTC with `+00:00`, as chrono's `to_rfc3339` wrote it.
    let time = jiff::Timestamp::from_second(e.time)
        .map(|t| t.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string())
        .unwrap_or_default();
    format!(
        "{{\"time\":{},\"origin\":{},\"action\":{},\"filename\":{},\"success\":{},\"error\":{},\"cert_subject\":{},\"cert_serial\":{},\"dni\":{},\"pages\":{},\"sha256\":{}}}\n",
        quoted(&time),
        quoted(&e.origin),
        quoted(&e.action),
        quoted(&e.filename),
        e.success,
        quoted(&e.error),
        quoted(&e.cert_subject),
        quoted(&e.cert_serial),
        quoted(&e.dni),
        e.pages,
        quoted(&e.sha256),
    )
}

impl SignatureJournal for JsonlJournal {
    fn record(&self, entry: JournalEntry) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if let Some(dir) = self.path.parent() {
                tokio::fs::create_dir_all(dir).await.ok();
            }
            let mut f = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
                .await
                .map_err(|e| DomainError::internal(format!("registro de firmas: {e}")))?;
            let io = |e: std::io::Error| DomainError::internal(format!("registro de firmas: {e}"));
            f.write_all(line(&entry).as_bytes()).await.map_err(io)?;
            // tokio writes in the background: flush before the file is dropped.
            f.flush().await.map_err(io)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn appends_valid_json_lines() {
        let dir = tempfile::tempdir().unwrap();
        let j = JsonlJournal {
            path: dir.path().join("logs/signatures.jsonl"),
        };
        let e = JournalEntry {
            time: 1_778_100_837,
            origin: "https://sgd.gob.pe".into(),
            filename: "o\"ficio\n.pdf".into(),
            success: true,
            pages: 2,
            ..Default::default()
        };
        j.record(e.clone()).await.unwrap();
        j.record(e).await.unwrap();
        let text = std::fs::read_to_string(&j.path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("{\"time\":\"2026-05-06T")
                && lines[0].contains(r#""filename":"o\"ficio\n.pdf""#)
        );
        assert!(lines[0].ends_with(r#""pages":2,"sha256":""}"#));
    }
}
