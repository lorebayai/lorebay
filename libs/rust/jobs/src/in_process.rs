use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use futures_util::future::BoxFuture;

use crate::{JobLeases, JobLeasesCapabilities, LeaseKey, LeaseSession};

/// In-process leases. Sessions opened from one value or its clones exclude each other.
#[derive(Clone, Debug, Default)]
pub struct InProcessLeases {
    held: Arc<Mutex<HashSet<LeaseKey>>>,
}

impl JobLeases for InProcessLeases {
    fn capabilities(&self) -> JobLeasesCapabilities {
        JobLeasesCapabilities {
            multi_replica: false,
        }
    }

    fn open(&self) -> BoxFuture<'_, Result<Box<dyn LeaseSession>>> {
        Box::pin(async {
            let session: Box<dyn LeaseSession> = Box::new(InProcessSession {
                held: self.held.clone(),
                owned: HashSet::new(),
            });
            Ok(session)
        })
    }
}

struct InProcessSession {
    held: Arc<Mutex<HashSet<LeaseKey>>>,
    owned: HashSet<LeaseKey>,
}

impl LeaseSession for InProcessSession {
    fn try_take<'a>(&'a mut self, keys: &'a [LeaseKey]) -> BoxFuture<'a, Result<Vec<LeaseKey>>> {
        Box::pin(async move {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            let mut seen = HashSet::new();
            let mut taken = Vec::new();
            for key in keys.iter().copied().filter(|&key| seen.insert(key)) {
                if self.owned.contains(&key) || held.insert(key) {
                    self.owned.insert(key);
                    taken.push(key);
                }
            }
            Ok(taken)
        })
    }

    fn free(&mut self, key: LeaseKey) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            if !self.owned.remove(&key) {
                return Ok(false);
            }
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            Ok(held.remove(&key))
        })
    }

    fn heartbeat(&mut self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(async move {
            drop(self);
            Ok(())
        })
    }
}

impl Drop for InProcessSession {
    fn drop(&mut self) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        for key in &self.owned {
            held.remove(key);
        }
    }
}
