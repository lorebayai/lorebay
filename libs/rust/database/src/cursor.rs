use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, TimeDelta, Utc};

/// Converts a system timestamp into Chrono UTC when representable.
pub fn cursor_timestamp(value: SystemTime) -> Option<DateTime<Utc>> {
    match value.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            DateTime::UNIX_EPOCH.checked_add_signed(TimeDelta::from_std(duration).ok()?)
        }
        Err(error) => {
            DateTime::UNIX_EPOCH.checked_sub_signed(TimeDelta::from_std(error.duration()).ok()?)
        }
    }
}
