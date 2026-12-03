use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use lorebay_types::Clock;
use tokio::time::{interval, timeout};

use crate::keys::KEY_LEN;
use crate::{KeyProvider, KeyProviderError, Scope, ScopeKey, StorageError, WrappedKey};

/// Keeps unwrapped roots for five minutes; construction requires a Tokio runtime.
#[derive(Clone)]
pub struct RootCache {
    state: Arc<CacheState>,
}

impl RootCache {
    pub fn new(provider: Arc<dyn KeyProvider>, clock: Arc<dyn Clock>) -> Self {
        let state = Arc::new(CacheState {
            provider,
            clock,
            entries: Mutex::new(HashMap::new()),
        });
        let weak = Arc::downgrade(&state);
        tokio::spawn(async move {
            let mut tick = interval(SWEEP_INTERVAL);
            loop {
                tick.tick().await;
                let Some(state) = weak.upgrade() else { break };
                state.sweep();
            }
        });
        Self { state }
    }

    /// Concurrent misses share the result, including failures; hits also match the wrapped key.
    pub async fn open(
        &self,
        scope: &Scope,
        wrapped: &WrappedKey,
    ) -> Result<ScopeKey, StorageError> {
        let loading = {
            let mut entries = self
                .state
                .entries
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if let Some(entry) = entries.get(scope).filter(|entry| entry.wrapped == *wrapped) {
                match &entry.state {
                    EntryState::Ready(root) if root.expires > self.state.clock.now() => {
                        return Ok(root.key.clone());
                    }
                    EntryState::Loading(loading) => Some(loading.clone()),
                    _ => None,
                }
            } else {
                None
            }
            .unwrap_or_else(|| {
                let loading = unwrap_root(self.state.provider.clone(), *scope, wrapped.clone())
                    .boxed()
                    .shared();
                entries.insert(
                    *scope,
                    Entry {
                        wrapped: wrapped.clone(),
                        state: EntryState::Loading(loading.clone()),
                    },
                );
                loading
            })
        };
        let result = loading.clone().await;
        let mut entries = self
            .state
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // An erased scope or a newer wrapped key must not be repopulated by an older flight.
        if entries.get(scope).is_some_and(|entry| matches!(&entry.state, EntryState::Loading(current) if current.ptr_eq(&loading))) {
            if let Ok(key) = &result {
                entries.insert(*scope, Entry { wrapped: wrapped.clone(), state: EntryState::Ready(CachedRoot {
                    key: key.clone(), expires: self.state.clock.now() + ROOT_LIFETIME,
                }) });
            } else { entries.remove(scope); }
        }
        result.map_err(storage_error)
    }

    /// Removes the root and prevents an in-flight unwrap from caching it again.
    pub fn evict(&self, scope: &Scope) {
        self.state
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(scope);
    }
}

const CALL_TIMEOUT: Duration = Duration::from_secs(1);
const ROOT_LIFETIME: Duration = Duration::from_secs(300);
const SWEEP_INTERVAL: Duration = Duration::from_secs(1);

type Loading = Shared<BoxFuture<'static, Result<ScopeKey, Arc<KeyProviderError>>>>;

struct CacheState {
    provider: Arc<dyn KeyProvider>,
    clock: Arc<dyn Clock>,
    entries: Mutex<HashMap<Scope, Entry>>,
}

struct CachedRoot {
    key: ScopeKey,
    expires: SystemTime,
}

enum EntryState {
    Loading(Loading),
    Ready(CachedRoot),
}

struct Entry {
    wrapped: WrappedKey,
    state: EntryState,
}

impl CacheState {
    fn sweep(&self) {
        let now = self.clock.now();
        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .retain(|_, entry| match &entry.state {
                EntryState::Loading(loading) => {
                    loading.strong_count().is_some_and(|count| count > 1)
                }
                EntryState::Ready(root) => root.expires > now,
            });
    }
}

async fn unwrap_root(
    provider: Arc<dyn KeyProvider>,
    scope: Scope,
    wrapped: WrappedKey,
) -> Result<ScopeKey, Arc<KeyProviderError>> {
    let context = scope.context();
    for attempt in 0..2 {
        let error = match timeout(CALL_TIMEOUT, provider.unwrap(&context, &wrapped)).await {
            Ok(Ok(key)) if key.expose().len() == KEY_LEN => return Ok(ScopeKey(key)),
            Ok(Ok(_)) => KeyProviderError::InvalidKey,
            Ok(Err(error)) => error,
            Err(error) => KeyProviderError::Unavailable(Box::new(error)),
        };
        if attempt == 1
            || !matches!(
                error,
                KeyProviderError::Throttled(_) | KeyProviderError::Unavailable(_)
            )
        {
            return Err(Arc::new(error));
        }
    }
    Err(Arc::new(KeyProviderError::InvalidKey))
}

fn storage_error(error: Arc<KeyProviderError>) -> StorageError {
    match &*error {
        KeyProviderError::InvalidKey => StorageError::KeyRefused(KeyProviderError::InvalidKey),
        KeyProviderError::KeyFile { path, reason } => {
            StorageError::KeyRefused(KeyProviderError::KeyFile {
                path: path.clone(),
                reason: reason.clone(),
            })
        }
        KeyProviderError::Other(_) => {
            StorageError::KeyRefused(KeyProviderError::Other(Box::new(error)))
        }
        KeyProviderError::Throttled(_) => StorageError::KeysUnavailable {
            retry_after: Duration::from_secs(1),
            source: Box::new(error),
        },
        KeyProviderError::Unavailable(_) => StorageError::KeysUnavailable {
            retry_after: Duration::from_secs(5),
            source: Box::new(error),
        },
        KeyProviderError::UnknownMaster(id) => {
            StorageError::KeyRefused(KeyProviderError::UnknownMaster(*id))
        }
    }
}
