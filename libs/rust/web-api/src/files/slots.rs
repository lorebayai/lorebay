use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use lorebay_core::Caller;
use lorebay_http::too_many_uploads;

use crate::problems::ApiProblem;

const OPEN_UPLOAD_LIMIT: usize = 4;
type UploadCaller = (String, String, Option<String>);

/// Admission shared by every listener in a server process.
#[derive(Debug, Default)]
pub struct UploadSlots {
    callers: Mutex<HashMap<UploadCaller, usize>>,
}

pub(super) struct UploadSlot<'a> {
    slots: &'a UploadSlots,
    caller: UploadCaller,
}

impl UploadSlots {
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
        if *count >= OPEN_UPLOAD_LIMIT {
            return Err(too_many_uploads(OPEN_UPLOAD_LIMIT, retry_after).into());
        }
        *count += 1;
        Ok(UploadSlot {
            slots: self,
            caller: key,
        })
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
