//! Typed and sectioned config from files and prefixed environment variables.

pub use checks::*;
pub use sections::*;

mod checks;
mod sections;

use std::time::Duration;

/// Parses an unsigned integer followed by one of `s`, `m`, `h`, or `d`.
pub fn parse_whole_duration(value: &str) -> Option<Duration> {
    let (number, unit) = value.split_at_checked(value.len().checked_sub(1)?)?;
    let multiplier = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        _ => return None,
    };
    if !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    number
        .parse::<u64>()
        .ok()?
        .checked_mul(multiplier)
        .map(Duration::from_secs)
}
