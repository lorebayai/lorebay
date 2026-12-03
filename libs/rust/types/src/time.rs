use std::time::SystemTime;

use crate::{UnixMillisError, unix_millis};

pub fn now_millis() -> Result<i64, UnixMillisError> {
    unix_millis(SystemTime::now())
}
