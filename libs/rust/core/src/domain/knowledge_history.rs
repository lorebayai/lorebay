use std::collections::HashMap;

use super::{DecisionTarget, NotMe, NotMeRead, PersonRequestPerson, read_not_me_states};
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::entity::space_knowledge;
use crate::operation::OperationAccess;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository, KnowledgeVersionRow};
use crate::{CallTarget, Caller, LibraryState, OperationHandle, RequestAudience};

use super::key::{KeyKind, format_key};
use super::knowledge::{entry_in_space, entry_visible_to, named_entry};
use super::knowledge_provenance::{ProvenanceSource, read_audience, read_provenance};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::short_links::knowledge_version_not_kept_notice;
use super::space_access::{READ_ROLES, check_space};
use super::{
    KnowledgeEntry, KnowledgeError, KnowledgeProvenance, KnowledgeTarget, KnowledgeVersionKind,
    Page, PageOptions,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeVersion {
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
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeTakenBackVersion {
    pub version: i64,
    pub by: PersonRequestPerson,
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
                rows.truncate(options.page_size as usize);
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
                let not_me = history_not_me((handle, state), caller, entry.id, &rows).await?;
                Ok(Page {
                    items: named_versions(entry.id, (rows, provenance), audience, not_me)?,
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
                if let Some(kept) = kept {
                    return named_entry((state, caller), handle, entry, kept).await;
                }
                let target = KnowledgeTarget {
                    path: None,
                    key: Some(entry.id.to_string()),
                };
                let mut current = entry_in_space((state, caller), handle, &space, &target).await?;
                let latest = current.version.ok_or(KnowledgeError::NotFound)?;
                current.not_kept_notice = Some(knowledge_version_not_kept_notice(version, latest));
                Ok(current)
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
    KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build()
        .target(space, target, false)
        .await?
        .filter(|entry| entry_visible_to(entry, caller))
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
        request_id: row.person_request_id,
    }
}

fn named_version(
    (row, provenance): (KnowledgeVersionRow, KnowledgeProvenance),
    audience: RequestAudience,
    not_me: Option<NotMe>,
) -> Result<KnowledgeVersion, KnowledgeError> {
    // Whoever took a change back is the one who wrote the version that does.
    let taken_back = row
        .takes_back
        .zip(provenance.written_by.as_ref())
        .map(|(version, writer)| KnowledgeTakenBackVersion {
            version,
            by: writer.person.clone(),
        });
    Ok(KnowledgeVersion {
        rule: row.rule,
        version: row.version,
        kind: KnowledgeVersionKind::try_from(row.kind.as_str())?,
        taken_back,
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
    let pairs: Vec<_> = rows.iter().map(|row| (entry, row.version)).collect();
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
    read_not_me_states(
        handle.transaction(),
        super::stored::require_stored_id(&caller.tenant_id)?,
        reader,
        &targets,
        state.settings(),
    )
    .await
    .map_err(|error| anyhow::anyhow!(error).into())
}

fn named_versions(
    entry_id: Uuid,
    (rows, provenance): (Vec<KnowledgeVersionRow>, Vec<KnowledgeProvenance>),
    audience: RequestAudience,
    mut not_me: HashMap<DecisionTarget, NotMeRead>,
) -> Result<Vec<KnowledgeVersion>, KnowledgeError> {
    rows.into_iter()
        .zip(provenance)
        .map(|(row, provenance)| {
            let state = not_me.remove(&DecisionTarget::Knowledge {
                entry_id,
                version: row.version,
            });
            named_version(
                (row, provenance),
                audience,
                state.and_then(|state| {
                    if let NotMeRead::State(state) = state {
                        Some(state)
                    } else {
                        None
                    }
                }),
            )
        })
        .collect::<Result<_, _>>()
}
