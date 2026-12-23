use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use lorebay_http::RateLimitReservation;
use lorebay_types::{Bases, hidden_chars, unix_millis};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ActiveEnum, DatabaseTransaction, DeriveActiveEnum, EnumIter, Set};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use typed_builder::TypedBuilder;
use unicode_general_category::{GeneralCategory, get_general_category};
use url::{Host, Url};
use uuid::Uuid;

use crate::domain::authorization::AuthorizationError;
use crate::domain::session::retry_at;
use crate::domain::stored::stored_time;
use crate::domain::{
    AUTHORIZATION_CODE_GRANT, CODE_RESPONSE_TYPE, PUBLIC_CLIENT_AUTH_METHOD,
    RegisteredClientMetadata, primary_key, random_uuid, valid_redirect_uri,
};
use crate::entity::oauth_client::{ActiveModel, Model};
use crate::rate_limit::{
    DOCUMENT_ACCOUNT_PREFIX, DOCUMENT_HOST_PREFIX, FixedRateLimit, RateLimitError,
};
use crate::repository::OAuthClientRepository;
use crate::{AuthState, ClientDocumentFetchError};

/// Why an app that identifies by a document can't connect.
#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum AppRefusal {
    #[sea_orm(string_value = "address")]
    Address,
    #[sea_orm(string_value = "client_id_mismatch")]
    ClientIdMismatch,
    #[sea_orm(string_value = "invalid_document")]
    InvalidDocument,
    #[sea_orm(string_value = "redirect_uri_not_listed")]
    RedirectUriNotListed,
    #[sea_orm(string_value = "response")]
    Response,
    #[sea_orm(string_value = "too_large")]
    TooLarge,
    #[sea_orm(string_value = "unreachable")]
    Unreachable,
}

impl AppRefusal {
    pub(crate) fn cause(self) -> String {
        self.to_value()
    }

    pub(crate) fn sentence(self, host: Option<&str>) -> String {
        let site = host.unwrap_or("the app's site");
        let fault = match self {
            Self::Address => "Lorebay can't use this app's address.".to_owned(),
            Self::ClientIdMismatch => {
                format!("The app details at {site} belong to another address.")
            }
            Self::InvalidDocument => format!("Lorebay can't use the app details at {site}."),
            Self::RedirectUriNotListed => {
                format!("The app details at {site} don't list where this sign-in would return.")
            }
            Self::Response => format!("{site} didn't answer with the app's details."),
            Self::TooLarge => format!("The app details at {site} are too large."),
            Self::Unreachable => {
                return format!(
                    "Lorebay couldn't reach {site}. \
                     Try again in a few minutes, or ask your server's administrator."
                );
            }
        };
        format!("{fault} Tell the people who make the app.")
    }
}

/// Keeps document reads to one per address and a few at once across the server.
pub(crate) struct ClientDocumentReads {
    addresses: Mutex<HashMap<String, Weak<AddressTurn>>>,
    // Addresses that just failed in passing, with when each may be read again.
    resting: Mutex<HashMap<String, SystemTime>>,
    in_flight: Semaphore,
}

impl Default for ClientDocumentReads {
    fn default() -> Self {
        Self {
            addresses: Mutex::default(),
            resting: Mutex::default(),
            in_flight: Semaphore::new(READS_IN_FLIGHT),
        }
    }
}

impl ClientDocumentReads {
    fn address(&self, client_id: &str) -> Arc<AddressTurn> {
        let mut addresses = self
            .addresses
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        addresses.retain(|_, turn| turn.strong_count() > 0);
        let turn = addresses
            .get(client_id)
            .and_then(Weak::upgrade)
            .unwrap_or_default();
        addresses.insert(client_id.to_owned(), Arc::downgrade(&turn));
        turn
    }

    fn end_turn(&self, client_id: &str) {
        let mut addresses = self
            .addresses
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        addresses.remove(client_id);
    }

    fn rests(&self, client_id: &str, now: SystemTime) -> bool {
        let resting = self.resting.lock().unwrap_or_else(PoisonError::into_inner);
        resting.get(client_id).is_some_and(|until| now < *until)
    }

