use std::time::SystemTime;

use lorebay_types::unix_millis;

pub(crate) fn now_millis() -> anyhow::Result<i64> {
    Ok(unix_millis(SystemTime::now())?)
}
