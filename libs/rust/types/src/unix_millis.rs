use std::num::TryFromIntError;
use std::time::{Duration, SystemTime, SystemTimeError, UNIX_EPOCH};

use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum UnixMillisError {
    #[error(transparent)]
    BeforeEpoch(#[from] SystemTimeError),
    #[error(transparent)]
    Overflow(#[from] TryFromIntError),
}

/// Converts a clock reading to milliseconds since the Unix epoch.
pub fn unix_millis(time: SystemTime) -> Result<i64, UnixMillisError> {
    Ok(i64::try_from(time.duration_since(UNIX_EPOCH)?.as_millis())?)
}

/// Computes the inclusive millisecond retention cutoff for `now` and `window`.
pub fn retention_cutoff_millis(now: SystemTime, window: Duration) -> Result<i64, UnixMillisError> {
    let now_ms = unix_millis(now)?;
    let window_ms = i64::try_from(window.as_millis())?;
    Ok(now_ms.saturating_sub(window_ms))
}
