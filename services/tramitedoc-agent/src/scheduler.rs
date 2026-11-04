//! Limpieza de TEMP: una vez 5 s después de arrancar y luego todos los días a
//! la hora configurada (hora local), como el APScheduler del agente Python.

use std::time::Duration;

use chrono::{Local, NaiveTime, TimeDelta};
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

/// Tiempo hasta la próxima ocurrencia de `h:m` en hora local.
pub fn until_next(h: u32, m: u32) -> Duration {
    let now = Local::now().naive_local();
    let target_time = NaiveTime::from_hms_opt(h, m, 0).unwrap_or_default();
    let mut next = now.date().and_time(target_time);
    if next <= now {
        next += TimeDelta::days(1);
    }
    (next - now).to_std().unwrap_or(Duration::from_secs(60))
}
