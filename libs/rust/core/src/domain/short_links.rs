use lorebay_http::SERVER_INTERNAL;
use lorebay_types::encoded_record_url;
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::{Value, json};
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::goals::{Goal, GoalError, get_goal_by_id};
use super::id::{CROCKFORD_ALPHABET, LINK_TOKEN_LENGTH, random_link_token};
use super::person_requests::read_request_in_tenant;
use super::spaces::{
    SpaceIdentity, read_directory_space, read_space, space_address, space_namespace,
};
use super::stored::stored_id;
use crate::repository::{
    GoalRepository, PersonRequestRepository, ShortLinkRepository, SpaceRepository,
};
use crate::{
    CallTarget, Caller, FoundSpace, LibrarySettings, LibraryState, ListedSpace, PersonRequestError,
    SHORT_LINKS_SURFACE, Space, SpaceAccessError, SpaceError, SpaceNamespace, TargetKind,
};

/// Detail string returned for every unknown, foreign, hand-off or unreadable link.
pub const LINK_NOT_FOUND_DETAIL: &str = "This link doesn't exist or you don't have access.";

#[derive(Debug, Error)]
pub enum LinkReadError {
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{LINK_NOT_FOUND_DETAIL}")]
    NotFound,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkKind {
    ConsentHandOff,
    Goal,
    Request,
    Space,
}

pub enum FoundLink {
    ConsentHandOff,
    Goal {
        tenant_id: String,
        goal_id: String,
    },
    Request {
        tenant_id: String,
        request_id: String,
    },
    Space {
        tenant_id: String,
    },
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalLink {
    pub goal: Goal,
    pub namespace: SpaceNamespace,
    pub space: SpaceIdentity,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceLink {
    pub namespace: SpaceNamespace,
    pub space: LinkedSpace,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestLink {
    pub id: String,
    pub key: Option<String>,
    pub namespace: SpaceNamespace,
    pub space: Option<SpaceIdentity>,
}

#[derive(Clone, Debug)]
pub enum LinkedSpace {
    Found(FoundSpace),
    Member(Box<Space>),
}

/// Accepts exactly eight lowercase Crockford Base32 characters.
pub fn valid_link_token(token: &str) -> bool {
    token.len() == LINK_TOKEN_LENGTH && token.bytes().all(|byte| CROCKFORD_ALPHABET.contains(&byte))
}

/// Reserves a token across all link kinds in the caller's transaction.
pub async fn reserve_link_token<C: ConnectionTrait>(
    connection: &C,
    kind: LinkKind,
) -> Result<String, DbErr> {
    let reservations = ShortLinkRepository::builder()
        .connection(connection)
        .build();
    for _ in 0..ALLOCATION_ATTEMPTS {
        let token = random_link_token()
            .map_err(|error| DbErr::Custom(format!("Could not generate short link: {error}")))?;
        if reservations.reserve(&token, kind.letter()).await? {
            return Ok(token);
        }
    }
    Err(DbErr::Custom(
        "Could not reserve a unique short link".into(),
    ))
}

/// Reads what a token names and its tenant, or `None` for an unknown token or deleted object.
pub async fn find_link<C: ConnectionTrait>(
    connection: &C,
    token: &str,
) -> Result<Option<FoundLink>, DbErr> {
    let reservations = ShortLinkRepository::builder()
        .connection(connection)
        .build();
    match reservations.kind_of(token).await?.as_deref() {
        Some("c") => Ok(Some(FoundLink::ConsentHandOff)),
        Some("g") => Ok(GoalRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|goal| FoundLink::Goal {
                tenant_id: goal.tenant_id.to_string(),
                goal_id: goal.id.to_string(),
            })),
        Some("r") => Ok(PersonRequestRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|request| FoundLink::Request {
                tenant_id: request.tenant_id.to_string(),
                request_id: request.id.to_string(),
            })),
        Some("s") => Ok(SpaceRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|space| FoundLink::Space {
                tenant_id: space.tenant_id.to_string(),
            })),
        _ => Ok(None),
    }
}

pub fn short_link_address(web_base: &str, kind: LinkKind, token: &str) -> String {
    format!(
        "{}/{}/{token}",
        web_base.trim_end_matches('/'),
        kind.letter()
    )
}

/// Resolves a space token under the caller's current read access in their tenant.
pub async fn read_space_link(
    state: &LibraryState,
    caller: &Caller,
    token: &str,
) -> Result<SpaceLink, SpaceError> {
    if !valid_link_token(token) {
        return Err(SpaceAccessError::NotFound.into());
    }
    state
        .run_read(
            caller,
            "get_link",
            CallTarget::ShortLink(token),
            async |handle| {
                let space = SpaceRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_link_token(token)
                    .await?
                    .filter(|space| Some(space.tenant_id) == stored_id(&caller.tenant_id))
                    .ok_or(SpaceAccessError::NotFound)?;
                let listed =
                    read_directory_space(state, handle, caller, &space.id.to_string(), false)
                        .await?;
                let (namespace, space) = match listed {
                    ListedSpace::Member(space) => (
                        space.namespace.clone(),
                        LinkedSpace::Member(Box::new(space)),
                    ),
                    ListedSpace::Found(space)
                    | ListedSpace::Open(crate::OpenSpace {
                        identity: space, ..
                    }) => (
                        space_namespace(handle.transaction(), &caller.tenant_id).await?,
                        LinkedSpace::Found(space),
                    ),
                };
                Ok(SpaceLink { namespace, space })
            },
        )
        .await
}

/// A request's short link, or `None` where short links aren't released.
pub(crate) fn request_short_link(settings: &LibrarySettings, token: &str) -> Option<String> {
    settings
        .released
        .contains(SHORT_LINKS_SURFACE)
        .then(|| short_link_address(&settings.web_base, LinkKind::Request, token))
}

/// Resolves a request under the rules that read the request itself.
pub async fn read_request_link(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<RequestLink, PersonRequestError> {
    state
        .run_read(
            caller,
            "get_link",
            CallTarget::Object(TargetKind::Request, request_id),
            async |handle| {
                let (request, space) =
                    read_request_in_tenant((handle, state), caller, request_id).await?;
                Ok(RequestLink {
                    id: request.details.id,
                    key: request.details.key,
                    namespace: space_namespace(handle.transaction(), &caller.tenant_id)
                        .await
                        .map_err(anyhow::Error::new)?,
                    space,
                })
            },
        )
        .await
}

/// Resolves a goal by its ID under the rules that read the goal itself.
pub async fn read_goal_link(
    state: &LibraryState,
    caller: &Caller,
    goal_id: &str,
    version: Option<i64>,
) -> Result<GoalLink, GoalError> {
    let read = get_goal_by_id(state, caller, goal_id, version).await?;
    let space = read_space(state, caller, &read.goal.space.id.to_string())
        .await
        .map_err(|error| match error {
            SpaceError::Database(error) => GoalError::Database(error),
            SpaceError::Internal(error) => GoalError::Internal(error),
            SpaceError::Access(error) => GoalError::Access(error),
            SpaceError::Tenant(error) => GoalError::Tenant(error),
            SpaceError::Caller(error) => GoalError::Caller(error),
            _ => GoalError::NotFound,
        })?;
    Ok(GoalLink {
        goal: read.goal,
        namespace: space.namespace,
        space: SpaceIdentity::builder()
            .id(space.id)
            .slug(space.slug)
            .name(space.name)
            .state(space.state)
            .archived_by(space.archived_by)
            .archived_at(space.archived_at)
            .hold(space.hold)
            .build(),
    })
}

/// Resolves a short link token for a caller in their own tenant, checking `expected_kind`; hand-offs, mismatches and foreign links answer `NotFound`.
pub async fn resolve_short_link(
    state: &LibraryState,
    caller: &Caller,
    expected_kind: &str,
    token: &str,
    version: Option<i64>,
) -> Result<Value, LinkReadError> {
    if !valid_link_token(token) {
        return Err(LinkReadError::NotFound);
    }
    let found = state
        .run_server_read(async |handle| {
            find_link(handle.transaction(), token)
                .await
                .map_err(anyhow::Error::new)
        })
        .await?;
    let web = &state.settings().web_base;
    match found {
        Some(FoundLink::Goal { tenant_id, goal_id })
            if expected_kind == "g" && tenant_id == caller.tenant_id =>
        {
            resolve_goal_short_link(state, caller, &goal_id, version).await
        }
        Some(FoundLink::Space { tenant_id })
            if expected_kind == "s" && tenant_id == caller.tenant_id =>
        {
            let link = read_space_link(state, caller, token)
                .await
                .map_err(|error| link_read_error(error.code(), error.into()))?;
            Ok(space_link_json(web, token, link))
        }
        Some(FoundLink::Request {
            tenant_id,
            request_id,
        }) if expected_kind == "r" && tenant_id == caller.tenant_id => {
            let link = read_request_link(state, caller, &request_id)
                .await
                .map_err(|error| link_read_error(error.code(), error.into()))?;
            Ok(request_link_json(web, token, link))
        }
        _ => Err(LinkReadError::NotFound),
    }
}

async fn resolve_goal_short_link(
    state: &LibraryState,
    caller: &Caller,
    goal_id: &str,
    version: Option<i64>,
) -> Result<Value, LinkReadError> {
    let link = read_goal_link(state, caller, goal_id, version)
        .await
        .map_err(goal_link_error)?;
    let latest = match version {
        Some(requested) => {
            let current = get_goal_by_id(state, caller, goal_id, None)
                .await
                .map_err(goal_link_error)?;
            Some((requested, current.goal.terms.version))
        }
        None => None,
    };
    let web = &state.settings().web_base;
    let short_link = link.goal.short_link.clone();
    Ok(goal_link_value(web, Some(&short_link), link, latest))
}

/// Formats a resolved goal short link response.
pub fn goal_link_json(web_base: &str, token: &str, link: GoalLink) -> Value {
    let short_link = short_link_address(web_base, LinkKind::Goal, token);
    goal_link_value(web_base, Some(&short_link), link, None)
}

/// Formats a goal link result for either a short link or a web address.
pub fn goal_link_value(
    web_base: &str,
    short_link: Option<&str>,
    link: GoalLink,
    versions: Option<(i64, i64)>,
) -> Value {
    let address = encoded_record_url(
        web_base,
        &[&link.namespace.slug, &link.space.slug, "goals"],
        &[&link.goal.key],
    )
    .unwrap_or_else(|| {
        format!(
            "{}/goals/{}",
            space_address(web_base, &link.namespace.slug, &link.space.slug),
            link.goal.key
        )
    });
    let mut body = json!({
        "kind": "goal",
        "id": link.goal.id,
        "key": link.goal.key,
        "short_link": short_link,
        "address": address,
        "namespace": link.namespace,
        "space": {"id": link.space.id, "slug": link.space.slug, "name": link.space.name},
        "notice": null,
    });
    if let Some((requested, latest)) = versions {
        body["version"] = json!(requested);
        body["latest_version"] = json!(latest);
        if latest > requested {
            body["notice"] = json!(format!("A later version exists: version {latest}."));
        }
    }
    body
}

/// Maps a goal read error to `LinkReadError`, hiding every non-internal refusal.
pub fn goal_link_error(error: GoalError) -> LinkReadError {
    if matches!(error, GoalError::Database(_) | GoalError::Internal(_)) {
        LinkReadError::Internal(error.into())
    } else {
        LinkReadError::NotFound
    }
}

/// Formats a resolved space short link response.
pub fn space_link_json(web_base: &str, token: &str, link: SpaceLink) -> Value {
    let short_link = short_link_address(web_base, LinkKind::Space, token);
    space_link_value(web_base, Some(&short_link), &link.namespace, link.space)
}

/// Formats a space link result for either a short link or a web address.
pub fn space_link_value(
    web_base: &str,
    short_link: Option<&str>,
    namespace: &SpaceNamespace,
    linked: LinkedSpace,
) -> Value {
    let (id, slug, space) = match &linked {
        LinkedSpace::Member(space) => (
            &space.id,
            &space.slug,
            json!({
                "id": space.id,
                "slug": space.slug,
                "name": space.name,
                "state": space.state,
                "archived_by": space.archived_by,
                "archived_at": space.archived_at,
                "hold": space.hold,
            }),
        ),
        LinkedSpace::Found(space) => (&space.id, &space.slug, json!(space)),
    };
    json!({
        "kind": "space",
        "id": id,
        "short_link": short_link,
        "address": space_address(web_base, &namespace.slug, slug),
        "namespace": namespace,
        "space": space,
        "notice": null,
    })
}

/// Formats a resolved request short link response.
pub fn request_link_json(web_base: &str, token: &str, link: RequestLink) -> Value {
    let short_link = short_link_address(web_base, LinkKind::Request, token);
    request_link_value(web_base, Some(&short_link), link)
}

/// Formats a request link result for either a short link or a web address.
pub fn request_link_value(web_base: &str, short_link: Option<&str>, link: RequestLink) -> Value {
    let namespace = &link.namespace.slug;
    let address = match (&link.space, &link.key) {
        (Some(space), Some(key)) => {
            encoded_record_url(web_base, &[namespace, &space.slug, "requests"], &[key])
                .unwrap_or_else(|| {
                    format!(
                        "{}/requests/{key}",
                        space_address(web_base, namespace, &space.slug)
                    )
                })
        }
        _ => format!(
            "{}/{namespace}?request={}",
            web_base.trim_end_matches('/'),
            link.id
        ),
    };
    let space = link
        .space
        .map(|space| json!({"id": space.id, "slug": space.slug, "name": space.name}));
    json!({
        "kind": "request",
        "id": link.id,
        "key": link.key,
        "short_link": short_link,
        "address": address,
        "namespace": link.namespace,
        "space": space,
        "notice": null,
    })
}

fn link_read_error(code: &str, error: anyhow::Error) -> LinkReadError {
    if code == SERVER_INTERNAL.code {
        LinkReadError::Internal(error)
    } else {
        LinkReadError::NotFound
    }
}

impl LinkKind {
    const fn letter(self) -> &'static str {
        match self {
            Self::ConsentHandOff => "c",
            Self::Goal => "g",
            Self::Request => "r",
            Self::Space => "s",
        }
    }
}

const ALLOCATION_ATTEMPTS: usize = 4;
