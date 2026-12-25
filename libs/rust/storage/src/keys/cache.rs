use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use lorebay_types::Clock;
use tokio::time::interval;

use crate::keys::{KEY_LEN, call_error, key_call};
use crate::{KeyProvider, KeyProviderError, Scope, ScopeKey, Settings, StorageError, WrappedKey};

/// Keeps unwrapped roots for `keys.cache`; construction requires a Tokio runtime.
#[derive(Clone)]
pub struct RootCache {
    state: Arc<CacheState>,
}

impl RootCache {
    pub fn new(provider: Arc<dyn KeyProvider>, clock: Arc<dyn Clock>, settings: &Settings) -> Self {
        let state = Arc::new(CacheState {
            provider,
            clock,
            settings: *settings,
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
                let provider = self.state.provider.clone();
                let limit = self.state.settings.provider_timeout;
                let loading = unwrap_root((provider, limit), *scope, wrapped.clone())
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
        if is_flight(entries.get(scope), &loading) {
            if let Ok(key) = &result {
                entries.insert(
                    *scope,
                    Entry {
                        wrapped: wrapped.clone(),
                        state: EntryState::Ready(CachedRoot {
                            key: key.clone(),
                            expires: self.state.clock.now() + self.state.settings.key_cache,
                        }),
                    },
                );
            } else {
                entries.remove(scope);
            }
        }
        result.map_err(|error| call_error(error, &self.state.settings))
    }

    /// Removes the root and prevents an in-flight unwrap from caching it again.
    pub fn evict(&self, scope: &Scope) {
        self.state
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(scope);
    }

    pub(crate) fn insert(&self, scope: Scope, wrapped: WrappedKey, key: ScopeKey) {
        self.state
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(
                scope,
                Entry {
                    wrapped,
                    state: EntryState::Ready(CachedRoot {
                        key,
                        expires: self.state.clock.now() + self.state.settings.key_cache,
                    }),
                },
            );
    }
}

const SWEEP_INTERVAL: Duration = Duration::from_secs(1);

type Loading = Shared<BoxFuture<'static, Result<ScopeKey, Arc<KeyProviderError>>>>;

struct CacheState {
    provider: Arc<dyn KeyProvider>,
    clock: Arc<dyn Clock>,
    settings: Settings,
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
    (provider, limit): (Arc<dyn KeyProvider>, Duration),
    scope: Scope,
    wrapped: WrappedKey,
) -> Result<ScopeKey, Arc<KeyProviderError>> {
    let context = scope.context();
    let key = key_call(limit, || provider.unwrap(&context, &wrapped))
        .await
        .map_err(Arc::new)?;
    if key.expose().len() != KEY_LEN {
        return Err(Arc::new(KeyProviderError::InvalidKey));
    }
    Ok(ScopeKey(key))
}

fn is_flight(entry: Option<&Entry>, loading: &Loading) -> bool {
    match entry.map(|entry| &entry.state) {
        Some(EntryState::Loading(current)) => current.ptr_eq(loading),
        _ => false,
    }
}
