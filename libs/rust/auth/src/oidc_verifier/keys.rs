use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jsonwebtoken::jwk::{
    AlgorithmParameters, EllipticCurve, Jwk, KeyAlgorithm, KeyOperations, PublicKeyUse,
};
use jsonwebtoken::{Algorithm, DecodingKey};
use reqwest::redirect::Policy;
use reqwest::{Client, Error as ClientError};
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;
use tokio::sync::{Mutex, RwLock};
use tokio::time::Instant;
use tracing::warn;
use typed_builder::TypedBuilder;

use crate::ProviderSettings;

#[derive(Debug, Error)]
pub(crate) enum KeysError {
    #[error("could not fetch signing keys")]
    Unavailable,
    #[error("unknown signing key")]
    Unknown,
}

/// One issuer's verification keys by `kid`, fetched on demand and cached.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(
    builder_method(vis = "pub(self)"),
    builder_type(vis = "pub(self)"),
    field_defaults(setter(into))
)]
pub(super) struct SigningKeys {
    client: Client,
    url: String,
    key_retention: Duration,
    /// The least time between two reads of the key set.
    keys_wait: Duration,
    state: Arc<RwLock<KeyState>>,
    fetching: Arc<Mutex<()>>,
}

impl SigningKeys {
    pub(super) fn new(
        url: String,
        access_token_lifetime: Duration,
        provider: &ProviderSettings,
    ) -> Result<Self, ClientError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(provider.timeout)
            .build()?;
        Ok(Self::builder()
            .client(client)
            .url(url)
            .key_retention(access_token_lifetime.saturating_add(CACHE_TTL))
            .keys_wait(provider.keys_wait)
            .state(Arc::new(RwLock::default()))
            .fetching(Arc::new(Mutex::default()))
            .build())
    }

    pub(super) async fn key(&self, kid: &str) -> Result<SigningKey, KeysError> {
        let (lookup, seen) = self.lookup(kid).await;
        if let Lookup::Found(key) = lookup {
            return Ok(key);
        }
        let _fetching = self.fetching.lock().await;
        let (lookup, attempts) = self.lookup(kid).await;
        match lookup {
            Lookup::Found(key) => return Ok(key),
            // Another request fetched while this one waited; its outcome stands for both.
            _ if attempts != seen => return Err(lookup.into()),
            _ if self.cooling_down(&lookup).await => return Err(lookup.into()),
            _ => {}
        }
        self.fetch(&lookup).await;
        match self.lookup(kid).await.0 {
            Lookup::Found(key) => Ok(key),
            lookup => Err(lookup.into()),
        }
    }

    async fn lookup(&self, kid: &str) -> (Lookup, u64) {
        let state = self.state.read().await;
        let fresh = state.fetched_at.is_some_and(|at| at.elapsed() < CACHE_TTL);
        let key = state
            .keys
            .get(kid)
            .filter(|key| key.last_published_at.elapsed() < self.key_retention);
        let lookup = match (fresh, key) {
            (false, _) => Lookup::Stale,
            (true, Some(key)) => Lookup::Found(key.key.clone()),
            // A failed refetch leaves the key's absence unconfirmed, so the caller is told to retry.
            (true, None) if state.failed_fetch_started_at.is_some() => Lookup::Unconfirmed,
            (true, None) => Lookup::Missing,
        };
        (lookup, state.attempts)
    }

    async fn cooling_down(&self, lookup: &Lookup) -> bool {
        let state = self.state.read().await;
        let recent = |at: Instant| at.elapsed() < self.keys_wait;
        state.failed_fetch_started_at.is_some_and(recent)
            || (matches!(lookup, Lookup::Missing | Lookup::Unconfirmed)
                && state.refetched_at.is_some_and(recent))
    }

    async fn fetch(&self, lookup: &Lookup) {
        let fetched_at = Instant::now();
        if matches!(lookup, Lookup::Missing | Lookup::Unconfirmed) {
            self.state.write().await.refetched_at = Some(fetched_at);
        }
        let result = self.download().await;
        let mut state = self.state.write().await;
        state.attempts += 1;
        state.failed_fetch_started_at = result.is_err().then_some(fetched_at);
        match result {
            Ok(keys) => {
                let last_published_at = Instant::now();
                state
                    .keys
                    .retain(|_, key| key.last_published_at.elapsed() < self.key_retention);
                state.keys.extend(keys.into_iter().map(|(kid, key)| {
                    (
                        kid,
                        CachedSigningKey::builder()
                            .key(key)
                            .last_published_at(last_published_at)
                            .build(),
                    )
                }));
                state.fetched_at = Some(fetched_at);
            }
            Err(error) => warn!(error = %error.without_url(), "signing key fetch failed"),
        }
    }

    async fn download(&self) -> Result<HashMap<String, SigningKey>, ClientError> {
        let document = self
            .client
            .get(&self.url)
            .send()
            .await?
            .error_for_status()?
            .json::<KeySetDocument>()
            .await?;
        Ok(document.keys.into_iter().filter_map(usable_key).collect())
    }
}

// Providers rotate without notice; refresh their published key set within ten minutes.
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

type SigningKey = (Algorithm, DecodingKey);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CachedSigningKey {
    key: SigningKey,
    last_published_at: Instant,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct KeyState {
    keys: HashMap<String, CachedSigningKey>,
    fetched_at: Option<Instant>,
    failed_fetch_started_at: Option<Instant>,
    refetched_at: Option<Instant>,
    attempts: u64,
}

enum Lookup {
    Found(SigningKey),
    Missing,
    Stale,
    Unconfirmed,
}

impl From<Lookup> for KeysError {
    fn from(lookup: Lookup) -> Self {
        match lookup {
            Lookup::Found(_) | Lookup::Missing => Self::Unknown,
            Lookup::Stale | Lookup::Unconfirmed => Self::Unavailable,
        }
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct KeySetDocument {
    keys: Vec<Value>,
}

// Each key parses on its own, so a key type this crate does not know leaves the others usable.
fn usable_key(value: Value) -> Option<(String, SigningKey)> {
    let jwk: Jwk = serde_json::from_value(value).ok()?;
    let (algorithm, key_algorithm) = match &jwk.algorithm {
        AlgorithmParameters::EllipticCurve(parameters)
            if parameters.curve == EllipticCurve::P256 =>
        {
            (Algorithm::ES256, KeyAlgorithm::ES256)
        }
        AlgorithmParameters::RSA(_) => (Algorithm::RS256, KeyAlgorithm::RS256),
        _ => return None,
    };
    let signs = jwk
        .common
        .public_key_use
        .as_ref()
        .is_none_or(|key_use| *key_use == PublicKeyUse::Signature);
    let verifies = jwk
        .common
        .key_operations
        .as_ref()
        .is_none_or(|operations| operations.contains(&KeyOperations::Verify));
    if !signs
        || !verifies
        || !jwk
            .common
            .key_algorithm
            .is_none_or(|declared| declared == key_algorithm)
    {
        return None;
    }
    Some((
        jwk.common.key_id.clone()?,
        (algorithm, DecodingKey::from_jwk(&jwk).ok()?),
    ))
}
