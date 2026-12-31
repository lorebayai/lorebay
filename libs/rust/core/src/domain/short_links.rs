use std::iter::once;

use chrono::DateTime;
use lorebay_http::SERVER_INTERNAL;
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, message};
use lorebay_types::encoded_record_url;
use sea_orm::{ConnectionTrait, DbErr};
use serde_json::{Value, json};
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::agent_file_stores::FileAt;
use super::agent_files::AgentFileError;
use super::goals::{Goal, GoalError, get_goal_by_id};
use super::id::{CROCKFORD_ALPHABET, LINK_TOKEN_LENGTH, encode_task_id, random_link_token};
use super::knowledge::{KnowledgeEntry, read_knowledge_entry_by_id};
use super::knowledge_error::KnowledgeError;
use super::person_requests::read_request_in_tenant;
use super::space_access::{READ_ROLES, check_space};
use super::space_files::{FileDetailBody, FileVersion, read_linked_file};
use super::spaces::{
    SpaceIdentity, read_directory_space, read_space, space_address, space_namespace,
};
use super::stored::stored_id;
use super::task_access::TaskAccessError;
use super::tasks::{TaskError, TaskRead, read_task_by_id};
use crate::caller_policy::space_of_target;
use crate::members::person_join_target;
use crate::messages;
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, GoalRepository, KnowledgeRepository, KnowledgeVersionRepository,
    PersonRequestRepository, ShortLinkRepository, SpaceRepository, TaskRepository,
};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, FoundSpace, LibrarySettings, LibraryState,
    ListedSpace, OperationHandle, PersonRequestError, SHORT_LINKS_SURFACE, Space, SpaceAccessError,
    SpaceError, SpaceNamespace, TargetKind, TenantKind, WriteOperation,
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
    File,
    Goal,
    Knowledge,
    Request,
    Space,
    StepUpHandOff,
    Suggestion,
    Task,
}

pub enum FoundLink {
    ConsentHandOff,
    File {
        tenant_id: String,
        space_id: String,
        id: String,
    },
    Goal {
        tenant_id: String,
        goal_id: String,
    },
    Knowledge {
        tenant_id: String,
        space_id: String,
        id: String,
    },
    Request {
        tenant_id: String,
        request_id: String,
    },
    Space {
        tenant_id: String,
    },
    StepUpHandOff,
    Suggestion {
        tenant_id: String,
        space_id: String,
        id: String,
        task_id: Option<String>,
        goal_id: Option<String>,
    },
    Task {
        tenant_id: String,
        space_id: String,
        /// The task's public task ID.
        id: String,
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
    tries: usize,
) -> Result<String, DbErr> {
    let reservations = ShortLinkRepository::builder()
        .connection(connection)
        .build();
    for _ in 0..tries {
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
        Some("u") => Ok(Some(FoundLink::StepUpHandOff)),
        Some(kind) => find_record_link(connection, kind, token).await,
        None => Ok(None),
    }
}

/// Resolves a file or Knowledge entry short link inside one tenant and space.
pub(crate) async fn find_space_item_link<C: ConnectionTrait>(
    connection: &C,
    (tenant_id, space_id): (&str, &str),
    expected_kind: &str,
    token: &str,
) -> Result<Option<FoundLink>, DbErr> {
    if !valid_link_token(token) {
        return Ok(None);
    }
    Ok(find_link(connection, token)
        .await?
        .filter(|link| match link {
            FoundLink::File {
                tenant_id: tenant,
                space_id: space,
                ..
            } => expected_kind == "f" && tenant == tenant_id && space == space_id,
            FoundLink::Knowledge {
                tenant_id: tenant,
                space_id: space,
                ..
            } => expected_kind == "k" && tenant == tenant_id && space == space_id,
            _ => false,
        }))
}

async fn find_record_link<C: ConnectionTrait>(
    connection: &C,
    kind: &str,
    token: &str,
) -> Result<Option<FoundLink>, DbErr> {
    match kind {
        "g" => Ok(GoalRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|goal| FoundLink::Goal {
                tenant_id: goal.tenant_id.to_string(),
                goal_id: goal.id.to_string(),
            })),
        "r" => Ok(PersonRequestRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|request| FoundLink::Request {
                tenant_id: request.tenant_id.to_string(),
                request_id: request.id.to_string(),
            })),
        "s" => Ok(SpaceRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|space| FoundLink::Space {
                tenant_id: space.tenant_id.to_string(),
            })),
        _ => find_item_link(connection, kind, token).await,
    }
}

