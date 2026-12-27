use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use lorebay_config::Group;
use lorebay_core::Caller;
use lorebay_http::too_many_uploads;

use crate::problems::ApiProblem;

const DEFAULT_UPLOADS_AT_ONCE: usize = 4;
const UPLOADS_AT_ONCE_RANGE: RangeInclusive<usize> = 1..=32;
type UploadCaller = (String, String, Option<String>);

/// Admission shared by every listener in a server process; 4 uploads at once per caller by default.
#[derive(Debug)]
pub struct UploadSlots {
    callers: Mutex<HashMap<UploadCaller, usize>>,
    at_once: usize,
}

pub(super) struct UploadSlot<'a> {
    slots: &'a UploadSlots,
    caller: UploadCaller,
}

impl UploadSlots {
    /// Checks `uploads_at_once`, 1 to 32 and 4 by default, through the `files.advanced` group.
    pub fn check(group: &mut Group<'_>, uploads_at_once: Option<i64>) -> Self {
        let at_once = group.count(
            "uploads_at_once",
            uploads_at_once,
            DEFAULT_UPLOADS_AT_ONCE,
            UPLOADS_AT_ONCE_RANGE,
        );
        Self {
            at_once: at_once.value,
            ..Self::default()
        }
    }

    pub(super) fn take(
        &self,
        caller: &Caller,
        retry_after: Duration,
    ) -> Result<UploadSlot<'_>, ApiProblem> {
        let key = (
            caller.tenant_id.clone(),
            caller.person_id.clone(),
            caller.agent.as_ref().map(|agent| agent.id.clone()),
        );
        let mut callers = self.callers.lock().unwrap_or_else(PoisonError::into_inner);
        let count = callers.entry(key.clone()).or_default();
        if *count >= self.at_once {
            return Err(too_many_uploads(self.at_once, retry_after).into());
        }
        *count += 1;
        Ok(UploadSlot {
            slots: self,
            caller: key,
        })
    }
}

impl Default for UploadSlots {
    fn default() -> Self {
        Self {
            callers: Mutex::default(),
            at_once: DEFAULT_UPLOADS_AT_ONCE,
        }
    }
}

impl Drop for UploadSlot<'_> {
    fn drop(&mut self) {
        let mut callers = self
            .slots
            .callers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = callers.get_mut(&self.caller) {
            *count -= 1;
            if *count == 0 {
                callers.remove(&self.caller);
            }
        }
    }
}
