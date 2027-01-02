use futures_util::FutureExt;
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

use lorebay_messages::{Message, Value, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set, SqlErr};
use serde::{Serialize, Serializer};
use typed_builder::TypedBuilder;

use super::pins::remove_entry_pins;
use crate::repository::PinLockRepository;

use super::id::primary_key;
use super::key::{KeyKind, format_key};
use super::knowledge_files::{
    KnowledgeEntryFile, publish_entry_files, read_entry_files, remove_entry_files,
    resolve_kept_files, stored_file_ids,
};
use super::knowledge_flags::{FlagInputs, KnowledgeFlag, derive_entry_flags};
use super::knowledge_input::{
    check_knowledge_length, derive_knowledge_display_name, stored_derived_display_name,
};
use super::knowledge_links::{LinkContext, count_entry_broken_links, read_entry_backlinks};
use super::knowledge_marks::{
    can_mark_entry, group_marks_by_entry, load_mark_summaries, overdue_review_date,
};
use super::knowledge_provenance::{
    ProvenanceSource, VersionParty, read_audience, read_provenance, version_parties,
};
use super::knowledge_reads::{AgentReadsSummary, load_agent_reads};
use super::knowledge_rebase::{
    EntrySnapshot, check_edit_version, rebase_open_proposals, stale_open_proposals,
};
use super::live::{ReadRecord, readable_records_by_policy};
use super::person_requests::submit_in_space;
use super::request_decide::live_database_now;
use super::short_links::{LinkKind, reserve_link_token};
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, check_space};
use super::time::now_millis;
use super::{
    DisplayNameChange, KnowledgeChanges, KnowledgeError, KnowledgeInputError, KnowledgeProvenance,
    KnowledgeTarget, NewKnowledgeEntry, PersonRequestContent, PersonRequestPerson,
    SubmittedPersonRequest, VersionedKnowledgeTarget,
};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{
    space, space_knowledge as entry, space_knowledge_mark as mark,
    space_knowledge_version as version,
};
use crate::events::{EventKind, KNOWLEDGE_MOVED};
use crate::messages;
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{
    AgentFileRepository, KnowledgeMarkRepository, KnowledgeProposalRepository, KnowledgeRepository,
    KnowledgeVersionRepository, MemberRepository, PersonRequestRepository, RequestHoldRepository,
    SpaceRepository, TaskRepository, TenantRepository, folded_entry_name,
};
use crate::{
    CallOperation, CallTarget, Caller, CallerPolicy, LibraryState, OperationHandle, TargetKind,
    TextSanitizer, TextSettings, Write, WriteOperation, fold_letters,
};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KnowledgeVersionKind {
    Content,
    Deletion,
}

/// Who removed an entry and when.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeRemoval {
    pub by: PersonRequestPerson,
    /// When the entry was removed, in milliseconds since the epoch.
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeEntry {
    #[builder(default = None)]
    pub space: Option<super::SpaceIdentity>,
    pub rule: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_notice: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "serialize_notice")]
    pub not_kept_notice: Option<Message>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "serialize_notice")]
    pub moved_notice: Option<Message>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "serialize_notice")]
    pub effect: Option<Message>,
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub path: String,
    pub name: String,
    pub version: Option<i64>,
    pub kind: Option<KnowledgeVersionKind>,
    pub state: KnowledgeEntryState,
    pub summary: Option<String>,
    pub content: Option<String>,
    #[builder(default = Vec::new())]
    pub files: Vec<KnowledgeEntryFile>,
    /// None for a proposed entry, which has no version in force.
    pub provenance: Option<KnowledgeProvenance>,
    /// None while the entry is in the tree.
    pub removed: Option<KnowledgeRemoval>,
    /// IDs of other readable entries in this space linking to the version in force.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_from: Option<Vec<Uuid>>,
    /// Everyone-visible health flags, populated only when a person reads the version in force.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flags: Option<Vec<KnowledgeFlag>>,
    /// ISO review date (YYYY-MM-DD), populated only when a person reads the version in force.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_date: Option<String>,
    /// Whether the calling person may mark the version in force up to date.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_mark: Option<bool>,
    /// Agent reads over the configured window, populated only when a person reads the version in force.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_reads: Option<AgentReadsSummary>,
}

#[derive(Clone, Debug)]
pub struct KnowledgeEntryWrite {
    pub entry: KnowledgeEntry,
    pub removed: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeEntryState {
    ChangeWaiting,
    InForce,
    Proposed,
    Removed,
}

#[derive(Clone, Debug)]
pub enum KnowledgeWriteOutcome<T> {
    Direct(T),
    Proposed(Box<SubmittedPersonRequest>),
}

impl TryFrom<&str> for KnowledgeVersionKind {
    type Error = anyhow::Error;

    fn try_from(kind: &str) -> Result<Self, Self::Error> {
        match kind {
            "content" => Ok(Self::Content),
            "deletion" => Ok(Self::Deletion),
            _ => Err(anyhow::anyhow!("Invalid Knowledge version kind")),
        }
    }
}

pub async fn create_knowledge_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: NewKnowledgeEntry,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntryWrite>, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::CreateKnowledgeEntry,
            CallTarget::Space(space),
        )
        .await??;
    let (space_id, role, ()) = knowledge_write_space_with_lock(
        write,
        caller,
        space,
        SpaceWriteLock::Share,
        async |_, _, _| Ok(()),
    )
    .await?;
    if role == SpaceRole::Contributor {
        return submit_in_space(
            write,
            caller,
            WriteOperation::CreateKnowledgeEntry,
            &space_id,
            PersonRequestContent::Create {
                entry: input,
                rationale: None,
            },
        )
        .boxed()
        .await
        .map(|submitted| KnowledgeWriteOutcome::Proposed(Box::new(submitted)));
    }
    create_direct_entry(write, caller, &space_id, input)
        .boxed()
        .await
        .map(KnowledgeWriteOutcome::Direct)
}

pub async fn change_knowledge_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: VersionedKnowledgeTarget,
    mut changes: KnowledgeChanges,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntryWrite>, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::ChangeKnowledgeEntry,
            CallTarget::Space(space),
        )
        .await??;
    let (space_id, role, entry) =
        lock_changed_entry(write, caller, space, &target.target, &changes)
            .boxed()
            .await?;
    prepare_entry_changes(write.transaction(), &entry, target.version, &mut changes).await?;
    if role == SpaceRole::Contributor {
        return submit_in_space(
            write,
            caller,
            WriteOperation::ChangeKnowledgeEntry,
            &space_id,
            PersonRequestContent::Change {
                target: locked_target(&entry, target.version)?,
                changes,
                rationale: None,
            },
        )
        .boxed()
        .await
        .map(|submitted| KnowledgeWriteOutcome::Proposed(Box::new(submitted)));
    }
    change_direct_entry(write, caller, entry, target.version, changes)
        .boxed()
        .await
}

async fn change_direct_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    version: i64,
    changes: KnowledgeChanges,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntryWrite>, KnowledgeError> {
    check_edit_version(write, &entry, version, &changes)
        .boxed()
        .await?;
    let before = EntrySnapshot::read(write.transaction(), &entry).await?;
    let mut sanitizer = TextSanitizer::new();
    let changes = clean_changes(
        changes,
        &mut sanitizer,
        &entry.path,
        Some((Some(&before), &write.state().settings().core.texts)),
    )?;
    let result = apply_direct_change(
        write,
        caller,
        DirectChange::builder()
            .operation(WriteOperation::ChangeKnowledgeEntry)
            .entry(entry)
            .changes(changes)
            .copy(None)
            .build(),
    )
    .boxed()
    .await?;
    Ok(KnowledgeWriteOutcome::Direct(KnowledgeEntryWrite {
        entry: result,
        removed: sanitizer.into_removals(),
    }))
}

pub(super) async fn prepare_entry_changes(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    version: i64,
    changes: &mut KnowledgeChanges,
) -> Result<(), KnowledgeError> {
    if changes.path.is_some() {
        return Err(KnowledgeInputError::PathChange.into());
    }
    if changes.rule.is_some() {
        return Err(KnowledgeInputError::NotAccepted("rule").into());
    }
    if changes.files.keep.is_some() {
        check_version(entry, version)?;
    }
    resolve_kept_files(tx, entry, changes).await
}