async fn find_item_link<C: ConnectionTrait>(
    connection: &C,
    kind: &str,
    token: &str,
) -> Result<Option<FoundLink>, DbErr> {
    match kind {
        "n" => find_suggestion_link(connection, token).await,
        "f" => Ok(AgentFileRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|file| FoundLink::File {
                tenant_id: file.tenant_id.to_string(),
                space_id: file.space_id.to_string(),
                id: file.id.to_string(),
            })),
        "k" => Ok(KnowledgeRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|entry| FoundLink::Knowledge {
                tenant_id: entry.tenant_id.to_string(),
                space_id: entry.space_id.to_string(),
                id: entry.id.to_string(),
            })),
        "t" => Ok(TaskRepository::builder()
            .connection(connection)
            .build()
            .by_link_token(token)
            .await?
            .map(|task| FoundLink::Task {
                tenant_id: task.tenant_id.to_string(),
                space_id: task.space_id.to_string(),
                id: encode_task_id(task.random_id),
            })),
        _ => Ok(None),
    }
}

async fn find_suggestion_link<C: ConnectionTrait>(
    connection: &C,
    token: &str,
) -> Result<Option<FoundLink>, DbErr> {
    let Some(row) = crate::repository::MemberSuggestionRepository::builder()
        .connection(connection)
        .build()
        .by_link_token(token)
        .await?
    else {
        return Ok(None);
    };
    if let Some(task_id) = row.task_id {
        let task = TaskRepository::builder()
            .connection(connection)
            .build()
            .by_id(&task_id.to_string())
            .await?;
        return Ok(task.map(|task| FoundLink::Suggestion {
            tenant_id: row.tenant_id.to_string(),
            space_id: row.space_id.to_string(),
            id: row.id.to_string(),
            task_id: Some(encode_task_id(task.random_id)),
            goal_id: None,
        }));
    }
    if let Some(goal_id) = row.goal_id {
        let goal = GoalRepository::builder()
            .connection(connection)
            .build()
            .by_id(&goal_id.to_string())
            .await?;
        return Ok(goal.map(|goal| FoundLink::Suggestion {
            tenant_id: row.tenant_id.to_string(),
            space_id: row.space_id.to_string(),
            id: row.id.to_string(),
            task_id: None,
            goal_id: Some(goal.id.to_string()),
        }));
    }
    Ok(None)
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

/// The short link every answer carries; `None` where short links aren't released.
pub(crate) fn short_link(
    settings: &LibrarySettings,
    kind: LinkKind,
    token: &str,
) -> Option<String> {
    settings
        .released
        .contains(SHORT_LINKS_SURFACE)
        .then(|| short_link_address(&settings.web_base, kind, token))
}

/// A request's short link, or `None` where short links aren't released.
pub(crate) fn request_short_link(settings: &LibrarySettings, token: &str) -> Option<String> {
    short_link(settings, LinkKind::Request, token)
}

/// Resolves a task, file, or Knowledge entry short link under the object's own read rules.
pub async fn read_item_link(
    state: &LibraryState,
    reader: &Caller,
    found: &FoundLink,
    token: &str,
    version: Option<i64>,
) -> Result<Value, LinkReadError> {
    match found {
        FoundLink::Suggestion {
            space_id,
            id,
            task_id,
            goal_id,
            ..
        } => {
            read_suggestion_link(
                state,
                reader,
                token,
                (space_id, id, task_id.as_deref(), goal_id.as_deref()),
            )
            .await
        }
        FoundLink::Task { space_id, id, .. } => {
            read_task_link(state, reader, token, (space_id, id)).await
        }
        FoundLink::File { space_id, id, .. } => {
            read_file_link(state, reader, token, (space_id, id), version).await
        }
        FoundLink::Knowledge { space_id, id, .. } => {
            let entry = read_knowledge_entry_by_id(state, reader, id)
                .await
                .map_err(|error| link_read_error(error.code(), error.into()))?;
            if reader.is_agent() && entry.removed.is_some() {
                return Err(LinkReadError::NotFound);
            }
            knowledge_read_value(state, reader, (space_id, &entry), (token, version)).await
        }
        _ => Err(LinkReadError::NotFound),
    }
}

async fn read_item_space(
    state: &LibraryState,
    reader: &Caller,
    space_id: &str,
) -> Result<Space, LinkReadError> {
    read_space(state, reader, space_id)
        .await
        .map_err(|error| link_read_error(error.code(), error.into()))
}

/// Builds a resolved task link answer for either a short link or a web address.
pub fn task_link_value(
    web_base: &str,
    namespace: &SpaceNamespace,
    read: &TaskRead,
    short_link: Option<&str>,
) -> Value {
    let address = format!(
        "{}/tasks/{}",
        space_address(web_base, &namespace.slug, &read.space.slug),
        read.task.key
    );
    json!({
        "kind": "task",
        "task_id": read.task.task_id.expose(),
        "key": read.task.key,
        "short_link": short_link,
        "address": address,
        "namespace": namespace,
        "space": item_space_json(&read.space),
        "notice": null,
    })
}

/// Builds a resolved file link answer for either a short link or a web address.
pub fn file_link_value(
    web_base: &str,
    (namespace, space): (&SpaceNamespace, &SpaceIdentity),
    (file, task_key): (&super::AgentFile, Option<&str>),
    (versions, requested, not_kept): (&[FileVersion], Option<i64>, Option<u64>),
    short_link: Option<&str>,
) -> Result<Value, LinkReadError> {
    let prefix = [namespace.slug.as_str(), space.slug.as_str(), "files"];
    let address = file_address(
        web_base,
        &prefix,
        task_key,
        (file.file_name.as_deref(), file.key.as_str()),
    )
    .ok_or(LinkReadError::NotFound)?;
    let mut body = json!({
        "kind": "file",
        "id": file.id,
        "key": file.key,
        "short_link": short_link,
        "address": address,
        "namespace": namespace,
        "space": item_space_json(space),
        "notice": null,
    });
    if let Some(asked) = not_kept {
        let current = file.version.ok_or(LinkReadError::NotFound)?;
        body["version"] = json!(asked);
        body["latest_version"] = json!(current);
        body["notice"] = json!(
            message!(
                messages,
                "file-version-not-kept",
                asked = MessageValue::Text(asked.to_string()),
                current = MessageValue::Text(current.to_string()),
            )
            .english()
        );
    } else if let Some(requested) = requested {
        attach_file_version(&mut body, versions, requested);
    }
    Ok(body)
}

/// Checks whether a requested version still holds text or the entry's removal.
pub async fn knowledge_version_kept(
    state: &LibraryState,
    caller: &Caller,
    entry: &KnowledgeEntry,
    requested: Option<i64>,
) -> Result<bool, KnowledgeError> {
    let Some(requested) = requested else {
        return Ok(true);
    };
    if requested < 1 {
        return Ok(false);
    }
    let space = entry.space.as_ref().ok_or(KnowledgeError::NotFound)?;
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Space(&space.id),
            async |handle| {
                check_space(OperationAccess::Read(handle), caller, &space.id, READ_ROLES).await?;
                let row = KnowledgeVersionRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .find_by_number(&entry.id, requested)
                    .await?;
                Ok(row.is_some_and(|row| row.erased_at.is_none()))
            },
        )
        .await
}