    fn rest(&self, client_id: &str, now: SystemTime) {
        let mut resting = self.resting.lock().unwrap_or_else(PoisonError::into_inner);
        resting.retain(|_, until| now < *until);
        resting.insert(client_id.to_owned(), now + REST_AFTER_UNREACHABLE);
    }
}

/// Refuses a document app that is switched off, or whose stored document was refused or is a day old.
pub(crate) fn require_current_document(
    state: &AuthState,
    client: &Model,
) -> Result<(), AuthorizationError> {
    if client.metadata_url.is_none() {
        return Ok(());
    }
    if !state.config.client_metadata_documents {
        return Err(AuthorizationError::NotFound);
    }
    if client
        .metadata_fetched_at
        .is_some_and(|at| age(state, at) < LAST_GOOD_FOR)
    {
        return Ok(());
    }
    // A copy that only got old has no stored cause: nothing renewed it.
    let refusal = client
        .metadata_refusal
        .as_ref()
        .and_then(|cause| AppRefusal::try_from_value(cause).ok())
        .unwrap_or(AppRefusal::Unreachable);
    Err(app_refused(refusal, document_host(client).as_deref()))
}

pub(crate) fn document_host(client: &Model) -> Option<String> {
    let address = Url::parse(client.metadata_url.as_deref()?).ok()?;
    address.host_str().map(str::to_owned)
}

pub(crate) fn unlisted_redirect(client: &Model) -> AuthorizationError {
    match document_host(client) {
        Some(host) => app_refused(AppRefusal::RedirectUriNotListed, Some(&host)),
        None => AuthorizationError::InvalidParameter("redirect_uri"),
    }
}

/// Reads a document app's metadata again when the stored copy is no longer fresh.
pub(crate) async fn refresh_document_client(
    state: &AuthState,
    account_id: Uuid,
    client_id: &str,
) -> Result<(), AuthorizationError> {
    if !state.config.client_metadata_documents {
        return Err(AuthorizationError::InvalidParameter("client_id"));
    }
    let url = document_url(client_id, &state.bases)
        .map_err(|host| app_refused(AppRefusal::Address, host.as_deref()))?;
    if document_age(state, client_id)
        .await?
        .is_some_and(|age| age < FRESH_FOR)
    {
        return Ok(());
    }
    let turn = state.identity.client_document_reads.address(client_id);
    let mut failed = turn.lock().await;
    // The request this one waited for may have stored the document, or failed for both.
    let age = document_age(state, client_id).await?;
    if age.is_some_and(|age| age < FRESH_FOR) {
        return Ok(());
    }
    // The last good document serves through a limit or a passing failure.
    let usable = age.is_some_and(|age| age < LAST_GOOD_FOR);
    let reads = &state.identity.client_document_reads;
    if usable && reads.rests(client_id, state.clock.now()) {
        return Ok(());
    }
    match read_in_turn(state, account_id, &url, &mut failed, usable).await? {
        Read::Stored => Ok(()),
        Read::Limited(_) | Read::Refused(AppRefusal::Unreachable) if usable => Ok(()),
        Read::Limited(retry_after) => Err(AuthorizationError::TooManyAppChecks {
            retry_after,
            retry_at: retry_at(state.clock.as_ref(), retry_after)?,
        }),
        Read::Refused(refusal) => Err(app_refused(refusal, url.host_str())),
    }
}

/// One address's turn to read, with the failure the requests waiting for it share.
type AddressTurn = AsyncMutex<Option<AppRefusal>>;