pub async fn delete_knowledge_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: VersionedKnowledgeTarget,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntry>, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::DeleteKnowledgeEntry,
            CallTarget::Space(space),
        )
        .await??;
    let (space_id, role, entry) = knowledge_write_space_with_lock(
        write,
        caller,
        space,
        SpaceWriteLock::SharePins,
        async |transaction, id, role| {
            // A Contributor only proposes the deletion, which settles no batch here.
            if role == SpaceRole::Contributor {
                return locked_entry(transaction, id, &target.target).await;
            }
            lock_swept_entry(transaction, id, &target.target, BatchTasks::Lock).await
        },
    )
    .await?;
    let entry = require_live_entry(write, caller, entry).await?;
    if role == SpaceRole::Contributor {
        return submit_in_space(
            write,
            caller,
            WriteOperation::DeleteKnowledgeEntry,
            &space_id,
            PersonRequestContent::Delete {
                target: locked_target(&entry, target.version)?,
                rationale: None,
            },
        )
        .boxed()
        .await
        .map(|submitted| KnowledgeWriteOutcome::Proposed(Box::new(submitted)));
    }
    check_version(&entry, target.version)?;
    delete_direct_entry(write, caller, entry)
        .boxed()
        .await
        .map(KnowledgeWriteOutcome::Direct)
}

pub async fn read_knowledge_entry(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
) -> Result<KnowledgeEntry, KnowledgeError> {
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Space(space),
            async |handle| entry_in_space((state, caller), handle, space, &target).await,
        )
        .await
}

/// Reads an entry by its ID alone, as `read_knowledge_entry` would; one in no space the caller can read is `NotFound`.
pub async fn read_knowledge_entry_by_id(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
) -> Result<KnowledgeEntry, KnowledgeError> {
    read_by_id_mode(state, caller, entry_id, EntryReadMode::Enriched).await
}

#[derive(Clone, Copy)]
enum EntryReadMode {
    Enriched,
    Plain,
    PlainWithReviewDate,
}

/// Reads an entry by its ID without person-only health enrichment, matching write responses on replay.
pub async fn read_knowledge_entry_plain_by_id(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
) -> Result<KnowledgeEntry, KnowledgeError> {
    read_by_id_mode(state, caller, entry_id, EntryReadMode::Plain).await
}

/// Reads an entry by its ID with its current stored review date for review-date write replay.
pub async fn read_knowledge_entry_review_date_by_id(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
) -> Result<KnowledgeEntry, KnowledgeError> {
    read_by_id_mode(state, caller, entry_id, EntryReadMode::PlainWithReviewDate).await
}

async fn read_by_id_mode(
    state: &LibraryState,
    caller: &Caller,
    entry_id: &str,
    mode: EntryReadMode,
) -> Result<KnowledgeEntry, KnowledgeError> {
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Object(TargetKind::KnowledgeEntry, entry_id),
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let repository = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let space = if caller.is_agent() {
                    repository
                        .space_of_published(&caller.tenant_id, entry_id)
                        .await?
                } else {
                    repository
                        .space_of(&caller.tenant_id, entry_id, false)
                        .await?
                }
                .ok_or(KnowledgeError::NotFound)?;
                let target = KnowledgeTarget {
                    path: None,
                    key: Some(entry_id.to_owned()),
                };
                entry_in_space_mode((state, caller), handle, &space.to_string(), &target, mode)
                    .await
                    .map_err(unknown_entry)
            },
        )
        .await
}

pub async fn roll_back_knowledge_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: VersionedKnowledgeTarget,
    version: i64,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntry>, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RollBackKnowledgeEntry,
            CallTarget::Space(space),
        )
        .await??;
    let lock = knowledge_content_lock(write, caller, space, &target.target).await?;
    let (space_id, role, entry) = knowledge_write_space_with_lock(
        write,
        caller,
        space,
        lock,
        async |transaction, space_id, _| {
            rollback_entry(transaction, space_id, &target.target).await
        },
    )
    .await?;
    require_rules_lock(write, &entry, lock)?;
    check_version(&entry, target.version)?;
    let changes = rollback_changes(write.transaction(), entry.id, version).await?;
    if role == SpaceRole::Contributor {
        return submit_in_space(
            write,
            caller,
            WriteOperation::RollBackKnowledgeEntry,
            &space_id,
            PersonRequestContent::Change {
                target: locked_target(&entry, target.version)?,
                changes,
                rationale: None,
            },
        )
        .await
        .map(|submitted| KnowledgeWriteOutcome::Proposed(Box::new(submitted)));
    }
    let change = DirectChange::builder()
        .operation(WriteOperation::RollBackKnowledgeEntry)
        .entry(entry)
        .changes(changes)
        .copy(Some(VersionCopy::RestoredFrom(version)))
        .build();
    apply_direct_change(write, caller, change)
        .await
        .map(KnowledgeWriteOutcome::Direct)
}

async fn rollback_changes(
    transaction: &DatabaseTransaction,
    entry_id: Uuid,
    version: i64,
) -> Result<KnowledgeChanges, KnowledgeError> {
    let source = KnowledgeVersionRepository::builder()
        .connection(transaction)
        .build()
        .find_by_number(&entry_id.to_string(), version)
        .await?
        .filter(|source| source.kind == "content" && source.erased_at.is_none())
        .ok_or(KnowledgeInputError::RollbackVersion)?;
    Ok(KnowledgeChanges::new(
        None,
        super::DisplayNameChange::Keep,
        source.summary,
        source.content,
        None,
    )?)
}