pub(super) fn knowledge_version_not_kept_notice(requested: i64, current: i64) -> Message {
    message!(
        messages,
        "link-version-not-kept",
        requested = MessageValue::Count(requested),
        current = MessageValue::Count(current),
    )
}

/// Builds a resolved Knowledge entry link answer for either a short link or a web address.
pub fn knowledge_link_value(
    web_base: &str,
    namespace: &SpaceNamespace,
    entry: &KnowledgeEntry,
    (revision, kept): (Option<i64>, bool),
    short_link: Option<&str>,
) -> Result<Value, LinkReadError> {
    let space = entry.space.as_ref().ok_or(LinkReadError::NotFound)?;
    let path_parts: Vec<&str> = entry.path.split('/').collect();
    let address = encoded_record_url(
        web_base,
        &[&namespace.slug, &space.slug, "knowledge"],
        &path_parts,
    )
    .ok_or(LinkReadError::NotFound)?;
    let mut body = json!({
        "kind": "knowledge",
        "id": entry.id,
        "key": entry.key,
        "path": entry.path,
        "short_link": short_link,
        "address": address,
        "namespace": namespace,
        "space": item_space_json(space),
        "notice": null,
    });
    let mut notices = Vec::new();
    if let Some(moved) = &entry.moved_notice {
        notices.push(moved.english());
    }
    if let Some(requested) = revision {
        let latest = entry.version.ok_or(LinkReadError::NotFound)?;
        body["version"] = json!(requested);
        body["latest_version"] = json!(latest);
        if !kept {
            notices.push(knowledge_version_not_kept_notice(requested, latest).english());
            body["notice"] = json!(notices.join(" "));
            return Ok(body);
        }
        if entry.removed.is_none() && latest > requested {
            notices.push(format!("A later version exists: version {latest}."));
        }
    }
    if let Some(removal) = &entry.removed {
        let at = DateTime::from_timestamp_millis(removal.at)
            .ok_or_else(|| anyhow::anyhow!("Invalid removal timestamp"))?;
        notices = vec![
            message!(
                messages,
                "knowledge-removed-by",
                by = MessageValue::Text(removal.by.name.clone()),
                at = MessageValue::Time {
                    at,
                    zone: None,
                    style: TimeStyle::ShortDate,
                },
            )
            .english(),
        ];
    }
    if !notices.is_empty() {
        body["notice"] = json!(notices.join(" "));
    }
    Ok(body)
}

/// Builds the canonical web address of a file or link record.
pub fn file_address(
    web_base: &str,
    prefix: &[&str; 3],
    task_key: Option<&str>,
    (file_name, file_key): (Option<&str>, &str),
) -> Option<String> {
    if let (Some(task), Some(name)) = (task_key, file_name) {
        let segments: Vec<&str> = once(task).chain(name.split('/')).collect();
        if segments
            .iter()
            .all(|segment| !matches!(*segment, "" | "." | ".."))
        {
            return encoded_record_url(web_base, prefix, &segments);
        }
    }
    encoded_record_url(web_base, prefix, &[file_key])
}

