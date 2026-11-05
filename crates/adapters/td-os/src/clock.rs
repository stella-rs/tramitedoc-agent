use chrono::{Datelike, Local, Utc};
use td_domain::ports::Clock;

/// Reloj del sistema (año en hora local, como `datetime.now()` en Python).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        Utc::now().timestamp()
    }
    fn current_year(&self) -> i32 {
        Local::now().year()
    }
}