async fn rollback_entry(
    transaction: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<entry::Model, KnowledgeError> {
    KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .target(space, target, true)
        .await?
        .filter(|entry| entry.latest_version.is_some())
        .ok_or(KnowledgeError::NotFound)
}

pub async fn move_knowledge_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: VersionedKnowledgeTarget,
    to: String,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntry>, KnowledgeError> {
    super::knowledge_input::validate_new_knowledge_path(&to)?;
    write
        .begin_operation(
            caller,
            WriteOperation::ChangeKnowledgeEntry,
            CallTarget::Space(space),
        )
        .await??;
    let (space, role, entry) =
        knowledge_write_entry(write, caller, space, &target.target, SpaceWriteLock::Share).await?;
    let path_limit = write.state().settings().core.texts.knowledge_path;
    check_knowledge_length("path", &to, None, path_limit)?;
    if role == SpaceRole::Contributor {
        return propose_move(
            write,
            caller,
            (&space, &entry.id.to_string()),
            locked_target(&entry, target.version)?,
            to,
        )
        .await;
    }
    if entry.latest_version != Some(target.version) {
        let changes =
            KnowledgeChanges::new(Some(to.clone()), DisplayNameChange::Keep, None, None, None)?;
        check_edit_version(write, &entry, target.version, &changes).await?;
    }
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_for_entry_locked(entry.id)
        .await?;
    let id_str = entry.id.to_string();
    ensure_path_available(write.transaction(), &space, &to, Some(&id_str)).await?;
    apply_direct_move(write, caller, entry, to)
        .await
        .map(KnowledgeWriteOutcome::Direct)
}

async fn apply_direct_move(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    to: String,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let count = if entry.path != to {
        let context = LinkContext {
            tenant_id: entry.tenant_id,
            space_id: entry.space_id,
            web_base: Url::parse(&write.state().settings().web_base).ok(),
        };
        read_entry_backlinks(
            (write.state(), write.transaction(), caller),
            &context,
            entry.id,
        )
        .await?
        .len()
    } else {
        0
    };
    let current = latest(write.transaction(), &entry).await?;
    let changes = KnowledgeChanges::new(
        Some(to),
        DisplayNameChange::Keep,
        current.summary,
        current.content,
        None,
    )?;
    let change = DirectChange::builder()
        .operation(WriteOperation::ChangeKnowledgeEntry)
        .entry(entry)
        .changes(changes)
        .copy(None)
        .build();
    let mut result = apply_direct_change(write, caller, change).await?;
    if count > 0 {
        result.effect = Some(message!(
            messages,
            "knowledge-move-effect",
            count = Value::Count(i64::try_from(count).map_err(anyhow::Error::from)?)
        ));
    }
    Ok(result)
}

pub async fn resolve_knowledge_target_id(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    operation: impl Into<CallOperation>,
    target: &KnowledgeTarget,
) -> Result<Option<Uuid>, KnowledgeError> {
    let id = resolve_target_id(
        (state, caller),
        (space, operation.into(), target),
        TargetScope::Current,
    )
    .await?;
    lorebay_http::record_write_target_if_unset(id);
    Ok(id)
}

pub async fn resolve_readable_knowledge_target_id(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    operation: impl Into<CallOperation>,
    target: &KnowledgeTarget,
) -> Result<Option<Uuid>, KnowledgeError> {
    resolve_target_id(
        (state, caller),
        (space, operation.into(), target),
        TargetScope::Readable,
    )
    .await
}

#[derive(Clone, Copy)]
enum TargetScope {
    Current,
    Readable,
}

async fn resolve_target_id(
    (state, caller): (&LibraryState, &Caller),
    (space, operation, target): (&str, CallOperation, &KnowledgeTarget),
    scope: TargetScope,
) -> Result<Option<Uuid>, KnowledgeError> {
    state
        .run_read(
            caller,
            operation,
            CallTarget::Space(space),
            async |handle| {
                let space =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let space_id = space.space.id.to_string();
                let repository = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build();
                if matches!(scope, TargetScope::Readable) {
                    return Ok(readable_entry(
                        &repository,
                        &caller.tenant_id,
                        &space_id,
                        target,
                        caller,
                    )
                    .await?
                    .map(|entry| entry.id));
                }
                if matches!(
                    operation,
                    CallOperation::Write(WriteOperation::NotMeKnowledge)
                ) {
                    return Ok(repository
                        .target(&space_id, target, false)
                        .await?
                        .filter(|entry| entry.latest_version.is_some())
                        .map(|entry| entry.id));
                }
                visible_entry(&repository, &space_id, target, caller).await
            },
        )
        .await
}

pub(super) async fn named_entries_bulk(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space_id: Uuid,
    items: Vec<(entry::Model, version::Model)>,
) -> Result<Vec<KnowledgeEntry>, KnowledgeError> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let tx = handle.transaction();
    let space = super::space_identity(handle, &space_id.to_string()).await?;
    let audience = read_audience(state, handle, caller).await?;
    let now = live_database_now(tx).await?;
    let open_counts = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .open_entry_counts(space_id, None, now)
        .await?;
    let sources: Vec<ProvenanceSource> = items
        .iter()
        .map(|(_, version)| ProvenanceSource::from(version))
        .collect();
    let provenances =
        read_provenance((state, handle), caller, (space_id, audience), &sources).await?;
    let mut files = read_entry_files(
        tx,
        state.settings(),
        items[0].0.tenant_id,
        &items
            .iter()
            .map(|(entry, version)| (entry, version))
            .collect::<Vec<_>>(),
    )
    .await?;
    items
        .into_iter()
        .enumerate()
        .map(|(index, (entry, version))| {
            let provenance = provenances.get(index);
            let attached = files.remove(&entry.id).unwrap_or_default();
            let entry_state = projected_entry_state(
                &entry,
                &version,
                open_counts.get(&entry.id).copied().unwrap_or(0),
            );
            let mut named = assemble_named_entry(
                state,
                &space,
                entry_state,
                (entry, version),
                (provenance.cloned(), provenance),
            )?;
            named.files = attached;
            Ok(named)
        })
        .collect()
}

fn assemble_named_entry(
    state: &LibraryState,
    space: &super::SpaceIdentity,
    entry_state: KnowledgeEntryState,
    (entry, version): (entry::Model, version::Model),
    (provenance, removal_prov): (Option<KnowledgeProvenance>, Option<&KnowledgeProvenance>),
) -> Result<KnowledgeEntry, KnowledgeError> {
    let kind = KnowledgeVersionKind::try_from(version.kind.as_str())?;
    let rule_notice = rule_notice_for(&space.name, &entry, &version, kind);
    let removed = entry
        .deleted_at
        .and(removal_prov.or(provenance.as_ref()))
        .and_then(removal_from_provenance);
    Ok(KnowledgeEntry {
        space: Some(space.clone()),
        rule: effective_rule(&entry, &version),
        rule_notice,
        not_kept_notice: None,
        moved_notice: None,
        effect: None,
        id: entry.id.to_string(),
        key: format_key(KeyKind::Knowledge, entry.number),
        short_link: entry
            .deleted_at
            .is_none()
            .then(|| {
                super::short_links::short_link(
                    state.settings(),
                    LinkKind::Knowledge,
                    &entry.link_token,
                )
            })
            .flatten(),
        state: entry_state,
        name: resolved_display_name(&entry),
        path: entry.path,
        version: Some(version.version),
        kind: Some(kind),
        summary: version.summary,
        content: version.content,
        files: Vec::new(),
        provenance,
        removed,
        linked_from: None,
        flags: None,
        review_date: None,
        can_mark: None,
        agent_reads: None,
    })
}

pub(super) async fn named_entry(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    entry: entry::Model,
    version: version::Model,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let space = super::space_identity(handle, &entry.space_id.to_string()).await?;
    let audience = read_audience(state, handle, caller).await?;
    let mut sources = vec![ProvenanceSource::from(&version)];
    if entry.deleted_at.is_some() && entry.latest_version != Some(version.version) {
        let removal = latest(handle.transaction(), &entry).await?;
        sources.push(ProvenanceSource::from(&removal));
    }
    let mut provenances = read_provenance(
        (state, handle),
        caller,
        (entry.space_id, audience),
        &sources,
    )
    .await?
    .into_iter();
    let provenance = provenances.next();
    let removal_provenance = provenances.next();
    let files = read_entry_files(
        handle.transaction(),
        state.settings(),
        entry.tenant_id,
        &[(&entry, &version)],
    )
    .await?
    .remove(&entry.id)
    .unwrap_or_default();
    let entry_state = entry_state(handle.transaction(), &entry, &version).await?;
    let mut named = assemble_named_entry(
        state,
        &space,
        entry_state,
        (entry, version),
        (provenance, removal_provenance.as_ref()),
    )?;
    named.files = files;
    Ok(named)
}

pub(super) fn redact_removed_for_agent(caller: &Caller, entry: &mut KnowledgeEntry) {
    if entry.state == KnowledgeEntryState::Removed && caller.is_agent() {
        entry.summary = None;
        entry.content = None;
        entry.provenance = None;
    }
}

fn rule_notice_for(
    space_name: &str,
    entry: &entry::Model,
    version: &version::Model,
    kind: KnowledgeVersionKind,
) -> Option<String> {
    (version.rule
        && matches!(kind, KnowledgeVersionKind::Content)
        && entry.rule
        && entry.deleted_at.is_none()
        && entry.latest_version == Some(version.version))
    .then(|| format!("Agents read this in full at the start of every session in {space_name}."))
}

fn removal_from_provenance(provenance: &KnowledgeProvenance) -> Option<KnowledgeRemoval> {
    let by = provenance
        .removed_by
        .clone()
        .or_else(|| provenance.approved_by.clone())
        .or_else(|| {
            provenance
                .written_by
                .as_ref()
                .map(|writer| writer.person.clone())
        })?;
    Some(KnowledgeRemoval {
        by,
        at: provenance.at,
    })
}

async fn entry_state(
    transaction: &DatabaseTransaction,
    entry: &entry::Model,
    version: &version::Model,
) -> Result<KnowledgeEntryState, KnowledgeError> {
    let count = if entry.deleted_at.is_none() && entry.latest_version == Some(version.version) {
        open_proposal_count(transaction, entry.space_id, entry.id).await?
    } else {
        0
    };
    Ok(projected_entry_state(entry, version, count))
}

fn projected_entry_state(
    entry: &entry::Model,
    version: &version::Model,
    open_proposals: u64,
) -> KnowledgeEntryState {
    if entry.deleted_at.is_some() {
        KnowledgeEntryState::Removed
    } else if entry.latest_version == Some(version.version) && open_proposals > 0 {
        KnowledgeEntryState::ChangeWaiting
    } else {
        KnowledgeEntryState::InForce
    }
}

