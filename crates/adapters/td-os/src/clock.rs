use chrono::{Datelike, Local, Utc};
use td_domain::ports::Clock;

/// System clock (year in local time, like Python's `datetime.now()`).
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