const ADDRESS_MAX_BYTES: usize = 512;
// Fillers that print as empty space but count as letters, marks or symbols.
const BLANKS: [char; 6] = [
    '\u{34f}', '\u{115f}', '\u{1160}', '\u{2800}', '\u{3164}', '\u{ffa0}',
];
const FRESH_FOR: Duration = Duration::from_secs(5 * 60);
// The longest a stored document serves, to a consent page or a decision.
const LAST_GOOD_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const READS_IN_FLIGHT: usize = 8;
const BUSY_RETRY: Duration = Duration::from_secs(60);
// How long a good copy serves after a passing failure before the address is read again.
const REST_AFTER_UNREACHABLE: Duration = Duration::from_secs(60);
const READ_LIMIT_WINDOW: Duration = Duration::from_secs(60 * 60);
// An account gets far fewer reads than a host, so one account can't use up a host's.
const ACCOUNT_READS: u32 = 10;
const HOST_READS: u32 = 100;

enum Read {
    Limited(Duration),
    Refused(AppRefusal),
    Stored,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ClientDocument {
    client_id: String,
    client_name: String,
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
    grant_types: Option<Vec<String>>,
    response_types: Option<Vec<String>>,
    software_id: Option<String>,
    software_version: Option<String>,
    posts: Option<bool>,
    client_secret: Option<IgnoredAny>,
    client_secret_expires_at: Option<IgnoredAny>,
}

impl ClientDocument {
    fn parse(bytes: &[u8]) -> Result<Self, AppRefusal> {
        // An array would also deserialize into a struct, field by field.
        let object: Map<String, Value> =
            serde_json::from_slice(bytes).map_err(|_| AppRefusal::InvalidDocument)?;
        Self::deserialize(Value::Object(object)).map_err(|_| AppRefusal::InvalidDocument)
    }