async fn open_proposal_count(
    transaction: &DatabaseTransaction,
    space_id: Uuid,
    entry_id: Uuid,
) -> Result<u64, KnowledgeError> {
    let now = live_database_now(transaction).await?;
    let counts = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .open_entry_counts(space_id, Some(entry_id), now)
        .await?;
    Ok(counts.get(&entry_id).copied().unwrap_or(0))
}

pub(super) async fn ensure_path_available(
    transaction: &DatabaseTransaction,
    space: &str,
    path: &str,
    own_id: Option<&str>,
) -> Result<(), KnowledgeError> {
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(space)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let holders = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .path_conflicts(space, &path.to_lowercase())
        .await?;
    if let Some(holder) = holders
        .into_iter()
        .find(|holder| Some(holder.id.to_string().as_str()) != own_id)
    {
        if (holder.latest_version.is_none() || holder.deleted_at.is_some())
            && let Some((request_key, request_id)) =
                waiting_create_request(transaction, holder.id).await?
        {
            return Err(KnowledgeError::NameTakenByProposal {
                request_key,
                request_id,
            });
        }
        return Err(KnowledgeError::NameTaken {
            deleted: holder.latest_version.is_some() && holder.deleted_at.is_some(),
        });
    }
    Ok(())
}

async fn waiting_create_request(
    transaction: &DatabaseTransaction,
    entry_id: Uuid,
) -> Result<Option<(String, String)>, KnowledgeError> {
    let Some(parent_id) = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .pending_create_parent_id_for_entry(entry_id)
        .await?
    else {
        return Ok(None);
    };
    let parent = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&[parent_id])
        .await?
        .into_iter()
        .next();
    Ok(parent.and_then(|row| {
        let key = format_key(KeyKind::Request, row.number?);
        Some((key, row.id.to_string()))
    }))
}

pub(super) async fn insert_entry(
    (transaction, tries): (&DatabaseTransaction, usize),
    (tenant_id, space_id): (Uuid, &str),
    path: &str,
    (display_name, derived_display_name): (Option<String>, Option<String>),
    (latest_version, hidden): (Option<i64>, bool),
) -> Result<entry::Model, KnowledgeError> {
    let link_token = reserve_link_token(transaction, LinkKind::Knowledge, tries).await?;
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(space_id, space::Column::NextKnowledgeNumber)
        .await?;
    let now = now_millis()?;
    let name_folded = folded_entry_name(path, display_name.as_deref());
    let deleted_at = hidden.then(|| stored_time(now)).transpose()?;
    let model = entry::Model {
        name_folded,
        text_folded: None,
        id: primary_key(),
        tenant_id,
        space_id: require_stored_id(space_id)?,
        number,
        link_token,
        path: path.to_owned(),
        display_name,
        derived_display_name,
        path_key: Some(path.to_lowercase()),
        latest_version,
        review_date: None,
        review_date_version: None,
        review_date_id: None,
        rule: false,
        deleted_at,
        created_at: stored_time(now)?,
        updated_at: stored_time(now)?,
    };
    let inserted = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .insert(model.clone().into_active_model())
        .await?;
    if inserted == 0 {
        ensure_path_available(transaction, space_id, path, None).await?;
        return Err(KnowledgeError::NameTaken { deleted: false });
    }
    Ok(model)
}

#[derive(Clone, Copy, Debug)]
pub(super) enum VersionCopy {
    RestoredFrom(i64),
    TakesBack(i64, Option<i64>),
}

impl VersionCopy {
    fn columns(self) -> (Option<i64>, Option<i64>) {
        match self {
            Self::TakesBack(version, previous) => (Some(version), previous),
            Self::RestoredFrom(version) => (None, Some(version)),
        }
    }
}

pub(super) async fn apply_changes(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    entry: entry::Model,
    mut changes: KnowledgeChanges,
    (person_request_id, copy, before_content, rules_limit): (
        Option<&str>,
        Option<VersionCopy>,
        Option<&str>,
        u64,
    ),
) -> Result<entry::Model, KnowledgeError> {
    let target_rule = changes.rule.unwrap_or(entry.rule);
    let content = changed_content(transaction, &entry, &mut changes).await?;
    if let Some((_, body)) = &content {
        super::knowledge_rules::check_rules_limit(
            transaction,
            &entry,
            target_rule,
            body,
            rules_limit,
        )
        .await?;
    }
    let next_derived =
        next_derived_display_name(&entry, &changes, content.as_ref(), before_content);
    let mut model = entry.into_active_model();
    set_change_fields(&mut model, changes, next_derived);
    if content.is_some() {
        model.latest_version = Set(Some(
            next_version(transaction, *model.id.as_ref())
                .boxed()
                .await?,
        ));
        model.deleted_at = Set(None);
    }
    model.updated_at = Set(stored_time(now_millis()?)?);
    let entry = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await
        .map_err(|error| {
            if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) {
                KnowledgeError::NameTaken { deleted: false }
            } else {
                error.into()
            }
        })?;
    if let Some(content) = content {
        append_version(
            transaction,
            caller,
            &entry,
            Some(content),
            (person_request_id, copy),
        )
        .boxed()
        .await?;
    }
    Ok(entry)
}

fn set_change_fields(
    model: &mut entry::ActiveModel,
    changes: KnowledgeChanges,
    next_derived: Option<Option<String>>,
) {
    if let Some(rule) = changes.rule {
        model.rule = Set(rule);
    }
    if let Some(path) = changes.path {
        model.path_key = Set(Some(path.to_lowercase()));
        model.path = Set(path);
    }
    match changes.display_name {
        super::DisplayNameChange::Keep => {}
        super::DisplayNameChange::Clear => model.display_name = Set(None),
        super::DisplayNameChange::Set(name) => model.display_name = Set(Some(name)),
    }
    if let Some(derived) = next_derived {
        model.derived_display_name = Set(derived);
    }
}

pub(super) async fn append_version(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    entry: &entry::Model,
    content: Option<(String, String)>,
    (person_request_id, copy): (Option<&str>, Option<VersionCopy>),
) -> Result<version::Model, KnowledgeError> {
    let text_folded = content
        .as_ref()
        .map(|(summary, content)| fold_letters(&format!("{summary}\n{content}")));
    KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .set_text_folded(entry.id, text_folded)
        .await?;
    let (kind, summary, content) = match content {
        Some((summary, content)) => ("content", Some(summary), Some(content)),
        None => ("deletion", None, None),
    };
    let (takes_back, restored_from) = copy.map_or((None, None), VersionCopy::columns);
    let files = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .live_knowledge_file_ids(entry.tenant_id, entry.id)
        .await?;
    Ok(KnowledgeVersionRepository::builder()
        .connection(transaction)
        .build()
        .insert(version::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(entry.tenant_id),
            knowledge_id: Set(entry.id),
            version: Set(entry
                .latest_version
                .ok_or_else(|| anyhow::anyhow!("Knowledge has no effective version"))?),
            kind: Set(kind.to_owned()),
            path: Set(entry.path.clone()),
            path_key: Set(entry.path.to_lowercase()),
            display_name: Set(entry.display_name.clone()),
            takes_back: Set(takes_back),
            restored_from: Set(restored_from),
            rule: Set(entry.rule),
            content: Set(content),
            summary: Set(summary),
            file_ids: Set(stored_file_ids(&files)),
            applied_by: Set(require_stored_id(&caller.person_id)?),
            person_request_id: Set(person_request_id
                .map(str::to_owned)
                .as_deref()
                .map(require_stored_id)
                .transpose()?),
            created_at: Set(entry.updated_at),
            erased_by: Set(None),
            erased_at: Set(None),
        })
        .await?)
}

pub(super) fn check_version(entry: &entry::Model, version: i64) -> Result<(), KnowledgeError> {
    if entry.latest_version != Some(version) {
        return Err(KnowledgeError::VersionChanged {
            current_version: entry.latest_version.ok_or(KnowledgeError::NotFound)?,
        });
    }
    Ok(())
}

