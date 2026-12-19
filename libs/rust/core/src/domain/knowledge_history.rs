use std::collections::HashMap;

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::domain::stored::wire_time;
use crate::entity::space_knowledge;
use crate::operation::OperationAccess;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository, KnowledgeVersionRow};
use crate::{CallTarget, Caller, CallerError, LibraryState, OperationHandle, RequestAudience};

use super::key::{KeyKind, format_key};
use super::knowledge::{entry_visible_to, named_entry};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::person_request_list::own_party_approval_mark;
use super::space_access::{READ_ROLES, check_space};
use super::{
    KnowledgeEntry, KnowledgeError, KnowledgeTarget, KnowledgeVersionKind, Page, PageOptions,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeVersion {
    pub rule: bool,
    pub version: i64,
    pub kind: KnowledgeVersionKind,
    pub applied_by: String,
    pub applied_at: i64,
    pub request_key: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_mark: Option<String>,
}

/// Agents list versions only for live, decided entries.
pub async fn list_knowledge_versions(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
    options: PageOptions,
) -> Result<Page<KnowledgeVersion>, KnowledgeError> {
    options.validate()?;
    state
        .run_read(
            caller,
            "get_knowledge_history",
            CallTarget::Space(space),
            async |handle| {
                let space = history_space(handle, caller, space).await?;
                let audience = history_audience(state, handle, caller).await?;
                let entry = history_entry(handle, caller, &space, &target).await?;
                let binding = cursor_binding(
                    format!("knowledge-versions:{}", sha256_hex(&entry.id.to_string())),
                    1,
                    caller,
                );
                let before = cursor_number(&options, &binding)?;
                let mut rows = KnowledgeVersionRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .list(&entry.id.to_string(), before, options.page_size + 1)
                    .await?;
                let has_more = rows.len() > options.page_size as usize;
                rows.truncate(options.page_size as usize);
                let next_cursor = rows
                    .last()
                    .filter(|_| has_more)
                    .map(|row| encode_keyset(&binding, SortKey::Integer(row.version), entry.id));
                let names = person_names(
                    &caller.tenant_id,
                    handle,
                    rows.iter().map(|row| row.applied_by.to_string()).collect(),
                )
                .await?;
                Ok(Page {
                    items: rows
                        .into_iter()
                        .map(|row| named_version(row, &names, audience))
                        .collect::<Result<_, _>>()?,
                    next_cursor,
                })
            },
        )
        .await
}

/// Past-version content is available only to people with read access to the space.
pub async fn read_knowledge_version(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
    version: i64,
) -> Result<KnowledgeEntry, KnowledgeError> {
    state
        .run_read(
            caller,
            "get_knowledge_history",
            CallTarget::Space(space),
            async |handle| {
                let space = history_space(handle, caller, space).await?;
                caller.person()?;
                let entry = history_entry(handle, caller, &space, &target).await?;
                let version = KnowledgeVersionRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .find_by_number(&entry.id.to_string(), version)
                    .await?
                    .ok_or(KnowledgeError::VersionNotFound)?;
                named_entry(&caller.tenant_id, handle, entry, version).await
            },
        )
        .await
}

async fn history_audience(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
) -> Result<RequestAudience, KnowledgeError> {
    if !caller.is_agent() {
        return Ok(RequestAudience::Direct);
    }
    state
        .request_audience(handle.transaction(), caller)
        .await
        .map_err(|error| match error.downcast::<CallerError>() {
            Ok(error) => error.into(),
            Err(error) => error.into(),
        })
}

async fn history_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
) -> Result<String, KnowledgeError> {
    let access = OperationAccess::Read(handle);
    let space = check_space(access, caller, space, READ_ROLES).await?;
    Ok(space.space.id.to_string())
}

async fn history_entry(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<space_knowledge::Model, KnowledgeError> {
    KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build()
        .target(space, target, false)
        .await?
        .filter(|entry| entry_visible_to(entry, caller))
        .ok_or(KnowledgeError::NotFound)
}

async fn person_names(
    tenant: &str,
    handle: OperationHandle<'_>,
    mut people: Vec<String>,
) -> Result<HashMap<String, String>, KnowledgeError> {
    people.sort();
    people.dedup();
    Ok(people_names(handle.transaction(), tenant, &people).await?)
}

fn cursor_number(
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<i64>, KnowledgeError> {
    let Some(position) = decode_keyset(
        binding,
        options.cursor.as_deref(),
        KnowledgeError::InvalidCursor,
    )?
    else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Integer(number) if number > 0 => Ok(Some(number)),
        _ => Err(KnowledgeError::InvalidCursor),
    }
}

fn named_version(
    row: KnowledgeVersionRow,
    names: &HashMap<String, String>,
    audience: RequestAudience,
) -> Result<KnowledgeVersion, KnowledgeError> {
    let applied_by = person_name(names, &row.applied_by.to_string())?;
    let approval_mark = (row.person_request_requested_by == Some(row.applied_by)).then(|| {
        own_party_approval_mark(&applied_by, row.person_request_requester_agent_id.is_some())
    });
    Ok(KnowledgeVersion {
        rule: row.rule,
        version: row.version,
        kind: KnowledgeVersionKind::try_from(row.kind.as_str())?,
        applied_by,
        applied_at: wire_time(row.created_at),
        request_key: row
            .person_request_number
            .filter(|_| audience == RequestAudience::Direct)
            .map(|number| format_key(KeyKind::Request, number)),
        approval_mark,
    })
}

fn person_name(names: &HashMap<String, String>, person: &str) -> Result<String, KnowledgeError> {
    names
        .get(person)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Person name is missing").into())
}