/// Adds requested/latest version fields and a newer-version notice to a file link answer.
pub fn attach_file_version(body: &mut Value, versions: &[FileVersion], requested: i64) {
    let latest = versions
        .iter()
        .filter_map(|entry| match entry {
            FileVersion::Live { number, .. } => Some(*number),
            FileVersion::Erased(_) => None,
        })
        .max()
        .unwrap_or(requested as u64);
    body["version"] = json!(requested);
    body["latest_version"] = json!(latest);
    if latest > requested as u64 {
        body["notice"] = json!(format!("A later version exists: version {latest}."));
    }
}

fn item_space_json(space: &SpaceIdentity) -> Value {
    json!({"id": space.id, "slug": space.slug, "name": space.name})
}

/// Resolves a request under the rules that read the request itself.
pub async fn read_request_link(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<RequestLink, PersonRequestError> {
    let link = state
        .run_read(
            caller,
            "get_link",
            CallTarget::Object(TargetKind::Request, request_id),
            async |handle| {
                let (request, space) =
                    read_request_in_tenant((handle, state), caller, request_id).await?;
                if let Some(identity) = &space {
                    check_space(
                        OperationAccess::Read(handle),
                        caller,
                        &identity.id,
                        READ_ROLES,
                    )
                    .await?;
                }
                Ok::<_, PersonRequestError>(RequestLink {
                    id: request.details.id,
                    key: request.details.key,
                    namespace: space_namespace(handle.transaction(), &caller.tenant_id)
                        .await
                        .map_err(anyhow::Error::new)?,
                    space,
                })
            },
        )
        .await?;
    super::request_reads::present_request_link(state, caller, link).await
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
    match &found {
        Some(item @ FoundLink::File { tenant_id, .. })
            if expected_kind == "f" && tenant_id == &caller.tenant_id =>
        {
            read_item_link(state, caller, item, token, version).await
        }
        Some(FoundLink::Goal { tenant_id, goal_id })
            if expected_kind == "g" && tenant_id == &caller.tenant_id =>
        {
            resolve_goal_short_link(state, caller, goal_id, version).await
        }
        Some(item @ FoundLink::Knowledge { tenant_id, .. })
            if expected_kind == "k" && tenant_id == &caller.tenant_id =>
        {
            read_item_link(state, caller, item, token, version).await
        }
        Some(FoundLink::Space { tenant_id })
            if expected_kind == "s" && tenant_id == &caller.tenant_id =>
        {
            let link = read_space_link(state, caller, token)
                .await
                .map_err(|error| link_read_error(error.code(), error.into()))?;
            Ok(space_link_json(web, token, link))
        }
        Some(FoundLink::Request {
            tenant_id,
            request_id,
        }) if expected_kind == "r" && tenant_id == &caller.tenant_id => {
            let link = read_request_link(state, caller, request_id)
                .await
                .map_err(|error| link_read_error(error.code(), error.into()))?;
            Ok(request_link_json(web, token, link))
        }
        Some(item @ FoundLink::Suggestion { tenant_id, .. })
            if expected_kind == "n" && tenant_id == &caller.tenant_id =>
        {
            read_item_link(state, caller, item, token, version).await
        }
        Some(item @ FoundLink::Task { tenant_id, .. })
            if expected_kind == "t" && tenant_id == &caller.tenant_id =>
        {
            read_item_link(state, caller, item, token, version).await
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
    let address = format!(
        "{}/goals/{}",
        space_address(web_base, &link.namespace.slug, &link.space.slug),
        link.goal.key
    );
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
    let is_internal = match &error {
        GoalError::Database(_) | GoalError::Internal(_) => true,
        GoalError::Access(error) => error.code() == SERVER_INTERNAL.code,
        GoalError::Tenant(error) => error.code() == SERVER_INTERNAL.code,
        _ => false,
    };
    if is_internal {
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
        (Some(space), Some(key)) => format!(
            "{}/requests/{key}",
            space_address(web_base, namespace, &space.slug)
        ),
        (Some(space), None) => format!(
            "{}/requests/{}",
            space_address(web_base, namespace, &space.slug),
            link.id
        ),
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

enum ReadOutcome {
    Found(Value),
    NotFound,
    /// Missing space membership from an authorized read, carrying the space ID.
    NotMember(String),
}

/// Reads a record short link for a verified browser navigation expecting `expected`.
/// When a non-agent org member lacks membership in the record's Open space and may join it,
/// answers a `space` join offer carrying `expected`'s link address and `join_offer: true`.
pub async fn read_browser_link(
    state: &LibraryState,
    reader: &Caller,
    (found, token): (&FoundLink, &str),
    expected: LinkKind,
    version: Option<i64>,
) -> Result<Value, LinkReadError> {
    if !found.matches_kind(expected) || found.tenant_id() != Some(reader.tenant_id.as_str()) {
        return Err(LinkReadError::NotFound);
    }
    let outcome = match (expected, found) {
        (LinkKind::Goal, FoundLink::Goal { goal_id, .. }) => {
            read_goal_or_miss(state, reader, (goal_id, token), version).await?
        }
        (LinkKind::Request, FoundLink::Request { request_id, .. }) => {
            read_request_or_miss(state, reader, (request_id, token)).await?
        }
        (LinkKind::Task, FoundLink::Task { space_id, id, .. }) => {
            read_task_or_miss(state, reader, (space_id, id), token).await?
        }
        (LinkKind::File, FoundLink::File { space_id, id, .. }) => {
            read_file_or_miss(state, reader, (space_id, id), (token, version)).await?
        }
        (LinkKind::Knowledge, FoundLink::Knowledge { space_id, id, .. }) => {
            read_knowledge_or_miss(state, reader, (space_id, id), (token, version)).await?
        }
        _ => return Err(LinkReadError::NotFound),
    };
    match outcome {
        ReadOutcome::Found(value) => Ok(value),
        ReadOutcome::NotFound => Err(LinkReadError::NotFound),
        ReadOutcome::NotMember(space_id) => {
            read_link_join_offer(state, reader, (expected, token), &space_id)
                .await?
                .ok_or(LinkReadError::NotFound)
        }
    }
}

async fn goal_space_or_not_found(
    state: &LibraryState,
    reader: &Caller,
    goal_id: &str,
) -> Result<ReadOutcome, LinkReadError> {
    let target = CallTarget::Object(TargetKind::Goal, goal_id);
    let result: Result<ReadOutcome, GoalError> = state
        .run_read(reader, "get_goal", target, async |handle| {
            let space = GoalRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_id(goal_id)
                .await?
                .filter(|goal| goal.tenant_id.to_string() == reader.tenant_id)
                .map(|goal| goal.space_id.to_string());
            Ok(match space {
                Some(id) => ReadOutcome::NotMember(id),
                None => ReadOutcome::NotFound,
            })
        })
        .await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) => match goal_link_error(error) {
            LinkReadError::Internal(error) => Err(LinkReadError::Internal(error)),
            LinkReadError::NotFound => Ok(ReadOutcome::NotFound),
        },
    }
}

async fn read_goal_or_miss(
    state: &LibraryState,
    reader: &Caller,
    (goal_id, token): (&str, &str),
    version: Option<i64>,
) -> Result<ReadOutcome, LinkReadError> {
    let link = match read_goal_link(state, reader, goal_id, version).await {
        Ok(link) => link,
        Err(GoalError::Access(SpaceAccessError::NotFound)) => {
            return goal_space_or_not_found(state, reader, goal_id).await;
        }
        Err(error) => {
            return match goal_link_error(error) {
                LinkReadError::Internal(error) => Err(LinkReadError::Internal(error)),
                LinkReadError::NotFound => Ok(ReadOutcome::NotFound),
            };
        }
    };
    let latest = match version {
        Some(requested) => {
            let current = match get_goal_by_id(state, reader, goal_id, None).await {
                Ok(current) => current,
                Err(error) => {
                    return match goal_link_error(error) {
                        LinkReadError::Internal(error) => Err(LinkReadError::Internal(error)),
                        LinkReadError::NotFound => Ok(ReadOutcome::NotFound),
                    };
                }
            };
            Some((requested, current.goal.terms.version))
        }
        None => None,
    };
    let web = &state.settings().web_base;
    let short_link = short_link_address(web, LinkKind::Goal, token);
    Ok(ReadOutcome::Found(goal_link_value(
        web,
        Some(&short_link),
        link,
        latest,
    )))
}

async fn read_task_or_miss(
    state: &LibraryState,
    reader: &Caller,
    (space_id, id): (&str, &str),
    token: &str,
) -> Result<ReadOutcome, LinkReadError> {
    let read = match read_task_by_id(state, reader, id, None).await {
        Ok(read) => read,
        Err(TaskError::NotFound)
        | Err(TaskError::Access(
            TaskAccessError::NotFound | TaskAccessError::Space(SpaceAccessError::NotFound),
        )) => {
            return Ok(ReadOutcome::NotMember(space_id.to_owned()));
        }
        Err(error) if error.code() == SERVER_INTERNAL.code => {
            return Err(LinkReadError::Internal(error.into()));
        }
        Err(_) => return Ok(ReadOutcome::NotFound),
    };
    let space = read_item_space(state, reader, space_id).await?;
    let link = short_link(state.settings(), LinkKind::Task, token);
    Ok(ReadOutcome::Found(task_link_value(
        &state.settings().web_base,
        &space.namespace,
        &read,
        link.as_deref(),
    )))
}

async fn read_file_or_miss(
    state: &LibraryState,
    reader: &Caller,
    (space_id, id): (&str, &str),
    (token, version): (&str, Option<i64>),
) -> Result<ReadOutcome, LinkReadError> {
    let at = FileAt::builder().space(space_id).file(id).build();
    let (detail, not_kept) = match read_linked_file(state, reader, at, version).await {
        Ok((FileDetailBody::Live(detail), not_kept)) => (detail, not_kept),
        Ok(_) => return Ok(ReadOutcome::NotFound),
        Err(AgentFileError::NotFound)
        | Err(AgentFileError::Access(
            TaskAccessError::NotFound | TaskAccessError::Space(SpaceAccessError::NotFound),
        )) => {
            return if file_can_offer_join(state, reader, id).await? {
                Ok(ReadOutcome::NotMember(space_id.to_owned()))
            } else {
                Ok(ReadOutcome::NotFound)
            };
        }
        Err(error) if error.code() == SERVER_INTERNAL.code => {
            return Err(LinkReadError::Internal(error.into()));
        }
        Err(_) => return Ok(ReadOutcome::NotFound),
    };
    let space = read_item_space(state, reader, space_id).await?;
    let link = short_link(state.settings(), LinkKind::File, token);
    let task_key = detail.task.as_ref().map(|task| task.key.as_str());
    let value = file_link_value(
        &state.settings().web_base,
        (&space.namespace, &detail.space),
        (&detail.file.file, task_key),
        (&detail.versions, version, not_kept),
        link.as_deref(),
    )?;
    Ok(ReadOutcome::Found(value))
}

async fn file_can_offer_join(
    state: &LibraryState,
    reader: &Caller,
    id: &str,
) -> Result<bool, LinkReadError> {
    let (Some(tenant), Some(id)) = (stored_id(&reader.tenant_id), stored_id(id)) else {
        return Ok(false);
    };
    Ok(state
        .run_server_read(async |handle| {
            let files = AgentFileRepository::builder()
                .connection(handle.transaction())
                .build();
            let mut rows = files.in_tenant(tenant, &[id]).await?;
            let Some(file) = rows.pop() else {
                return Ok::<_, anyhow::Error>(false);
            };
            Ok(file.knowledge_id.is_none() || files.attachment_readable(&file, None).await?)
        })
        .await?)
}

async fn read_knowledge_or_miss(
    state: &LibraryState,
    reader: &Caller,
    (space_id, id): (&str, &str),
    (token, version): (&str, Option<i64>),
) -> Result<ReadOutcome, LinkReadError> {
    let entry = match read_knowledge_entry_by_id(state, reader, id).await {
        Ok(entry) if reader.is_agent() && entry.removed.is_some() => {
            return Ok(ReadOutcome::NotFound);
        }
        Ok(entry) => entry,
        Err(KnowledgeError::NotFound) | Err(KnowledgeError::Access(SpaceAccessError::NotFound)) => {
            return Ok(ReadOutcome::NotMember(space_id.to_owned()));
        }
        Err(error) if error.code() == SERVER_INTERNAL.code => {
            return Err(LinkReadError::Internal(error.into()));
        }
        Err(_) => return Ok(ReadOutcome::NotFound),
    };
    let value = knowledge_read_value(state, reader, (space_id, &entry), (token, version)).await?;
    Ok(ReadOutcome::Found(value))
}

async fn request_space_or_not_found(
    handle: OperationHandle<'_>,
    tenant_id: &str,
    request_id: &str,
) -> Result<ReadOutcome, PersonRequestError> {
    let space = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .space_of(tenant_id, request_id)
        .await?;
    Ok(match space {
        Some(id) => ReadOutcome::NotMember(id.to_string()),
        None => ReadOutcome::NotFound,
    })
}

async fn read_request_or_miss(
    state: &LibraryState,
    reader: &Caller,
    (request_id, token): (&str, &str),
) -> Result<ReadOutcome, LinkReadError> {
    let target = CallTarget::Object(TargetKind::Request, request_id);
    let result: Result<ReadOutcome, PersonRequestError> = state
        .run_read(reader, "get_link", target, async |handle| {
            let (request, space) = match read_request_in_tenant((handle, state), reader, request_id)
                .await
            {
                Ok(pair) => pair,
                Err(PersonRequestError::Access(SpaceAccessError::NotFound)) => {
                    return request_space_or_not_found(handle, &reader.tenant_id, request_id).await;
                }
                Err(PersonRequestError::NotFound | PersonRequestError::Caller(_)) => {
                    return Ok(ReadOutcome::NotFound);
                }
                Err(error) => return Err(error),
            };
            if let Some(identity) = &space {
                match check_space(
                    OperationAccess::Read(handle),
                    reader,
                    &identity.id,
                    READ_ROLES,
                )
                .await
                {
                    Ok(_) => {}
                    Err(SpaceAccessError::NotFound) => {
                        return Ok(ReadOutcome::NotMember(identity.id.clone()));
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            let namespace = space_namespace(handle.transaction(), &reader.tenant_id)
                .await
                .map_err(anyhow::Error::new)?;
            let link = RequestLink {
                id: request.details.id,
                key: request.details.key,
                namespace,
                space,
            };
            Ok(ReadOutcome::Found(request_link_json(
                &state.settings().web_base,
                token,
                link,
            )))
        })
        .await;
    match result {
        Ok(outcome) => Ok(outcome),
        Err(error) if error.code() == SERVER_INTERNAL.code => {
            Err(LinkReadError::Internal(error.into()))
        }
        Err(_) => Ok(ReadOutcome::NotFound),
    }
}

async fn read_link_join_offer(
    state: &LibraryState,
    reader: &Caller,
    (expected, token): (LinkKind, &str),
    space_id: &str,
) -> Result<Option<Value>, LinkReadError> {
    if reader.is_agent() || reader.tenant_kind != TenantKind::Org {
        return Ok(None);
    }
    let link = match read_joinable_space(state, reader, token, space_id).await {
        Ok(Some(link)) => link,
        Ok(None) => return Ok(None),
        Err(error) => return optional_link_error(error.code(), error.into()),
    };
    let web = &state.settings().web_base;
    let short_link = short_link_address(web, expected, token);
    let mut body = space_link_value(web, Some(&short_link), &link.namespace, link.space);
    body["join_offer"] = json!(true);
    Ok(Some(body))
}

async fn read_joinable_space(
    state: &LibraryState,
    reader: &Caller,
    token: &str,
    space_id: &str,
) -> Result<Option<SpaceLink>, SpaceError> {
    let target = CallTarget::Space(space_id);
    state
        .run_read(reader, "get_space", target, async |handle| {
            let link_call = CallContext {
                caller: reader,
                operation: CallOperation::Read("get_link"),
                target: CallTarget::ShortLink(token),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            };
            if state
                .allow_call(handle.transaction(), &link_call)
                .await?
                .is_err()
            {
                return Ok(None);
            }
            let ListedSpace::Open(open) =
                read_directory_space(state, handle, reader, space_id, true).await?
            else {
                return Ok(None);
            };
            if !state.sees_open_spaces(handle.transaction(), reader).await? {
                return Ok(None);
            }
            person_join_target(handle, reader, space_id).await?;
            let join_space = space_of_target(handle.transaction(), reader, target).await?;
            let join_call = CallContext {
                caller: reader,
                operation: CallOperation::Write(WriteOperation::JoinSpace),
                target,
                space: join_space.as_ref(),
                person_add: None,
                new_agent: false,
                host_kind: None,
            };
            if state
                .allow_call(handle.transaction(), &join_call)
                .await?
                .is_err()
            {
                return Ok(None);
            }
            let namespace = space_namespace(handle.transaction(), &reader.tenant_id).await?;
            Ok(Some(SpaceLink {
                namespace,
                space: LinkedSpace::Found(open.identity),
            }))
        })
        .await
}

fn optional_link_error<T>(code: &str, error: anyhow::Error) -> Result<Option<T>, LinkReadError> {
    if code == SERVER_INTERNAL.code {
        Err(LinkReadError::Internal(error))
    } else {
        Ok(None)
    }
}

impl FoundLink {
    pub fn matches_kind(&self, kind: LinkKind) -> bool {
        matches!(
            (self, kind),
            (Self::ConsentHandOff, LinkKind::ConsentHandOff)
                | (Self::File { .. }, LinkKind::File)
                | (Self::Goal { .. }, LinkKind::Goal)
                | (Self::Knowledge { .. }, LinkKind::Knowledge)
                | (Self::Request { .. }, LinkKind::Request)
                | (Self::Space { .. }, LinkKind::Space)
                | (Self::StepUpHandOff, LinkKind::StepUpHandOff)
                | (Self::Suggestion { .. }, LinkKind::Suggestion)
                | (Self::Task { .. }, LinkKind::Task)
        )
    }

    fn tenant_id(&self) -> Option<&str> {
        match self {
            Self::ConsentHandOff | Self::StepUpHandOff => None,
            Self::File { tenant_id, .. }
            | Self::Goal { tenant_id, .. }
            | Self::Knowledge { tenant_id, .. }
            | Self::Request { tenant_id, .. }
            | Self::Suggestion { tenant_id, .. }
            | Self::Space { tenant_id }
            | Self::Task { tenant_id, .. } => Some(tenant_id.as_str()),
        }
    }
}

impl LinkKind {
    pub fn from_letter(letter: &str) -> Option<Self> {
        match letter {
            "c" => Some(Self::ConsentHandOff),
            "f" => Some(Self::File),
            "g" => Some(Self::Goal),
            "k" => Some(Self::Knowledge),
            "r" => Some(Self::Request),
            "s" => Some(Self::Space),
            "n" => Some(Self::Suggestion),
            "u" => Some(Self::StepUpHandOff),
            "t" => Some(Self::Task),
            _ => None,
        }
    }

    const fn letter(self) -> &'static str {
        match self {
            Self::ConsentHandOff => "c",
            Self::File => "f",
            Self::Goal => "g",
            Self::Knowledge => "k",
            Self::Request => "r",
            Self::Space => "s",
            Self::Suggestion => "n",
            Self::StepUpHandOff => "u",
            Self::Task => "t",
        }
    }
}

async fn read_file_link(
    state: &LibraryState,
    reader: &Caller,
    token: &str,
    (space_id, id): (&str, &str),
    version: Option<i64>,
) -> Result<Value, LinkReadError> {
    let at = FileAt::builder().space(space_id).file(id).build();
    let (detail, not_kept) = read_linked_file(state, reader, at, version)
        .await
        .map_err(|error| link_read_error(error.code(), error.into()))?;
    let FileDetailBody::Live(detail) = detail else {
        return Err(LinkReadError::NotFound);
    };
    let space = read_item_space(state, reader, space_id).await?;
    let link = short_link(state.settings(), LinkKind::File, token);
    let task_key = detail.task.as_ref().map(|task| task.key.as_str());
    file_link_value(
        &state.settings().web_base,
        (&space.namespace, &detail.space),
        (&detail.file.file, task_key),
        (&detail.versions, version, not_kept),
        link.as_deref(),
    )
}

async fn knowledge_read_value(
    state: &LibraryState,
    reader: &Caller,
    (space_id, entry): (&str, &KnowledgeEntry),
    (token, version): (&str, Option<i64>),
) -> Result<Value, LinkReadError> {
    let kept = knowledge_version_kept(state, reader, entry, version)
        .await
        .map_err(|error| link_read_error(error.code(), error.into()))?;
    let space = read_item_space(state, reader, space_id).await?;
    let link = short_link(state.settings(), LinkKind::Knowledge, token);
    knowledge_link_value(
        &state.settings().web_base,
        &space.namespace,
        entry,
        (version, kept),
        link.as_deref(),
    )
}

async fn read_suggestion_link(
    state: &LibraryState,
    reader: &Caller,
    token: &str,
    (space_id, id, task_id, goal_id): (&str, &str, Option<&str>, Option<&str>),
) -> Result<Value, LinkReadError> {
    if let Some(task_id) = task_id {
        let read = read_task_by_id(state, reader, task_id, None)
            .await
            .map_err(|error| link_read_error(error.code(), error.into()))?;
        let suggestion = read
            .suggestions
            .iter()
            .filter_map(super::RequestRead::full)
            .find(|row| row.id == id)
            .ok_or(LinkReadError::NotFound)?;
        let space = read_item_space(state, reader, space_id).await?;
        let address = format!(
            "{}/tasks/{}#{}",
            space_address(
                &state.settings().web_base,
                &space.namespace.slug,
                &read.space.slug
            ),
            read.task.key,
            suggestion.key
        );
        return Ok(
            json!({ "kind": "suggestion", "id": suggestion.id, "key": suggestion.key, "short_link": short_link(state.settings(), LinkKind::Suggestion, token), "namespace": space.namespace, "space": item_space_json(&read.space), "target": { "kind": "task", "task_id": read.task.task_id.expose(), "key": read.task.key }, "address": address, "notice": null }),
        );
    }
    if let Some(goal_id) = goal_id {
        let read = get_goal_by_id(state, reader, goal_id, None)
            .await
            .map_err(goal_link_error)?;
        let suggestion = read
            .suggestions
            .iter()
            .filter_map(super::RequestRead::full)
            .find(|row| row.id == id)
            .ok_or(LinkReadError::NotFound)?;
        let space = read_item_space(state, reader, space_id).await?;
        let address = format!(
            "{}/goals/{}#{}",
            space_address(
                &state.settings().web_base,
                &space.namespace.slug,
                &read.goal.space.slug
            ),
            read.goal.key,
            suggestion.key
        );
        return Ok(
            json!({ "kind": "suggestion", "id": suggestion.id, "key": suggestion.key, "short_link": short_link(state.settings(), LinkKind::Suggestion, token), "namespace": space.namespace, "space": {"id": space.id, "slug": space.slug, "name": space.name}, "target": { "kind": "goal", "goal_id": read.goal.id, "key": read.goal.key }, "address": address, "notice": null }),
        );
    }
    Err(LinkReadError::NotFound)
}

async fn read_task_link(
    state: &LibraryState,
    reader: &Caller,
    token: &str,
    (space_id, id): (&str, &str),
) -> Result<Value, LinkReadError> {
    let read = read_task_by_id(state, reader, id, None)
        .await
        .map_err(|error| link_read_error(error.code(), error.into()))?;
    let space = read_item_space(state, reader, space_id).await?;
    let link = short_link(state.settings(), LinkKind::Task, token);
    Ok(task_link_value(
        &state.settings().web_base,
        &space.namespace,
        &read,
        link.as_deref(),
    ))
}