pub(super) async fn next_version(
    transaction: &DatabaseTransaction,
    entry: Uuid,
) -> Result<i64, KnowledgeError> {
    KnowledgeVersionRepository::builder()
        .connection(transaction)
        .build()
        .highest_number(entry)
        .await?
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Knowledge version exhausted").into())
}

async fn create_direct_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    space_id: &str,
    input: NewKnowledgeEntry,
) -> Result<KnowledgeEntryWrite, KnowledgeError> {
    let mut sanitizer = TextSanitizer::new();
    let mut path = input.path;
    sanitizer.clean(&mut path, "the entry's path");
    let input = NewKnowledgeEntry { path, ..input };
    let location = input.path.clone();
    let input = clean_new_entry(
        input,
        &mut sanitizer,
        &location,
        &write.state().settings().core.texts,
    )?;
    ensure_path_available(write.transaction(), space_id, &input.path, None).await?;
    let derived = stored_derived_display_name(
        &input.path,
        input.display_name.as_deref(),
        Some(&input.content),
    );
    let entry = insert_entry(
        (
            write.transaction(),
            write.state().settings().core.short_link_tries,
        ),
        (require_stored_id(&caller.tenant_id)?, space_id),
        &input.path,
        (input.display_name, derived),
        (Some(1), false),
    )
    .await?;
    let result = finish_direct_create(write, caller, entry, input.summary, input.content).await?;
    Ok(KnowledgeEntryWrite {
        entry: result,
        removed: sanitizer.into_removals(),
    })
}

pub(super) async fn finish_direct_create(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    summary: String,
    content: String,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let version = append_version(
        write.transaction(),
        caller,
        &entry,
        Some((summary, content)),
        (None, None),
    )
    .await?;
    let mut refs = object_refs("knowledge", entry.id, Some(entry.space_id));
    refs.version = Some(version.version);
    let version_id = version.id;
    let result = named_entry((write.state(), caller), write.handle(), entry, version).await?;
    write.record_metadata(
        WriteOperation::CreateKnowledgeEntry,
        &caller.tenant_id,
        vec![refs],
        [("version_id".into(), serde_json::json!(version_id))].into(),
    );
    Ok(result)
}

async fn delete_direct_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let now = now_millis()?;
    let mut model = entry.into_active_model();
    model.latest_version = Set(Some(
        next_version(write.transaction(), *model.id.as_ref()).await?,
    ));
    model.deleted_at = Set(Some(stored_time(now)?));
    model.updated_at = Set(stored_time(now)?);
    let entry = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    remove_entry_pins(write.transaction(), &entry).await?;
    let version = append_version(write.transaction(), caller, &entry, None, (None, None)).await?;
    stale_open_proposals(
        write,
        caller,
        WriteOperation::DeleteKnowledgeEntry,
        (&entry, super::knowledge_rebase::ProposalEnd::Stale),
        None,
    )
    .await?;
    let mut refs = object_refs("knowledge", entry.id, Some(entry.space_id));
    refs.version = Some(version.version);
    let version_id = version.id;
    let result = named_entry((write.state(), caller), write.handle(), entry, version).await?;
    write.record_metadata(
        WriteOperation::DeleteKnowledgeEntry,
        &caller.tenant_id,
        vec![refs],
        [("version_id".into(), serde_json::json!(version_id))].into(),
    );
    Ok(result)
}

pub(super) fn locked_target(
    entry: &entry::Model,
    version: i64,
) -> Result<VersionedKnowledgeTarget, KnowledgeError> {
    Ok(VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry.id.to_string()))?,
        version,
    )?)
}

