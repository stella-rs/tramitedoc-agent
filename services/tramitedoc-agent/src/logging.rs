//! Logs en JSON, una línea por evento, con el mismo formato que el agente
//! Python: `{"level": "info", "msg": "...", "time": "2026-11-04 17:35:56"}`.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

pub struct JsonLine;

impl<S, N> FormatEvent<S, N> for JsonLine
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _: &FmtContext<'_, S, N>,
        mut w: Writer<'_>,
        event: &Event<'_>,
    ) -> std::fmt::Result {
        let mut msg = MessageVisitor(String::new());
        event.record(&mut msg);
        let line = serde_json::json!({
            "level": level_name(*event.metadata().level()),
            "msg": msg.0,
            "time": chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        });
        writeln!(w, "{}", td_ws::protocol::to_python_json(&line))
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "error",
        Level::WARN => "warning",
        Level::INFO => "info",
        Level::DEBUG | Level::TRACE => "debug",
    }
}

struct MessageVisitor(String);

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }
}

/// Nivel del config (`debug`, `info`, `warn`/`warning`, `error`).
pub fn filter(level: &str) -> EnvFilter {
    let lvl = match level.to_ascii_lowercase().as_str() {
        "debug" => "debug",
        "warn" | "warning" => "warn",
        "error" => "error",
        _ => "info",
    };
    // Solo los crates propios; las dependencias quedan en `warn`.
    const OWN: &[&str] = &[
        "tramitedoc_agent",
        "td_application",
        "td_domain",
        "td_ws",
        "td_grpc",
        "td_os",
        "td_net",
    ];
    let directives: Vec<String> = std::iter::once("warn".to_string())
        .chain(OWN.iter().map(|c| format!("{c}={lvl}")))
        .collect();
    EnvFilter::new(directives.join(","))
}

/// Consola + archivo. Si el archivo no se puede abrir, solo consola.
pub fn init(log_file: &Path, level: &str) {
    let file = log_file
        .parent()
        .map(std::fs::create_dir_all)
        .transpose()
        .ok()
        .and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_file)
                .ok()
        });

    let stdout = tracing_subscriber::fmt::layer()
        .event_format(JsonLine)
        .with_writer(std::io::stdout)
        .with_filter(filter(level));
    let file_layer = file.map(|f| {
        tracing_subscriber::fmt::layer()
            .event_format(JsonLine)
            .with_ansi(false)
            .with_writer(Mutex::new(f))
            .with_filter(filter(level))
    });
    let _ = tracing_subscriber::registry()
        .with(stdout)
        .with(file_layer)
        .try_init();
}
