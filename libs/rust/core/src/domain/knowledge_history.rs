use std::collections::HashMap;

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::entity::{space_knowledge, space_knowledge_version as version};
use crate::operation::OperationAccess;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository, KnowledgeVersionRow};
use crate::{CallTarget, Caller, LibraryState, OperationHandle, RequestAudience};

use super::key::{KeyKind, format_key};
use super::knowledge::{latest, named_entry, readable_entry, with_moved_notice};
use super::knowledge_input::derive_knowledge_title;
use super::knowledge_provenance::{ProvenanceSource, read_audience, read_provenance};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::short_links::knowledge_version_not_kept_notice;
use super::space_access::{READ_ROLES, check_space};
use super::{
    DecisionTarget, KnowledgeEntry, KnowledgeError, KnowledgeProvenance, KnowledgeTarget,
    KnowledgeVersionKind, NotMe, NotMeRead, Page, PageOptions, PersonRequestPerson,
    read_not_me_states_within,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeVersion {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erased: Option<KnowledgeErasedVersion>,
    pub rule: bool,
    pub version: i64,
    pub kind: KnowledgeVersionKind,
    pub provenance: KnowledgeProvenance,
    pub request_key: Option<String>,
    #[builder(default = None)]
    pub not_me: Option<NotMe>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken_back: Option<KnowledgeTakenBackVersion>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_path: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeErasedVersion {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<PersonRequestPerson>,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeTakenBackVersion {
    pub version: i64,
    pub by: PersonRequestPerson,
    pub line: String,
}

/// Agents list versions only for live, decided entries.
pub async fn list_knowledge_versions(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
    options: PageOptions,
) -> Result<Page<KnowledgeVersion>, KnowledgeError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "get_knowledge_history",
            CallTarget::Space(space),
            async |handle| {
                let space = history_space(handle, caller, space).await?;
                let audience = read_audience(state, handle, caller).await?;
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
                let page_len = rows.len().min(options.page_size as usize);
                rows.truncate(page_len);
                let changes = history_changes(handle, entry.id, &rows).await?;
                let next_cursor = rows
                    .last()
                    .filter(|_| has_more)
                    .map(|row| encode_keyset(&binding, SortKey::Integer(row.version), entry.id));
                let sources: Vec<_> = rows.iter().map(|row| row_source(entry.id, row)).collect();
                let provenance = read_provenance(
                    (state, handle),
                    caller,
                    (entry.space_id, audience),
                    &sources,
                )
                .await?;
                let erased = erased_versions(handle, caller, &rows).await?;
                let not_me = history_not_me((handle, state), caller, entry.id, &rows).await?;
                Ok(Page {
                    items: named_versions(
                        entry.id,
                        (rows, provenance, erased),
                        changes,
                        audience,
                        not_me,
                    )?,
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
                if version < 1 {
                    return Err(KnowledgeError::NotFound);
                }
                let entry = history_entry(handle, caller, &space, &target).await?;
                let kept = KnowledgeVersionRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .find_by_number(&entry.id.to_string(), version)
                    .await?;
                if let Some(kept) = kept.filter(|row| row.erased_at.is_none()) {
                    let past = (entry.latest_version != Some(kept.version)).then(|| {
                        (
                            kept.path.clone(),
                            shown_title(
                                &kept.path,
                                kept.display_name.as_deref(),
                                kept.content.as_deref(),
                            ),
                        )
                    });
                    let mut named = with_moved_notice(
                        named_entry((state, caller), handle, entry, kept).await?,
                        &target,
                    );
                    if let Some((path, name)) = past {
                        named.path = path;
                        named.name = name;
                    }
                    return Ok(named);
                }
                let kept = latest(handle.transaction(), &entry).await?;
                let latest_version = kept.version;
                let mut current = named_entry((state, caller), handle, entry, kept).await?;
                current.not_kept_notice =
                    Some(knowledge_version_not_kept_notice(version, latest_version));
                Ok(with_moved_notice(current, &target))
            },
        )
        .await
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
    let repository = KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build();
    readable_entry(&repository, &caller.tenant_id, space, target, caller)
        .await?
        .ok_or(KnowledgeError::NotFound)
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

fn row_source(knowledge_id: Uuid, row: &KnowledgeVersionRow) -> ProvenanceSource {
    ProvenanceSource {
        knowledge_id,
        version: row.version,
        applied_by: row.applied_by,
        created_at: row.created_at,
        takes_back: row.takes_back,
        restored_from: row.restored_from,
        deletion: row.kind == "deletion",
        request_id: row.person_request_id,
    }
}

struct VersionChange {
    previous_path: Option<String>,
    previous_name: Option<String>,
}

fn shown_title(path: &str, display_name: Option<&str>, content: Option<&str>) -> String {
    display_name
        .map(str::to_owned)
        .unwrap_or_else(|| derive_knowledge_title(path, content))
}

fn row_change(current: &KnowledgeVersionRow, previous: Option<&version::Model>) -> VersionChange {
    let Some(previous) = previous else {
        return VersionChange {
            previous_path: None,
            previous_name: None,
        };
    };
    let previous_path = (current.path_key != previous.path_key || current.path != previous.path)
        .then(|| previous.path.clone());
    let previous_shown = shown_title(
        &previous.path,
        previous.display_name.as_deref(),
        previous.content.as_deref(),
    );
    let current_shown = shown_title(
        &current.path,
        current.display_name.as_deref(),
        current.content.as_deref(),
    );
    let previous_name = (current.display_name != previous.display_name
        && current_shown != previous_shown)
        .then_some(previous_shown);
    VersionChange {
        previous_path,
        previous_name,
    }
}

async fn history_changes(
    handle: OperationHandle<'_>,
    entry: Uuid,
    rows: &[KnowledgeVersionRow],
) -> Result<Vec<VersionChange>, KnowledgeError> {
    let pairs = rows
        .iter()
        .map(|row| (entry, row.version))
        .collect::<Vec<_>>();
    let predecessors = KnowledgeVersionRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_pairs_with_predecessors(&pairs)
        .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let previous = predecessors
                .iter()
                .filter(|previous| previous.version < row.version && previous.erased_at.is_none())
                .max_by_key(|previous| previous.version);
            row_change(row, previous)
        })
        .collect())
}

fn named_version(
    (row, mut provenance): (KnowledgeVersionRow, KnowledgeProvenance),
    change: VersionChange,
    audience: RequestAudience,
    not_me: Option<NotMe>,
    erased: Option<KnowledgeErasedVersion>,
) -> Result<KnowledgeVersion, KnowledgeError> {
    let taken_back = provenance.taken_back.take();
    Ok(KnowledgeVersion {
        erased,
        rule: row.rule,
        version: row.version,
        kind: KnowledgeVersionKind::try_from(row.kind.as_str())?,
        taken_back,
        previous_path: change.previous_path,
        previous_name: change.previous_name,
        not_me,
        provenance,
        request_key: row
            .person_request_number
            .filter(|_| audience == RequestAudience::Direct)
            .map(|number| format_key(KeyKind::Request, number)),
    })
}

async fn history_not_me(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    entry: Uuid,
    rows: &[KnowledgeVersionRow],
) -> Result<HashMap<DecisionTarget, NotMeRead>, KnowledgeError> {
    if caller.is_agent() {
        return Ok(HashMap::new());
    }
    let reader = super::stored::require_stored_id(caller.person_id())?;
    let pairs: Vec<_> = rows
        .iter()
        .filter(|row| row.erased_at.is_none())
        .map(|row| (entry, row.version))
        .collect();
    let relays = crate::repository::RequestRelayRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_knowledge_pairs(&pairs)
        .await?;
    let targets: Vec<_> = relays
        .iter()
        .filter(|row| row.person_id == reader)
        .filter_map(|row| {
            Some(DecisionTarget::Knowledge {
                entry_id: row.knowledge_id?,
                version: row.version?,
            })
        })
        .collect();
    read_not_me_states_within(
        handle.transaction(),
        (
            super::stored::require_stored_id(&caller.tenant_id)?,
            reader,
            caller.token_space(),
        ),
        &targets,
        state.settings(),
    )
    .await
    .map_err(|error| anyhow::anyhow!(error).into())
}

fn named_versions(
    entry_id: Uuid,
    (rows, provenance, mut erased): (
        Vec<KnowledgeVersionRow>,
        Vec<KnowledgeProvenance>,
        HashMap<i64, KnowledgeErasedVersion>,
    ),
    changes: Vec<VersionChange>,
    audience: RequestAudience,
    mut not_me: HashMap<DecisionTarget, NotMeRead>,
) -> Result<Vec<KnowledgeVersion>, KnowledgeError> {
    rows.into_iter()
        .zip(provenance)
        .zip(changes)
        .map(|((row, provenance), change)| {
            let state = not_me.remove(&DecisionTarget::Knowledge {
                entry_id,
                version: row.version,
            });
            let erased = erased.remove(&row.version);
            named_version(
                (row, provenance),
                change,
                audience,
                state.and_then(|state| {
                    if let NotMeRead::State(state) = state {
                        Some(state.as_ref().clone())
                    } else {
                        None
                    }
                }),
                erased,
            )
        })
        .collect::<Result<_, _>>()
}

async fn erased_versions(
    handle: OperationHandle<'_>,
    caller: &Caller,
    rows: &[KnowledgeVersionRow],
) -> Result<HashMap<i64, KnowledgeErasedVersion>, KnowledgeError> {
    let ids = rows
        .iter()
        .filter_map(|row| row.erased_by.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let people =
        super::people::people_with_former(handle.transaction(), &caller.tenant_id, &ids).await?;
    Ok(rows
        .iter()
        .filter_map(|row| Some((row.version, row.erased_by?, row.erased_at?)))
        .map(|(number, id, at)| {
            let by = people
                .get(&id.to_string())
                .map(|(name, former)| PersonRequestPerson {
                    id: id.to_string(),
                    name: name.clone(),
                    former: *former,
                });
            (
                number,
                KnowledgeErasedVersion {
                    by,
                    at: super::stored::wire_time(at),
                },
            )
        })
        .collect())
}
