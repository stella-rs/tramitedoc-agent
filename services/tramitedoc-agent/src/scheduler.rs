//! TEMP cleanup: once 5 s after startup, then daily at the configured local time, like 1.x's APScheduler.

use std::time::Duration;

use jiff::ToSpan;
use jiff::civil::Time;
use td_application::DesktopUseCases;
use tracing::{error, info, warn};

pub async fn run_cleanup(app: DesktopUseCases, at: Option<(u32, u32)>) {
    tokio::time::sleep(Duration::from_secs(5)).await;
    if let Err(e) = app.cleanup_temp().await {
        error!("Error en limpieza inicial: {e}");
    }
    let Some((h, m)) = at else {
        warn!("No se pudo configurar el scheduler: temp_cleanup_hour inválido");
        return;
    };
    info!("Limpieza TEMP programada para las {h:02}:{m:02} diariamente");
    loop {
        tokio::time::sleep(until_next(h, m)).await;
        if let Err(e) = app.cleanup_temp().await {
            error!("Error en limpieza de TEMP: {e}");
        }
    }
}

/// Time until the next occurrence of `h:m` in local time.
pub fn until_next(h: u32, m: u32) -> Duration {
    // Wall-clock (civil) arithmetic, as before with chrono's naive local time.
    let now = jiff::Zoned::now().datetime();
    let target_time = Time::new(
        i8::try_from(h).unwrap_or(0),
        i8::try_from(m).unwrap_or(0),
        0,
        0,
    )
    .unwrap_or_default();
    let mut next = now.date().to_datetime(target_time);
    if next <= now {
        next = next.checked_add(1.day()).unwrap_or(next);
    }
    Duration::try_from(now.duration_until(next)).unwrap_or(Duration::from_secs(60))
}
