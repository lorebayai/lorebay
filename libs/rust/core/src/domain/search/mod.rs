mod read;
pub(super) mod typos;

use lorebay_messages::{Message, message};
use lorebay_problem::Problem;
use sea_orm::DbErr;
use serde::Serialize;
use thiserror::Error;
use tokio::sync::OwnedSemaphorePermit;
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use read::{Candidate, Found, Search};

use crate::messages;
use crate::problems::search_problem;
use crate::repository::SearchRow;
use crate::search_text::fold;
use crate::{
    CallTarget, Caller, CallerError, LibraryState, OverLimit, SEARCH_BY_KEY_SURFACE,
    SEARCH_BY_NAME_SURFACE, SpaceAccessError, SpaceError, TaskTextError, TenantError, check_length,
};

pub(super) const QUERY_MAX_WORDS: usize = 10;

/// What a search asks for.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SearchQuery {
    /// 1 to 200 characters by default (a server may set another): words of a name, or a key such as `T-41` or `ops#T-41`.
    pub q: String,
    /// The space the caller is in, by slug or ID; its hits come first.
    #[builder(default = None)]
    pub space: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    File,
    Goal,
    Knowledge,
    Request,
    Space,
    Task,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SearchSpace {
    pub id: String,
    pub slug: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SearchHit {
    pub kind: SearchKind,
    pub id: String,
    /// None for a space and for a Knowledge entry.
    #[schema(required = true)]
    pub key: Option<String>,
    /// A Knowledge entry's path.
    #[schema(required = true)]
    pub path: Option<String>,
    pub name: String,
    /// A file's latest version.
    #[schema(required = true)]
    pub version: Option<i64>,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub space: SearchSpace,
    pub space_archived: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SearchGroup {
    pub kind: SearchKind,
    /// At most five hits, best first.
    pub items: Vec<SearchHit>,
    pub more: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SearchResults {
    /// The exact key's group first; kinds with no hit are left out.
    pub groups: Vec<SearchGroup>,
}

#[derive(Debug, Error)]
pub enum SearchError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("{}", self.message().english())]
    Busy,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidQuery,
    #[error("{}", self.message().english())]
    TooLong(OverLimit),
    #[error("{}", self.message().english())]
    Unsupported,
}

impl SearchError {
    /// The refusal's words; empty for failures answered as server errors.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Busy => message!(messages, "core-search-busy"),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::InvalidQuery => message!(messages, "core-search-invalid-query"),
            Self::TooLong(length) => TaskTextError::TooLong(*length).message(),
            Self::Unsupported => message!(messages, "core-search-unsupported"),
        }
    }
}

// `SpaceAccessError` already answers a tenant that is gone and a refused caller.
impl From<TenantError> for SearchError {
    fn from(error: TenantError) -> Self {
        Self::Access(SpaceAccessError::Tenant(error))
    }
}

impl From<SpaceError> for SearchError {
    fn from(error: SpaceError) -> Self {
        match error {
            SpaceError::Access(error) => Self::Access(error),
            SpaceError::Caller(error) => Self::Caller(error),
            SpaceError::Database(error) => Self::Database(error),
            SpaceError::Tenant(error) => error.into(),
            error => Self::Internal(error.into()),
        }
    }
}

impl SearchError {
    /// Maps public search refusals. Internal failures use the Host's error mapper.
    pub fn problem(&self) -> Option<Problem> {
        search_problem(self)
    }
}

/// The groups of one kind's matches that the caller can open: an exact key's first, then by
/// name, and by misspelled name only when neither finds any.
pub async fn search_records(
    state: &LibraryState,
    caller: &Caller,
    query: &SearchQuery,
) -> Result<SearchResults, SearchError> {
    let released = &state.settings().released;
    let by_key = released.contains(SEARCH_BY_KEY_SURFACE);
    let by_name = released.contains(SEARCH_BY_NAME_SURFACE);
    if !by_key && !by_name {
        return Err(SearchError::Unsupported);
    }
    let q = query.q.trim();
    // Postgres refuses a NUL in a text value.
    if q.is_empty() || q.contains('\0') {
        return Err(SearchError::InvalidQuery);
    }
    check_length(q, state.settings().core.texts.search).map_err(SearchError::TooLong)?;
    let folded = fold(q);
    let words = folded
        .split(' ')
        .filter(|word| !word.is_empty())
        .take(QUERY_MAX_WORDS)
        .collect::<Vec<_>>();
    let slot = acquire_search_slot(state).await?;
    let space = query.space.as_deref();
    let (mut found, names, current, sees_open) = state
        .run_read(caller, "search_records", CallTarget::None, async |handle| {
            let (mut search, sees_open) = Search::open(state, handle, caller, None, None).await?;
            let current = match space {
                Some(space) => Some(search.enter(space).await?),
                None => None,
            };
            let mut found = Found::default();
            if by_key {
                search.by_key(q, &mut found).await?;
            }
            if by_name && !words.is_empty() {
                search.by_name(&words, &mut found).await?;
            }
            let misspelled = by_name && found.is_empty() && typos::may_be_misspelled(&words);
            let names = if misspelled {
                Some(search.names_to_compare().await?)
            } else {
                None
            };
            Ok::<_, SearchError>((found, names, current, sees_open))
        })
        .await?;
    if let Some(names) = names {
        let (_slot, close) = closest_names(slot, &words, names).await?;
        if !close.is_empty() {
            state
                .run_read(caller, "search_records", CallTarget::None, async |handle| {
                    let (search, _) =
                        Search::open(state, handle, caller, current, sees_open).await?;
                    search.by_misspelled_name(&words, close, &mut found).await
                })
                .await?;
        }
    }
    Ok(found.into_results())
}

/// Taken before the read, so waiting searches hold no connection.
pub(super) async fn acquire_search_slot(
    state: &LibraryState,
) -> Result<OwnedSemaphorePermit, SearchError> {
    Ok(timeout(
        state.settings().core.paces.search_wait,
        state.search_slots.clone().acquire_owned(),
    )
    .await
    .map_err(|_| SearchError::Busy)?
    .map_err(anyhow::Error::from)?)
}

async fn closest_names(
    slot: OwnedSemaphorePermit,
    words: &[&str],
    names: Vec<SearchRow>,
) -> Result<(OwnedSemaphorePermit, Vec<(SearchKind, Vec<Candidate>)>), SearchError> {
    let owned = words.iter().map(ToString::to_string).collect::<Vec<_>>();
    // The slot goes with the work, so a dropped request can't free it while it still runs.
    Ok(
        spawn_blocking(move || (slot, typos::closest(&owned, names)))
            .await
            .map_err(anyhow::Error::from)?,
    )
}
