use std::net::{Ipv4Addr, Ipv6Addr};

use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
use lorebay_core::{VendorMark, VendorStrength, derive_vendor_mark};
use lorebay_http::RateLimitReservation;
use lorebay_types::{
    LimiterKey, UnixMillisError, hidden_chars, is_unseen, is_visible, shown_characters, unix_millis,
};
use sea_orm::{DbErr, Set};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::task::{JoinError, spawn};
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::AuthState;
use crate::domain::stored::stored_time;
use crate::domain::{encode_random_id, primary_key, random_uuid};
use crate::entity::oauth_client::{ActiveModel, Model};
use crate::rate_limit::RateLimitError;
use crate::repository::OAuthClientRepository;

pub(crate) const AUTHORIZATION_CODE_GRANT: &str = "authorization_code";
pub(crate) const CODE_RESPONSE_TYPE: &str = "code";
pub(crate) const PUBLIC_CLIENT_AUTH_METHOD: &str = "none";

#[derive(Debug, Error)]
pub(crate) enum OAuthClientError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Random(#[from] getrandom::Error),
    #[error(transparent)]
    RateLimit(#[from] RateLimitError),
    #[error(transparent)]
    Task(#[from] JoinError),
    #[error(transparent)]
    Timestamp(#[from] UnixMillisError),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewOAuthClient {
    pub client_name: String,
    pub metadata: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RegisteredClientMetadata {
    pub redirect_uris: Vec<String>,
    #[serde(default)]
    pub software_id: Option<String>,
    #[serde(default)]
    pub software_version: Option<String>,
    #[serde(default)]
    pub posts: Option<bool>,
}

impl RegisteredClientMetadata {
    pub(crate) fn parse(metadata: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(metadata)
    }

    pub(crate) fn vendor_mark(&self, client: &Model) -> VendorMark {
        // The document's address counts too, or a stranger's copy of it would read as verified.
        let addresses: Vec<String> = self
            .redirect_uris
            .iter()
            .chain(&client.metadata_url)
            .cloned()
            .collect();
        derive_vendor_mark(&client.client_name, self.software_id.as_deref(), &addresses)
    }

    /// The answer consent takes without asking; an unverified `posts: false` settles nothing.
    pub(crate) fn settled_posts(&self, strength: VendorStrength) -> Option<bool> {
        self.posts
            .filter(|posts| *posts || strength == VendorStrength::Verified)
    }
}

/// Stores the client and counts it against `key`; a client that isn't stored isn't counted.
pub(crate) async fn register_client(
    state: &AuthState,
    input: NewOAuthClient,
    key: &LimiterKey,
) -> Result<String, OAuthClientError> {
    let client_id = random_uuid()?;
    let model = ActiveModel {
        id: Set(primary_key()),
        client_id: Set(client_id),
        client_name: Set(input.client_name),
        metadata: Set(input.metadata),
        created_at: Set(stored_time(unix_millis(state.clock.now())?)?),
        first_authorized_at: Set(None),
        metadata_url: Set(None),
        metadata_fetched_at: Set(None),
        metadata_refusal: Set(None),
    };
    let (state, key) = (state.clone(), key.clone());
    // A dropped request must not leave an attempt counted for a client that isn't saved.
    spawn(async move { insert_or_release(&state, model, &key).await }).await??;
    Ok(encode_random_id(client_id))
}

async fn insert_or_release(
    state: &AuthState,
    model: ActiveModel,
    key: &LimiterKey,
) -> Result<(), OAuthClientError> {
    let mut reservations = Vec::new();
    match insert_counted(state, model, key, &mut reservations).await {
        Ok(()) => Ok(()),
        // A refusal keeps its count, so the wait it set turns later requests away unread.
        Err(error @ OAuthClientError::RateLimit(RateLimitError::Exceeded { .. })) => Err(error),
        Err(error) => {
            for reservation in reservations {
                if let Err(error) = state
                    .identity
                    .rate_limits
                    .release_reservation(reservation)
                    .await
                {
                    tracing::warn!(%error, "could not release registration attempt");
                }
            }
            Err(error)
        }
    }
}

async fn insert_counted(
    state: &AuthState,
    model: ActiveModel,
    key: &LimiterKey,
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<(), OAuthClientError> {
    let identity = &state.identity;
    let transaction = state.database.begin_write().await?;
    let reserved = identity
        .settings
        .registration_window
        .reserve(
            identity.rate_limits.as_ref(),
            &transaction,
            key,
            reservations,
        )
        .await;
    if let Err(RateLimitError::Exceeded { .. }) = reserved {
        // The database limiter's wait is only kept if this transaction commits.
        state.database.commit_write(transaction).await?;
        return Ok(reserved?);
    }
    reserved?;
    OAuthClientRepository::new(&transaction)
        .insert(model)
        .await?;
    Ok(state.database.commit_write(transaction).await?)
}

/// Whether the client ID is the address of the app's metadata document.
pub(crate) fn names_document(client_id: &str) -> bool {
    client_id.starts_with("https://")
}

/// The client ID the app uses: its document's address, or the ID registration gave it.
pub(crate) fn wire_client_id(client: &Model) -> String {
    client
        .metadata_url
        .clone()
        .unwrap_or_else(|| encode_random_id(client.client_id))
}

// Lorebay's own CLI uses device sign-in, outside the externally registered OAuth clients.
pub(crate) fn oauth_tool_name(name: &str) -> &str {
    let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    let visible = shown_characters(
        name.chars()
            .filter(|&character| !ignorable.contains(character)),
    );
    if visible.trim().to_ascii_lowercase().starts_with("lorebay") {
        "Unverified tool"
    } else {
        name
    }
}

pub(crate) fn valid_redirect_uri(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let loopback = match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(address)) => address == Ipv6Addr::LOCALHOST,
        _ => false,
    };
    (url.scheme() == "https" || url.scheme() == "http" && loopback)
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && value.trim() == value
}

// A person approves an app by its name, so it must show, and hide, reorder or split nothing.
pub(crate) fn is_readable_name(name: &str) -> bool {
    hidden_chars(name).next().is_none()
        && !name.chars().any(is_unseen)
        && name.chars().any(is_visible)
}