async fn propose_move(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, entry_id): (&str, &str),
    target: VersionedKnowledgeTarget,
    to: String,
) -> Result<KnowledgeWriteOutcome<KnowledgeEntry>, KnowledgeError> {
    let changes =
        KnowledgeChanges::new(Some(to.clone()), DisplayNameChange::Keep, None, None, None)?;
    let submitted = submit_in_space(
        write,
        caller,
        WriteOperation::ChangeKnowledgeEntry,
        space,
        PersonRequestContent::Change {
            target,
            changes,
            rationale: None,
        },
    )
    .await?;
    ensure_path_available(write.transaction(), space, &to, Some(entry_id)).await?;
    Ok(KnowledgeWriteOutcome::Proposed(Box::new(submitted)))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct DirectChange {
    operation: WriteOperation,
    entry: entry::Model,
    changes: KnowledgeChanges,
    copy: Option<VersionCopy>,
}

pub(super) async fn apply_direct_change(
    write: &mut Write<'_>,
    caller: &Caller,
    change: DirectChange,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let DirectChange {
        operation,
        entry,
        changes,
        copy,
    } = change;
    let before = EntrySnapshot::read(write.transaction(), &entry).await?;
    remove_entry_files(write, caller, &entry, &changes.files.remove).await?;
    publish_entry_files(write, &entry, &changes.files.attach).await?;
    let entry = apply_changes(
        write.transaction(),
        caller,
        entry,
        changes,
        (
            None,
            copy,
            before.content.as_deref(),
            write.state().settings().core.texts.rules as u64,
        ),
    )
    .boxed()
    .await?;
    rebase_open_proposals(write, caller, operation, (&entry, &before), None)
        .boxed()
        .await?;
    let version = latest(write.transaction(), &entry).await?;
    let kind = (operation == WriteOperation::ChangeKnowledgeEntry && before.path != entry.path)
        .then_some(KNOWLEDGE_MOVED);
    record_entry_version(write, caller, operation, (&entry, &version), kind);
    named_entry((write.state(), caller), write.handle(), entry, version)
        .boxed()
        .await
}

pub(super) fn record_entry_version(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    (entry, version): (&entry::Model, &version::Model),
    kind: Option<EventKind>,
) {
    let mut refs = object_refs("knowledge", entry.id, Some(entry.space_id));
    refs.version = Some(version.version);
    let metadata = [("version_id".into(), serde_json::json!(version.id))].into();
    if let Some(kind) = kind {
        write.record_kind_metadata(operation, kind, &caller.tenant_id, (vec![refs], metadata));
    } else {
        write.record_metadata(operation, &caller.tenant_id, vec![refs], metadata);
    }
}

/// Whether the write still has to lock the tasks of the batches a held Not me would reopen.
#[derive(Clone, Copy, Debug)]
pub(super) enum BatchTasks {
    Erase,
    Held,
    Lock,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum SpaceWriteLock {
    Exclusive,
    ExclusivePins,
    Share,
    SharePins,
}

pub(super) async fn lock_changed_entry(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
    changes: &KnowledgeChanges,
) -> Result<(String, SpaceRole, entry::Model), KnowledgeError> {
    let lock = if changes.content.is_some() {
        knowledge_content_lock(write, caller, space, target).await?
    } else {
        SpaceWriteLock::Share
    };
    let (space_id, role, entry) = knowledge_write_entry(write, caller, space, target, lock).await?;
    if changes.content.is_some() {
        require_rules_lock(write, &entry, lock)?;
    }
    Ok((space_id, role, entry))
}

fn require_rules_lock(
    write: &Write<'_>,
    entry: &entry::Model,
    lock: SpaceWriteLock,
) -> Result<(), KnowledgeError> {
    if entry.rule && !matches!(lock, SpaceWriteLock::Exclusive) {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok(())
}

async fn knowledge_content_lock(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<SpaceWriteLock, KnowledgeError> {
    write.check_tenant(&caller.tenant_id)?;
    let space = match super::space_access::tenant_space(write.transaction(), caller, space).await {
        Ok((space, _)) => space,
        Err(SpaceAccessError::NotFound) => return Ok(SpaceWriteLock::Share),
        Err(error) => return Err(error.into()),
    };
    let entry = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .target(&space.id.to_string(), target, false)
        .await?;
    Ok(if entry.is_some_and(|entry| entry.rule) {
        SpaceWriteLock::Exclusive
    } else {
        SpaceWriteLock::Share
    })
}

pub(super) async fn knowledge_write_entry(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
    lock: SpaceWriteLock,
) -> Result<(String, SpaceRole, entry::Model), KnowledgeError> {
    let (space_id, role, entry) =
        knowledge_write_space_with_lock(write, caller, space, lock, async |transaction, id, _| {
            locked_entry(transaction, id, target).await
        })
        .await?;
    lorebay_http::record_write_target_if_unset(Some(entry.id));
    let entry = require_live_entry(write, caller, entry).await?;
    Ok((space_id, role, entry))
}

pub(super) async fn knowledge_write_space_with_lock<T>(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    lock: SpaceWriteLock,
    read: impl AsyncFnOnce(&DatabaseTransaction, &str, SpaceRole) -> Result<T, KnowledgeError>,
) -> Result<(String, SpaceRole, T), KnowledgeError> {
    let (space, id, role) = lock_knowledge_space(write, caller, space, lock).await?;
    if role == SpaceRole::Viewer {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let target = read(write.transaction(), &id, role).await?;
    crate::open_space(write, space.id, crate::SpaceEntry::Target(role)).await?;
    Ok((id, role, target))
}

pub(super) async fn lock_knowledge_space(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    lock: SpaceWriteLock,
) -> Result<(space::Model, String, SpaceRole), KnowledgeError> {
    write.check_tenant(&caller.tenant_id)?;
    let transaction = write.transaction();
    TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_person_change(&caller.tenant_id)
        .await?
        .ok_or(super::TenantError::NotFound)
        .map_err(SpaceAccessError::from)?;
    super::tenants::refuse_erased_tenant(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (space, _) = super::space_access::tenant_space(transaction, caller, space).await?;
    if matches!(
        lock,
        SpaceWriteLock::ExclusivePins | SpaceWriteLock::SharePins
    ) {
        PinLockRepository(transaction)
            .lock(space.tenant_id, space.id)
            .await?;
    }
    let id = space.id.to_string();
    let members = MemberRepository::builder().connection(transaction).build();
    match lock {
        SpaceWriteLock::Exclusive | SpaceWriteLock::ExclusivePins => {
            members.lock_space(&id).await?
        }
        SpaceWriteLock::Share | SpaceWriteLock::SharePins => members.share_space(&id).await?,
    }
    let role = super::space_access::role_in_space(write.handle(), caller, &id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    caller.person()?;
    Ok((space, id, role))
}

/// Like `knowledge_write_space_with_lock`, but also permits an agent and resolves its sponsor's real role under lock.
pub(super) async fn knowledge_mark_write_space<T>(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    read: impl AsyncFnOnce(&DatabaseTransaction, &str, SpaceRole) -> Result<T, KnowledgeError>,
) -> Result<(String, SpaceRole, T), KnowledgeError> {
    write.check_tenant(&caller.tenant_id)?;
    let transaction = write.transaction();
    TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_person_change(&caller.tenant_id)
        .await?
        .ok_or(super::TenantError::NotFound)
        .map_err(SpaceAccessError::from)?;
    super::tenants::refuse_erased_tenant(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (space, _) = super::space_access::tenant_space(transaction, caller, space).await?;
    let id = space.id.to_string();
    let members = MemberRepository::builder().connection(transaction).build();
    members.share_space(&id).await?;
    let access_role = super::space_access::role_in_space(write.handle(), caller, &id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if access_role == SpaceRole::Viewer {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    // Agent access caps at Contributor; read the sponsor's actual role for own-party mark checks.
    let role = if caller.is_agent() {
        crate::read_role(transaction, caller.person_id(), &id)
            .await?
            .ok_or(SpaceAccessError::PermissionRequired)?
    } else {
        access_role
    };
    if role == SpaceRole::Viewer {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let target = read(transaction, &id, role).await?;
    crate::open_space(write, space.id, crate::SpaceEntry::Target(access_role)).await?;
    Ok((id, role, target))
}

/// Locks an entry whose open and held-declined batches this write may settle: the latter's tasks
/// first, when asked, then this entry and theirs in ascending order.
pub(super) async fn lock_swept_entry(
    transaction: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
    tasks: BatchTasks,
) -> Result<entry::Model, KnowledgeError> {
    let entries = KnowledgeRepository::builder()
        .connection(transaction)
        .build();
    let found = entries
        .target(space, target, false)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let holds = RequestHoldRepository::builder()
        .connection(transaction)
        .build();
    let mut batches = holds.held_void_parent_ids_for_entry(found.id, None).await?;
    let pending = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .pending_parent_ids_for_entry(found.id)
        .await?;
    if matches!(tasks, BatchTasks::Erase) {
        batches.extend(&pending);
    }
    if matches!(tasks, BatchTasks::Lock | BatchTasks::Erase) {
        let reopening: BTreeSet<_> = PersonRequestRepository::builder()
            .connection(transaction)
            .build()
            .by_ids(&batches)
            .await?
            .into_iter()
            .filter_map(|batch| batch.from_task_id)
            .collect();
        TaskRepository::builder()
            .connection(transaction)
            .build()
            .lock_ids(&reopening.into_iter().collect::<Vec<_>>())
            .await?;
    }
    batches.extend(pending);
    let mut settled = holds.held_void_entries(&batches).await?;
    if !settled.is_empty() {
        settled.insert(found.id);
        entries.lock_ids(&settled).await?;
    }
    if matches!(tasks, BatchTasks::Erase) {
        return entries
            .target(space, target, true)
            .await?
            .filter(|entry| entry.latest_version.is_some())
            .ok_or(KnowledgeError::NotFound);
    }
    locked_entry(transaction, space, target).await
}

pub(super) async fn locked_entry(
    transaction: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<entry::Model, KnowledgeError> {
    KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .target(space, target, true)
        .await?
        .filter(|entry| entry.latest_version.is_some())
        .ok_or(KnowledgeError::NotFound)
}

pub(super) async fn entry_removed_error(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    entry: entry::Model,
) -> KnowledgeError {
    if caller.is_agent() {
        return KnowledgeError::NotFound;
    }
    match policy_readable_entries(
        state.caller_policy(),
        transaction,
        Some(caller),
        vec![entry],
    )
    .await
    {
        Ok(visible) if !visible.is_empty() => KnowledgeError::EntryRemoved,
        Ok(_) => KnowledgeError::NotFound,
        Err(error) => KnowledgeError::Internal(error),
    }
}

pub(super) async fn require_live_entry(
    write: &Write<'_>,
    caller: &Caller,
    entry: entry::Model,
) -> Result<entry::Model, KnowledgeError> {
    if entry.deleted_at.is_some() {
        return Err(entry_removed_error(write.state(), write.transaction(), caller, entry).await);
    }
    Ok(entry)
}

pub(super) async fn latest(
    transaction: &DatabaseTransaction,
    entry: &entry::Model,
) -> Result<version::Model, KnowledgeError> {
    Ok(KnowledgeVersionRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant_by_number(
            entry.tenant_id,
            entry.id,
            entry.latest_version.ok_or(KnowledgeError::NotFound)?,
        )
        .await?)
}

async fn entry_in_space(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<KnowledgeEntry, KnowledgeError> {
    entry_in_space_mode(
        (state, caller),
        handle,
        space,
        target,
        EntryReadMode::Enriched,
    )
    .await
}

async fn entry_in_space_mode(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space: &str,
    target: &KnowledgeTarget,
    mode: EntryReadMode,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let access = OperationAccess::Read(handle);
    let space = check_space(access, caller, space, READ_ROLES).await?;
    let repository = KnowledgeRepository::builder()
        .connection(handle.transaction())
        .build();
    let entry = find_readable_entry(
        &repository,
        &caller.tenant_id,
        &space.space.id.to_string(),
        target,
        |entry| entry.latest_version.is_some() || entry_visible_to(entry, caller),
    )
    .await?
    .ok_or(KnowledgeError::NotFound)?;
    let entry = policy_readable_entries(
        state.caller_policy(),
        handle.transaction(),
        Some(caller),
        vec![entry],
    )
    .await?
    .into_iter()
    .next()
    .ok_or(KnowledgeError::NotFound)?;
    if entry.latest_version.is_none() {
        return proposed_entry(state, handle, &space, entry).await;
    }
    let role = space.role;
    let version = latest(handle.transaction(), &entry).await?;
    let is_live = entry.deleted_at.is_none();
    let entry_snapshot = entry.clone();
    let version_snapshot = version.clone();
    let mut named = named_entry((state, caller), handle, entry, version).await?;
    redact_removed_for_agent(caller, &mut named);
    match mode {
        EntryReadMode::Enriched if is_live => {
            Box::pin(enrich_live_entry(
                (state, caller),
                (handle, role),
                (&entry_snapshot, &version_snapshot),
                &mut named,
            ))
            .await?;
        }
        EntryReadMode::PlainWithReviewDate if is_live => {
            named.review_date = entry_snapshot.review_date.map(|date| date.to_string());
        }
        EntryReadMode::Enriched | EntryReadMode::Plain | EntryReadMode::PlainWithReviewDate => {}
    }
    Ok(with_moved_notice(named, target))
}

async fn proposed_entry(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    space: &super::space_access::AuthorizedSpace,
    entry: entry::Model,
) -> Result<KnowledgeEntry, KnowledgeError> {
    Ok(KnowledgeEntry {
        space: Some(space.identity(handle).await?),
        rule: false,
        rule_notice: None,
        not_kept_notice: None,
        moved_notice: None,
        effect: None,
        id: entry.id.to_string(),
        key: format_key(KeyKind::Knowledge, entry.number),
        short_link: super::short_links::short_link(
            state.settings(),
            LinkKind::Knowledge,
            &entry.link_token,
        ),
        name: resolved_display_name(&entry),
        path: entry.path,
        version: None,
        kind: None,
        state: KnowledgeEntryState::Proposed,
        summary: None,
        content: None,
        files: Vec::new(),
        provenance: None,
        removed: None,
        linked_from: None,
        flags: None,
        review_date: None,
        can_mark: None,
        agent_reads: None,
    })
}

async fn enrich_live_entry(
    (state, caller): (&LibraryState, &Caller),
    (handle, role): (OperationHandle<'_>, SpaceRole),
    (entry, version): (&entry::Model, &version::Model),
    named: &mut KnowledgeEntry,
) -> Result<(), KnowledgeError> {
    let tx = handle.transaction();
    let marks = KnowledgeMarkRepository::builder()
        .connection(tx)
        .build()
        .for_entries(entry.tenant_id, &[entry.id])
        .await?;
    let source = ProvenanceSource::from(version);
    let party = version_parties(tx, &[source])
        .await?
        .into_iter()
        .next()
        .unwrap_or_default();
    let pair = (entry.id, version.version);
    let parties = HashMap::from([(pair, party.clone())]);
    let marks_by_entry = group_marks_by_entry(&marks);
    let entry_marks = marks_by_entry.get(&entry.id).map_or(&[][..], Vec::as_slice);
    let summaries = Box::pin(load_mark_summaries(
        tx,
        ((entry.tenant_id, entry.space_id), caller, state.settings()),
        &marks_by_entry,
        &parties,
    ))
    .await?;
    if let Some(provenance) = named.provenance.as_mut() {
        provenance.marked_up_to_date = summaries.get(&pair).cloned();
    }
    if !caller.is_agent() {
        Box::pin(enrich_person_health(
            (state, caller),
            (tx, role),
            (entry, version, entry_marks, &party),
            named,
        ))
        .await?;
    }
    Ok(())
}

async fn enrich_person_health(
    (state, caller): (&LibraryState, &Caller),
    (tx, role): (&DatabaseTransaction, SpaceRole),
    (entry, version, entry_marks, party): (
        &entry::Model,
        &version::Model,
        &[&mark::Model],
        &VersionParty,
    ),
    named: &mut KnowledgeEntry,
) -> Result<(), KnowledgeError> {
    let now = live_database_now(tx).await?;
    let open_proposals = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .open_entry_counts(entry.space_id, Some(entry.id), now)
        .await?
        .get(&entry.id)
        .copied()
        .unwrap_or(0);
    let context = LinkContext {
        tenant_id: entry.tenant_id,
        space_id: entry.space_id,
        web_base: Url::parse(&state.settings().web_base).ok(),
    };
    let body = version.content.as_deref().unwrap_or_default();
    named.linked_from = Some(read_entry_backlinks((state, tx, caller), &context, entry.id).await?);
    let broken_links = count_entry_broken_links((state, tx, caller), &context, body).await?;
    let review_date_passed = overdue_review_date(entry, version, entry_marks, now.date_naive());
    named.flags = Some(derive_entry_flags(FlagInputs {
        open_proposals,
        broken_links,
        review_date_passed,
        ..FlagInputs::default()
    }));
    named.review_date = entry.review_date.map(|date| date.to_string());
    let person_id = Uuid::parse_str(&caller.person_id).ok();
    named.can_mark = Some(can_mark_entry(role, person_id, party));
    let days = state.settings().core.knowledge_agent_reads_days.get();
    let reads = load_agent_reads(tx, (entry.tenant_id, days), &[entry.id], now.date_naive())
        .await?
        .remove(&entry.id)
        .unwrap_or(AgentReadsSummary {
            reads: 0,
            tasks: 0,
            days,
        });
    named.agent_reads = Some(reads);
    Ok(())
}

pub(super) fn with_moved_notice(
    mut entry: KnowledgeEntry,
    target: &KnowledgeTarget,
) -> KnowledgeEntry {
    if let Some(path) = &target.path
        && path.to_lowercase() != entry.path.to_lowercase()
    {
        entry.moved_notice = Some(message!(
            messages,
            "knowledge-moved-notice",
            path = Value::Text(entry.path.clone())
        ));
    }
    entry
}

fn serialize_notice<S: Serializer>(
    notice: &Option<Message>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    notice.as_ref().map(Message::english).serialize(serializer)
}

pub(super) async fn find_entry_in_space(
    tx: &DatabaseTransaction,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<Option<entry::Model>, sea_orm::DbErr> {
    KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .target(space, target, false)
        .await
}

// A call by entry ID names no space, so a space the caller can't see answers as an unknown entry.
fn unknown_entry(error: KnowledgeError) -> KnowledgeError {
    match error {
        KnowledgeError::Access(SpaceAccessError::NotFound) => KnowledgeError::NotFound,
        error => error,
    }
}

pub(crate) fn display_name_or_derived(
    path: &str,
    display_name: Option<&str>,
    derived_display_name: Option<&str>,
) -> String {
    display_name
        .or(derived_display_name)
        .map(str::to_owned)
        .unwrap_or_else(|| derive_knowledge_display_name(path))
}

pub(super) fn resolved_display_name(entry: &entry::Model) -> String {
    display_name_or_derived(
        &entry.path,
        entry.display_name.as_deref(),
        entry.derived_display_name.as_deref(),
    )
}

fn next_derived_display_name(
    entry: &entry::Model,
    changes: &KnowledgeChanges,
    content: Option<&(String, String)>,
    before_content: Option<&str>,
) -> Option<Option<String>> {
    if changes.path.is_none()
        && changes.display_name == DisplayNameChange::Keep
        && content.is_none()
    {
        return None;
    }
    let next_name = match &changes.display_name {
        DisplayNameChange::Keep => entry.display_name.as_deref(),
        DisplayNameChange::Clear => None,
        DisplayNameChange::Set(name) => Some(name.as_str()),
    };
    if next_name.is_some() {
        return Some(None);
    }
    let next_path = changes.path.as_deref().unwrap_or(&entry.path);
    let body = content.map(|(_, body)| body.as_str()).or(before_content);
    Some(stored_derived_display_name(next_path, None, body))
}

async fn changed_content(
    transaction: &DatabaseTransaction,
    entry: &entry::Model,
    changes: &mut KnowledgeChanges,
) -> Result<Option<(String, String)>, KnowledgeError> {
    let rule_changes = changes.rule.is_some_and(|rule| rule != entry.rule);
    let name_changes = match &changes.display_name {
        DisplayNameChange::Keep => false,
        DisplayNameChange::Clear => entry.display_name.is_some(),
        DisplayNameChange::Set(name) => entry.display_name.as_deref() != Some(name.as_str()),
    };
    let content = if changes.content.is_some()
        || changes.summary.is_some()
        || entry.deleted_at.is_some()
        || changes.files.changes_files()
        || rule_changes
        || name_changes
    {
        let previous = KnowledgeVersionRepository::builder()
            .connection(transaction)
            .build()
            .last_content(&entry.id.to_string())
            .await?;
        Some((
            changes
                .summary
                .take()
                .or(previous.summary)
                .ok_or_else(|| anyhow::anyhow!("Content version has no summary"))?,
            changes
                .content
                .take()
                .or(previous.content)
                .ok_or_else(|| anyhow::anyhow!("Content version has no content"))?,
        ))
    } else {
        None
    };
    Ok(content)
}

pub(super) fn entry_visible_to(entry: &entry::Model, caller: &Caller) -> bool {
    if caller.is_agent() {
        entry.deleted_at.is_none() && entry.latest_version.is_some()
    } else {
        entry.latest_version.is_some() || entry.deleted_at.is_none()
    }
}

/// Keeps the entries that aren't erased and, given a caller, that its reads may show.
/// Callers must already have checked access to the entries' spaces.
pub(super) async fn readable_entries(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    entries: Vec<entry::Model>,
) -> anyhow::Result<Vec<entry::Model>> {
    readable_entries_by_policy(state.caller_policy(), tx, caller, entries).await
}

pub(super) async fn readable_entries_by_policy(
    policy: &dyn CallerPolicy,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    mut entries: Vec<entry::Model>,
) -> anyhow::Result<Vec<entry::Model>> {
    entries.retain(|entry| caller.is_none_or(|caller| entry_visible_to(entry, caller)));
    policy_readable_entries(policy, tx, caller, entries).await
}

pub(super) async fn policy_readable_entries(
    policy: &dyn CallerPolicy,
    tx: &DatabaseTransaction,
    caller: Option<&Caller>,
    mut entries: Vec<entry::Model>,
) -> anyhow::Result<Vec<entry::Model>> {
    let records = entries
        .iter()
        .map(|entry| ReadRecord {
            tenant_id: entry.tenant_id,
            space_id: entry.space_id,
            id: entry.id,
            target_id: entry.id.to_string(),
        })
        .collect();
    let read = ("get_knowledge", TargetKind::KnowledgeEntry);
    let readable = readable_records_by_policy(policy, tx, caller, read, records).await?;
    entries.retain(|entry| readable.contains(&entry.id));
    Ok(entries)
}

async fn visible_entry<C: sea_orm::ConnectionTrait>(
    repository: &KnowledgeRepository<'_, C>,
    space_id: &str,
    target: &KnowledgeTarget,
    caller: &Caller,
) -> Result<Option<Uuid>, KnowledgeError> {
    Ok(repository
        .target(space_id, target, false)
        .await?
        .filter(|entry| entry_visible_to(entry, caller))
        .map(|entry| entry.id))
}

pub(super) async fn readable_entry<C: sea_orm::ConnectionTrait>(
    repository: &KnowledgeRepository<'_, C>,
    tenant_id: &str,
    space_id: &str,
    target: &KnowledgeTarget,
    caller: &Caller,
) -> Result<Option<entry::Model>, KnowledgeError> {
    find_readable_entry(repository, tenant_id, space_id, target, |entry| {
        entry_visible_to(entry, caller)
    })
    .await
}

async fn find_readable_entry<C: sea_orm::ConnectionTrait>(
    repository: &KnowledgeRepository<'_, C>,
    tenant_id: &str,
    space_id: &str,
    target: &KnowledgeTarget,
    visible: impl Fn(&entry::Model) -> bool,
) -> Result<Option<entry::Model>, KnowledgeError> {
    if let Some(entry) = repository.target(space_id, target, false).await? {
        if visible(&entry) {
            return Ok(Some(entry));
        }
        if entry.latest_version.is_some() {
            return Ok(None);
        }
    }
    let Some(path) = &target.path else {
        return Ok(None);
    };
    Ok(repository
        .left_path(tenant_id, space_id, path)
        .await?
        .filter(visible))
}

pub(super) fn clean_new_entry(
    mut input: NewKnowledgeEntry,
    sanitizer: &mut TextSanitizer,
    location: &str,
    texts: &TextSettings,
) -> Result<NewKnowledgeEntry, KnowledgeInputError> {
    sanitizer.clean(&mut input.path, location);
    sanitizer.clean_optional(&mut input.display_name, location);
    sanitizer.clean(&mut input.summary, location);
    sanitizer.clean(&mut input.content, location);
    let input =
        NewKnowledgeEntry::new(input.path, input.display_name, input.summary, input.content)?;
    check_knowledge_length("path", &input.path, None, texts.knowledge_path)?;
    if let Some(name) = &input.display_name {
        check_knowledge_length("name", name, None, texts.knowledge_path)?;
    }
    check_knowledge_length("summary", &input.summary, None, texts.about)?;
    check_knowledge_length("content", &input.content, None, texts.knowledge_entry)?;
    Ok(input)
}

pub(super) fn clean_changes(
    mut changes: KnowledgeChanges,
    sanitizer: &mut TextSanitizer,
    location: &str,
    measure: Option<(Option<&EntrySnapshot>, &TextSettings)>,
) -> Result<KnowledgeChanges, KnowledgeInputError> {
    sanitizer.clean_optional(&mut changes.path, location);
    if let DisplayNameChange::Set(name) = &mut changes.display_name {
        sanitizer.clean(name, location);
    }
    sanitizer.clean_optional(&mut changes.summary, location);
    sanitizer.clean_optional(&mut changes.content, location);
    let changes = KnowledgeChanges::with_files(
        (changes.path, changes.display_name),
        (changes.summary, changes.content),
        changes.rule,
        changes.files,
    )?;
    if let Some((before, texts)) = measure {
        check_changes_length(&changes, before, texts)?;
    }
    Ok(changes)
}

pub(super) fn check_changes_length(
    changes: &KnowledgeChanges,
    before: Option<&EntrySnapshot>,
    texts: &TextSettings,
) -> Result<(), KnowledgeInputError> {
    if let Some(path) = &changes.path {
        let stored = before.map(|entry| entry.path.as_str());
        check_knowledge_length("path", path, stored, texts.knowledge_path)?;
    }
    if let DisplayNameChange::Set(name) = &changes.display_name {
        let stored = before.and_then(|entry| entry.display_name.as_deref());
        check_knowledge_length("name", name, stored, texts.knowledge_path)?;
    }
    if let Some(summary) = &changes.summary {
        let stored = before.and_then(|entry| entry.summary.as_deref());
        check_knowledge_length("summary", summary, stored, texts.about)?;
    }
    if let Some(content) = &changes.content {
        let stored = before.and_then(|entry| entry.content.as_deref());
        check_knowledge_length("content", content, stored, texts.knowledge_entry)?;
    }
    Ok(())
}

pub(super) async fn restore_version(
    write: &Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    changes: Option<KnowledgeChanges>,
    (takes_back, previous, before_content): (i64, Option<i64>, Option<&str>),
) -> Result<entry::Model, KnowledgeError> {
    let copy = Some(VersionCopy::TakesBack(takes_back, previous));
    if let Some(changes) = changes {
        return apply_changes(
            write.transaction(),
            caller,
            entry,
            changes,
            (
                None,
                copy,
                before_content,
                write.state().settings().core.texts.rules as u64,
            ),
        )
        .await;
    }
    append_removal(write.transaction(), caller, entry, (None, copy)).await
}

pub(super) async fn append_removal(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    entry: entry::Model,
    source: (Option<&str>, Option<VersionCopy>),
) -> Result<entry::Model, KnowledgeError> {
    let number = next_version(transaction, entry.id).await?;
    let at = stored_time(now_millis()?)?;
    let mut model = entry.into_active_model();
    model.latest_version = Set(Some(number));
    model.deleted_at = Set(Some(at));
    model.updated_at = Set(at);
    let entry = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    append_version(transaction, caller, &entry, None, source).await?;
    Ok(entry)
}

fn effective_rule(entry: &entry::Model, version: &version::Model) -> bool {
    if entry.latest_version == Some(version.version) {
        entry.rule
    } else {
        version.rule
    }
}
