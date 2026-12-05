use std::sync::Arc;

use anyhow::{Result, ensure};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The sandboxes one replica runs at once.
#[derive(Clone, Debug)]
pub(crate) struct Capacity {
    permits: Arc<Semaphore>,
}

impl Capacity {
    pub(crate) fn new(limit: usize) -> Result<Self> {
        ensure!(
            limit <= Semaphore::MAX_PERMITS,
            "sandbox.max_concurrent exceeds the platform limit of {}",
            Semaphore::MAX_PERMITS
        );
        Ok(Self {
            permits: Arc::new(Semaphore::new(limit)),
        })
    }

    pub(crate) fn try_take(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.permits).try_acquire_owned().ok()
    }
}