    /// Whether it asks for what Lorebay gives: a code, with no client secret or key.
    fn is_public_code_client(&self) -> bool {
        let unauthenticated = match &self.token_endpoint_auth_methods_supported {
            Some(methods) => methods
                .iter()
                .any(|method| method == PUBLIC_CLIENT_AUTH_METHOD),
            None => self
                .token_endpoint_auth_method
                .as_deref()
                .is_none_or(|method| method == PUBLIC_CLIENT_AUTH_METHOD),
        };
        let allows = |values: &Option<Vec<String>>, wanted: &str| {
            values
                .as_ref()
                .is_none_or(|values| values.iter().any(|value| value == wanted))
        };
        unauthenticated
            && allows(&self.grant_types, AUTHORIZATION_CODE_GRANT)
            && allows(&self.response_types, CODE_RESPONSE_TYPE)
            && self.client_secret.is_none()
            && self.client_secret_expires_at.is_none()
    }
}

fn app_refused(refusal: AppRefusal, host: Option<&str>) -> AuthorizationError {
    AuthorizationError::AppRefused {
        refusal,
        host: host.map(str::to_owned),
    }
}

fn age(state: &AuthState, fetched_at: DateTimeWithTimeZone) -> Duration {
    state
        .clock
        .now()
        .duration_since(SystemTime::from(fetched_at))
        .unwrap_or_default()
}

/// The address a document client ID names, or its host when Lorebay doesn't read that address.
fn document_url(client_id: &str, bases: &Bases) -> Result<Url, Option<String>> {
    let url = Url::parse(client_id).map_err(|_| None)?;
    let own = [
        Some(&bases.web),
        Some(&bases.api),
        Some(&bases.mcp),
        bases.previews.as_ref(),
    ];
    let readable = url.as_str() == client_id
        && client_id.len() <= ADDRESS_MAX_BYTES
        && matches!(url.host(), Some(Host::Domain(domain)) if !domain.ends_with('.'))
        && own
            .into_iter()
            .flatten()
            .all(|base| base.host_str() != url.host_str())
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.port().is_none()
        && url.path() != "/";
    if readable {
        Ok(url)
    } else {
        Err(url.host_str().map(str::to_owned))
    }
}

async fn document_age(
    state: &AuthState,
    client_id: &str,
) -> Result<Option<Duration>, AuthorizationError> {
    let fetched_at = OAuthClientRepository::new(state.database.connection())
        .by_client_id(client_id)
        .await?
        .and_then(|client| client.metadata_fetched_at);
    Ok(fetched_at.map(|at| age(state, at)))
}

/// Reads the address once for this request and the ones waiting on `failed`.
async fn read_in_turn(
    state: &AuthState,
    account_id: Uuid,
    url: &Url,
    failed: &mut Option<AppRefusal>,
    usable: bool,
) -> Result<Read, AuthorizationError> {
    if let Some(refusal) = *failed {
        return Ok(Read::Refused(refusal));
    }
    let read = read_client(state, account_id, url).await?;
    let Read::Refused(refusal) = read else {
        return Ok(read);
    };
    let reads = &state.identity.client_document_reads;
    if refusal != AppRefusal::Unreachable {
        // Only the request that read forgets, before its turn ends, so a later copy stays.
        forget_document(state, url.as_str(), refusal).await?;
    } else if usable {
        reads.rest(url.as_str(), state.clock.now());
    }
    *failed = Some(refusal);
    // Only the requests already waiting share a failure; a later one reads again.
    reads.end_turn(url.as_str());
    Ok(Read::Refused(refusal))
}

async fn read_client(
    state: &AuthState,
    account_id: Uuid,
    url: &Url,
) -> Result<Read, AuthorizationError> {
    let host = url.host_str().unwrap_or_default();
    // Taken before the limits, so a busy server spends none of them.
    let Ok(_in_flight) = state.identity.client_document_reads.in_flight.try_acquire() else {
        return Ok(Read::Limited(BUSY_RETRY));
    };
    if let Some(retry_after) = over_limit(state, account_id, host).await? {
        return Ok(Read::Limited(retry_after));
    }
    let document = state
        .client_document_source
        .fetch(url)
        .await
        .map_err(|error| match error {
            ClientDocumentFetchError::Response => AppRefusal::Response,
            ClientDocumentFetchError::TooLarge => AppRefusal::TooLarge,
            ClientDocumentFetchError::Unreachable => AppRefusal::Unreachable,
        })
        .and_then(|bytes| {
            let name_max_bytes = state.config.registration_client_name_max_bytes;
            check_document(&bytes, url.as_str(), name_max_bytes)
        });
    match document {
        Ok((client_name, metadata)) => {
            store_document(state, url.as_str(), client_name, &metadata).await?;
            Ok(Read::Stored)
        }
        Err(refusal) => {
            if refusal == AppRefusal::Unreachable {
                tracing::warn!(
                    host,
                    "could not read a client metadata document; check outbound access, \
                     or set identity.client_metadata_documents to false"
                );
            }
            Ok(Read::Refused(refusal))
        }
    }
}

/// How long to wait when the account or the document's host has no read left; such a read counts
/// against neither.
async fn over_limit(
    state: &AuthState,
    account_id: Uuid,
    host: &str,
) -> Result<Option<Duration>, AuthorizationError> {
    let transaction = state.database.begin_write().await?;
    let mut reservations = Vec::new();
    let counted = count_read(state, &transaction, account_id, host, &mut reservations).await;
    let outcome = match counted {
        Ok(()) => state
            .database
            .commit_write(transaction)
            .await
            .map(|()| None)
            .map_err(AuthorizationError::from),
        Err(RateLimitError::Exceeded { retry_after }) => {
            transaction.rollback().await?;
            Ok(Some(retry_after))
        }
        Err(error) => Err(anyhow::Error::from(error).into()),
    };
    if !matches!(outcome, Ok(None)) {
        release_reads(state, reservations).await;
    }
    outcome
}

async fn count_read(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    host: &str,
    reservations: &mut Vec<RateLimitReservation>,
) -> Result<(), RateLimitError> {
    let identity = &state.identity;
    let account = (
        DOCUMENT_ACCOUNT_PREFIX,
        account_id.to_string(),
        ACCOUNT_READS,
    );
    let host = (DOCUMENT_HOST_PREFIX, host.to_owned(), HOST_READS);
    for (prefix, value, reads) in [account, host] {
        let window = FixedRateLimit::new(
            READ_LIMIT_WINDOW,
            NonZeroU32::new(reads).unwrap_or(NonZeroU32::MIN),
        );
        let key = identity.hash_key.limiter_key(prefix, &value);
        let store = identity.rate_limits.as_ref();
        window
            .reserve(store, transaction, &key, reservations)
            .await?;
    }
    Ok(())
}

// A store outside the database keeps what a rolled-back transaction counted, until released.
async fn release_reads(state: &AuthState, reservations: Vec<RateLimitReservation>) {
    for reservation in reservations {
        let store = &state.identity.rate_limits;
        if let Err(error) = store.release_reservation(reservation).await {
            tracing::warn!(%error, "could not release a client metadata document read");
        }
    }
}

fn check_document(
    bytes: &[u8],
    client_id: &str,
    name_max_bytes: usize,
) -> Result<(String, RegisteredClientMetadata), AppRefusal> {
    let document = ClientDocument::parse(bytes)?;
    if document.client_id != client_id {
        return Err(AppRefusal::ClientIdMismatch);
    }
    let public = document.is_public_code_client();
    let redirect_uris: Vec<String> = document
        .redirect_uris
        .into_iter()
        .filter(|uri| valid_redirect_uri(uri))
        .collect();
    let name = document.client_name;
    let blank = |value: &Option<String>| {
        value
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
    };
    if !public
        || redirect_uris.is_empty()
        || name.len() > name_max_bytes
        || !is_readable_name(&name)
        || blank(&document.software_id)
        || blank(&document.software_version)
    {
        return Err(AppRefusal::InvalidDocument);
    }
    let metadata = RegisteredClientMetadata::builder()
        .redirect_uris(redirect_uris)
        .software_id(document.software_id)
        .software_version(document.software_version)
        .posts(document.posts)
        .build();
    Ok((name, metadata))
}

// A person approves an app by its name, so it must show, and hide, reorder or split nothing.
fn is_readable_name(name: &str) -> bool {
    hidden_chars(name).next().is_none()
        && !name.chars().any(misleads)
        && name.chars().any(is_visible)
}

// What `hidden_chars` lets through in running text. It alone judges the two joiners.
fn misleads(character: char) -> bool {
    let unseen = matches!(
        get_general_category(character),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator
    );
    BLANKS.contains(&character) || (unseen && !matches!(character, '\u{200c}' | '\u{200d}'))
}

fn is_visible(character: char) -> bool {
    !character.is_whitespace()
        && !matches!(
            get_general_category(character),
            GeneralCategory::EnclosingMark
                | GeneralCategory::Format
                | GeneralCategory::NonspacingMark
                | GeneralCategory::PrivateUse
                | GeneralCategory::SpacingMark
                | GeneralCategory::Unassigned
        )
}

async fn store_document(
    state: &AuthState,
    client_id: &str,
    client_name: String,
    metadata: &RegisteredClientMetadata,
) -> Result<(), AuthorizationError> {
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let now = stored_time(now)?;
    let model = ActiveModel {
        id: Set(primary_key()),
        // Never sent out: the document's address is this client's ID.
        client_id: Set(random_uuid().map_err(anyhow::Error::from)?),
        client_name: Set(client_name),
        metadata: Set(serde_json::to_string(metadata).map_err(anyhow::Error::from)?),
        created_at: Set(now),
        first_authorized_at: Set(None),
        metadata_url: Set(Some(client_id.to_owned())),
        metadata_fetched_at: Set(Some(now)),
        metadata_refusal: Set(None),
    };
    let transaction = state.database.begin_write().await?;
    OAuthClientRepository::new(&transaction)
        .upsert_document(model)
        .await?;
    state.database.commit_write(transaction).await?;
    Ok(())
}

// A removed or refused document must not serve again, neither here nor at a decision.
async fn forget_document(
    state: &AuthState,
    client_id: &str,
    refusal: AppRefusal,
) -> Result<(), AuthorizationError> {
    let transaction = state.database.begin_write().await?;
    OAuthClientRepository::new(&transaction)
        .forget_document(client_id, refusal.cause())
        .await?;
    state.database.commit_write(transaction).await?;
    Ok(())
}
