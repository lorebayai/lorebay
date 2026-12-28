use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, NaiveDate, Utc};
use lorebay_messages::{Value, message};
use lorebay_types::{Reference, SortKey};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::agent_names;
use super::id::primary_key;
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{
    SpaceWriteLock, display_name_or_derived, knowledge_mark_write_space, knowledge_write_entry,
    latest, named_entries_bulk, named_entry, readable_entries,
};
use super::knowledge_flags::{KnowledgeFlagCode, review_passed};
use super::knowledge_link_index::RefMatch;
use super::knowledge_provenance::{
    KnowledgeMarkRelayAgent, KnowledgeMarkSummary, ProvenanceSource, VersionParty, version_parties,
};
use super::pagination::{Page, PageOptions, cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::person_request_list::own_party_approval_mark;
use super::request_decide::live_database_now;
use super::request_not_me::{
    DecisionTarget, NotMe, NotMeRead, not_me_mark_entry, read_not_me_states,
};
use super::request_reads::conceals_request_details;
use super::request_relays::{
    RelayAct, RelayContext, RelayTarget, relay_gate, relay_words, shared_relay_refusal,
};
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, WRITE_ROLES, check_space};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::{
    KnowledgeEntry, KnowledgeError, KnowledgeInputError, KnowledgeTarget, PersonRequestError,
    PersonRequestPerson,
};
use crate::entity::{
    space_knowledge as entry, space_knowledge_mark as mark,
    space_knowledge_mark_outcome as outcome, space_knowledge_version as version,
    space_request_relay as relay,
};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    KnowledgeMarkRepository, KnowledgeRepository, KnowledgeVersionRepository,
    RequestRelayRepository,
};
use crate::{CallTarget, Caller, LibrarySettings, LibraryState, Write, WriteOperation, messages};

/// One entry target and version requested to be marked up to date.
#[derive(Clone, Debug)]
pub struct KnowledgeMarkTarget {
    pub target: KnowledgeTarget,
    pub version: i64,
    /// When pre-resolved before opening the write transaction, the exact ID to lock.
    pub resolved_id: Option<Option<Uuid>>,
}

impl KnowledgeMarkTarget {
    pub fn new(target: KnowledgeTarget, version: i64) -> Self {
        Self {
            target,
            version,
            resolved_id: None,
        }
    }
}

/// Whether every requested entry was marked or some were refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeMarkOutcome {
    Done,
    PartlyDone,
}

/// One entry marked up to date and the flags that mark cleared.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeMarkCleared {
    pub entry: KnowledgeEntry,
    pub cleared: Vec<KnowledgeFlagCode>,
}

/// One entry in a batch mark request that was refused.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeMarkRefused {
    pub index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<String>,
    pub code: String,
    pub message: String,
}

/// Outcome of marking one or several Knowledge entries up to date.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeMarkBatchResult {
    pub outcome: KnowledgeMarkOutcome,
    pub entries: Vec<KnowledgeMarkCleared>,
    pub refused: Vec<KnowledgeMarkRefused>,
    pub run_id: Uuid,
}

/// Returns whether `role` acting as `person_id` may mark a version with `party` up to date.
pub(super) fn can_mark_entry(
    role: SpaceRole,
    person_id: Option<Uuid>,
    party: &VersionParty,
) -> bool {
    match role {
        SpaceRole::Owner | SpaceRole::Admin => true,
        SpaceRole::Contributor => person_id.is_some_and(|id| !party.contains_person(id)),
        SpaceRole::Viewer => false,
    }
}

/// Indexes marks once per entry so callers avoid scanning the full slice repeatedly.
pub(super) fn group_marks_by_entry(marks: &[mark::Model]) -> HashMap<Uuid, Vec<&mark::Model>> {
    let mut grouped: HashMap<Uuid, Vec<&mark::Model>> = HashMap::new();
    for item in marks {
        grouped.entry(item.knowledge_id).or_default().push(item);
    }
    grouped
}

/// Returns the overdue review date for `entry` at `version`, if the flag is currently raised.
pub(super) fn overdue_review_date(
    row: &entry::Model,
    version: &version::Model,
    marks: &[&mark::Model],
    today_utc: NaiveDate,
) -> Option<NaiveDate> {
    let date = row.review_date?;
    let date_version = row.review_date_version?;
    let date_id = row.review_date_id?;
    let changed_day = (version.version > date_version).then(|| version.created_at.date_naive());
    let marked_on_or_after = marks
        .iter()
        .any(|item| item.review_date_id == Some(date_id) && item.created_at.date_naive() >= date);
    review_passed(date, today_utc, changed_day, marked_on_or_after).then_some(date)
}

/// Returns whether `marks` for an entry holds a second-party mark on `version`.
pub(super) fn has_second_party_mark(marks: &[&mark::Model], version: i64) -> bool {
    marks
        .iter()
        .any(|item| item.version == version && !item.own_party)
}

/// Extra lookups carried alongside a mark row when building its summary.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct MarkSummaryMeta<'a> {
    pub people: &'a HashMap<String, String>,
    pub agents: &'a HashMap<Uuid, String>,
    pub relays: &'a HashMap<Uuid, relay::Model>,
    pub not_me: &'a HashMap<Uuid, NotMe>,
    pub show_not_me: bool,
}

/// Builds the latest `marked_up_to_date` summary for one version from that entry's marks.
pub(super) fn latest_mark_summary(
    marks: &[&mark::Model],
    meta: &MarkSummaryMeta<'_>,
    party: &VersionParty,
    version: i64,
) -> Option<KnowledgeMarkSummary> {
    let latest = marks
        .iter()
        .filter(|item| item.version == version)
        .max_by_key(|item| (item.created_at, item.id))?;
    let by_id = latest.marked_by.to_string();
    let by_name = meta.people.get(&by_id)?.clone();
    let own_party_mark = latest
        .own_party
        .then(|| own_party_approval_mark(&by_name, party.person_has_agent(latest.marked_by)));
    let relayed_by = meta.relays.get(&latest.id).map(|relay| {
        let name = meta
            .agents
            .get(&relay.agent_id)
            .cloned()
            .unwrap_or_default();
        KnowledgeMarkRelayAgent {
            id: relay.agent_id.to_string(),
            name,
        }
    });
    let not_me = if meta.show_not_me {
        meta.not_me.get(&latest.id).cloned().map(Box::new)
    } else {
        None
    };
    Some(KnowledgeMarkSummary {
        by: PersonRequestPerson {
            id: by_id,
            name: by_name,
            former: false,
        },
        at: wire_time(latest.created_at),
        own_party_mark,
        relayed_by,
        not_me,
    })
}

/// Resolves each target once using `GET` precedence (current path, then moved `left_path`).
pub async fn resolve_mark_target_ids(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    targets: &[KnowledgeTarget],
) -> Result<Vec<Option<Uuid>>, KnowledgeError> {
    let limit = usize::from(state.settings().core.pages.largest);
    if targets.is_empty() || targets.len() > limit {
        return Err(KnowledgeError::InvalidMarkBatch {
            limit: limit as u64,
        });
    }
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Space(space),
            async |handle| {
                let space_access =
                    check_space(OperationAccess::Read(handle), caller, space, WRITE_ROLES).await?;
                bulk_resolve_targets(
                    (state, caller),
                    handle.transaction(),
                    (space_access.space.tenant_id, space_access.space.id),
                    targets,
                    false,
                )
                .await
            },
        )
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TargetLookupMaps {
    by_id: HashMap<Uuid, entry::Model>,
    by_number: HashMap<i64, entry::Model>,
    by_path: HashMap<String, entry::Model>,
    left_by_path: HashMap<String, entry::Model>,
}

pub(super) async fn bulk_resolve_targets(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (tenant_id, space_id): (Uuid, Uuid),
    targets: &[KnowledgeTarget],
    live_only: bool,
) -> Result<Vec<Option<Uuid>>, KnowledgeError> {
    Ok(bulk_resolve_targets_match(
        (state, caller),
        tx,
        (tenant_id, space_id),
        targets,
        live_only,
    )
    .await?
    .into_iter()
    .map(|result| match result {
        RefMatch::Found(id) => Some(id),
        RefMatch::Missing | RefMatch::Unavailable => None,
    })
    .collect())
}

pub(super) async fn bulk_resolve_targets_match(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (tenant_id, space_id): (Uuid, Uuid),
    targets: &[KnowledgeTarget],
    live_only: bool,
) -> Result<Vec<RefMatch>, KnowledgeError> {
    let maps = load_target_maps(tx, (tenant_id, space_id), targets).await?;
    let mut unique: HashMap<Uuid, entry::Model> = HashMap::new();
    let mut chosen: Vec<Option<(Uuid, bool)>> = Vec::with_capacity(targets.len());
    for target in targets {
        let Some(row) = pick_target_row(&maps, target) else {
            chosen.push(None);
            continue;
        };
        let eligible = row.latest_version.is_some() && (!live_only || row.deleted_at.is_none());
        if eligible {
            unique.entry(row.id).or_insert_with(|| row.clone());
        }
        chosen.push(Some((row.id, eligible)));
    }
    let candidates: Vec<entry::Model> = unique.into_values().collect();
    let readable: HashSet<Uuid> = if candidates.is_empty() {
        HashSet::new()
    } else {
        readable_entries(state, tx, Some(caller), candidates)
            .await?
            .into_iter()
            .map(|row| row.id)
            .collect()
    };
    Ok(chosen
        .into_iter()
        .map(|slot| match slot {
            None => RefMatch::Missing,
            Some((id, true)) if readable.contains(&id) => RefMatch::Found(id),
            Some(_) => RefMatch::Unavailable,
        })
        .collect())
}

async fn load_target_maps(
    tx: &DatabaseTransaction,
    (tenant_id, space_id): (Uuid, Uuid),
    targets: &[KnowledgeTarget],
) -> Result<TargetLookupMaps, KnowledgeError> {
    let (id_vec, num_vec, paths) = collect_target_keys(targets);
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let by_id: HashMap<Uuid, entry::Model> = if id_vec.is_empty() {
        HashMap::new()
    } else {
        repo.by_ids(&id_vec)
            .await?
            .into_iter()
            .filter(|row| row.tenant_id == tenant_id && row.space_id == space_id)
            .map(|row| (row.id, row))
            .collect()
    };
    let by_number: HashMap<i64, entry::Model> = repo
        .by_numbers_in_space(tenant_id, space_id, &num_vec)
        .await?
        .into_iter()
        .map(|row| (row.number, row))
        .collect();
    let path_vec: Vec<String> = paths.iter().cloned().collect();
    let by_path: HashMap<String, entry::Model> = repo
        .by_path_keys(&space_id.to_string(), &path_vec)
        .await?
        .into_iter()
        .filter(|row| row.tenant_id == tenant_id)
        .filter_map(|row| Some((row.path_key.clone()?, row)))
        .collect();
    let missing_paths: Vec<String> = paths
        .into_iter()
        .filter(|key| !by_path.contains_key(key))
        .collect();
    let left_by_path: HashMap<String, entry::Model> = repo
        .left_paths_in_space_for_keys(tenant_id, space_id, &missing_paths)
        .await?
        .into_iter()
        .collect();
    Ok(TargetLookupMaps::builder()
        .by_id(by_id)
        .by_number(by_number)
        .by_path(by_path)
        .left_by_path(left_by_path)
        .build())
}

fn collect_target_keys(targets: &[KnowledgeTarget]) -> (Vec<Uuid>, Vec<i64>, BTreeSet<String>) {
    let mut ids = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for target in targets {
        if let Some(path) = &target.path {
            paths.insert(path.to_lowercase());
            continue;
        }
        match target.item() {
            Some(ItemRef::Key(num)) => {
                numbers.insert(num);
            }
            Some(ItemRef::Id(raw)) => {
                if let Reference::Id(uuid) = Reference::parse(raw) {
                    ids.insert(uuid);
                }
            }
            None => {}
        }
    }
    (
        ids.into_iter().collect(),
        numbers.into_iter().collect(),
        paths,
    )
}

fn pick_target_row<'a>(
    maps: &'a TargetLookupMaps,
    target: &KnowledgeTarget,
) -> Option<&'a entry::Model> {
    if let Some(path) = &target.path {
        let key = path.to_lowercase();
        return maps
            .by_path
            .get(&key)
            .or_else(|| maps.left_by_path.get(&key));
    }
    match target.item()? {
        ItemRef::Key(num) => maps.by_number.get(&num),
        ItemRef::Id(raw) => match Reference::parse(raw) {
            Reference::Id(id) => maps.by_id.get(&id),
            Reference::Name(_) => None,
        },
    }
}

/// Sets or clears a time-sensitive review date on a live Knowledge entry (leads only).
pub async fn set_knowledge_review_date(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    target: KnowledgeTarget,
    on: Option<NaiveDate>,
) -> Result<KnowledgeEntry, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::ReviewDateKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    let (_, role, entry) =
        knowledge_write_entry(write, caller, space, &target, SpaceWriteLock::Share).await?;
    if !matches!(role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let visible = readable_entries(
        write.state(),
        write.transaction(),
        Some(caller),
        vec![entry],
    )
    .await?;
    let entry = visible.into_iter().next().ok_or(KnowledgeError::NotFound)?;
    if entry.review_date == on {
        let named = plain_entry_with_date(write, caller, entry).await?;
        write.finish_without_record();
        return Ok(named);
    }
    let updated = apply_review_date(write, caller, entry, on).await?;
    plain_entry_with_date(write, caller, updated).await
}

async fn apply_review_date(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    on: Option<NaiveDate>,
) -> Result<entry::Model, KnowledgeError> {
    let mut model = entry.clone().into_active_model();
    match on {
        Some(date) => {
            let latest_version = entry.latest_version.ok_or(KnowledgeError::NotFound)?;
            model.review_date = Set(Some(date));
            model.review_date_version = Set(Some(latest_version));
            model.review_date_id = Set(Some(primary_key()));
        }
        None => {
            model.review_date = Set(None);
            model.review_date_version = Set(None);
            model.review_date_id = Set(None);
        }
    }
    let updated = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let mut refs = object_refs("knowledge", updated.id, Some(updated.space_id));
    refs.version = updated.latest_version;
    write.record_metadata(
        WriteOperation::ReviewDateKnowledge,
        &caller.tenant_id,
        vec![refs],
        [(
            "review_date".to_owned(),
            json!(on.map(|date| date.to_string())),
        )]
        .into_iter()
        .collect(),
    );
    Ok(updated)
}

async fn plain_entry_with_date(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let review_date = entry.review_date.map(|date| date.to_string());
    let version = latest(write.transaction(), &entry).await?;
    let mut named = named_entry((write.state(), caller), write.handle(), entry, version).await?;
    named.review_date = review_date;
    Ok(named)
}

struct PlannedMark {
    index: usize,
    entry: entry::Model,
    version: version::Model,
    mark: mark::Model,
    cleared: Vec<KnowledgeFlagCode>,
    party: VersionParty,
}

struct RefusedPlan {
    index: usize,
    entry_id: Option<Uuid>,
    error: KnowledgeError,
}

struct MarkScope {
    caller_tenant: String,
    tenant_id: Uuid,
    space_id: Uuid,
    person_id: Uuid,
    agent_id: Option<Uuid>,
    role: SpaceRole,
    person_name: String,
    agent_name: Option<String>,
}

struct LoadedMarkState {
    versions: HashMap<(Uuid, i64), version::Model>,
    marks_by_entry: HashMap<Uuid, Vec<mark::Model>>,
    parties: HashMap<Uuid, VersionParty>,
}

/// Marks one or several Knowledge entries up to date without changing their content.
pub async fn mark_knowledge_up_to_date(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    items: Vec<KnowledgeMarkTarget>,
    quote: Option<String>,
) -> Result<KnowledgeMarkBatchResult, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::UpToDateKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    validate_mark_items(write, &items)?;
    let (space_id, role, (resolved_ids, locked)) =
        lock_mark_entries(write, caller, space, &items).await?;
    let live: Vec<entry::Model> = locked
        .into_iter()
        .filter(|row| row.deleted_at.is_none() && row.latest_version.is_some())
        .collect();
    let readable = readable_entries(write.state(), write.transaction(), Some(caller), live).await?;
    let relay_context = validate_mark_relay(write, caller, &readable, quote).await?;
    let scope = build_mark_scope(write.transaction(), caller, &space_id, role).await?;
    let now = live_database_now(write.transaction()).await?;
    let (planned, refused) = plan_marks(
        write.transaction(),
        &scope,
        (&items, &resolved_ids, &readable),
        now,
    )
    .await?;
    if planned.is_empty() {
        return Err(refused
            .into_iter()
            .next()
            .map_or(KnowledgeError::NotFound, |item| item.error));
    }
    let run_id = persist_marks(
        write,
        caller,
        &scope,
        (&planned, &refused, relay_context.as_ref()),
        now,
    )
    .await?;
    build_batch_result(
        write,
        caller,
        run_id,
        (planned, refused),
        relay_context.as_ref(),
    )
    .await
}

async fn build_mark_scope(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_id: &str,
    role: SpaceRole,
) -> Result<MarkScope, KnowledgeError> {
    let space_uuid = require_stored_id(space_id)?;
    let (person_name, agent_name) = mark_actor_names(tx, caller, space_uuid).await?;
    Ok(MarkScope {
        caller_tenant: caller.tenant_id.clone(),
        tenant_id: require_stored_id(&caller.tenant_id)?,
        space_id: space_uuid,
        person_id: require_stored_id(&caller.person_id)?,
        agent_id: caller.agent_id(),
        role,
        person_name,
        agent_name,
    })
}

async fn validate_mark_relay(
    write: &Write<'_>,
    caller: &Caller,
    readable: &[entry::Model],
    quote: Option<String>,
) -> Result<Option<RelayContext>, KnowledgeError> {
    if !caller.is_agent() && quote.is_none() {
        return Ok(None);
    }
    let Some(first) = readable.first() else {
        if !caller.is_agent() && quote.is_some() {
            return Err(KnowledgeError::InvalidInput {
                field: "quote",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-quote-agent-only"),
            });
        }
        return Ok(None);
    };
    let target = RelayTarget::Mark(first);
    let quote_missing = quote.as_deref().is_none_or(|raw| raw.trim().is_empty());
    let sign_in = relay_gate(write, caller, target, (quote.is_some(), RelayAct::UpToDate))
        .await
        .map_err(|error| map_relay_error(error, "invalid"))?;
    let quote_code = if quote_missing { "required" } else { "invalid" };
    relay_words(write, caller, target, (sign_in, quote, RelayAct::UpToDate))
        .await
        .map_err(|error| map_relay_error(error, quote_code))
}

async fn mark_actor_names(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_id: Uuid,
) -> Result<(String, Option<String>), KnowledgeError> {
    let people = people_names(tx, &caller.tenant_id, from_ref(&caller.person_id)).await?;
    let person_name = people.get(&caller.person_id).cloned().unwrap_or_default();
    let agent_name = if let Some(agent_id) = caller.agent_id() {
        let agents = agent_names(tx, &[space_id]).await?;
        Some(agents.get(&agent_id).cloned().unwrap_or_default())
    } else {
        None
    };
    Ok((person_name, agent_name))
}

fn map_relay_error(error: PersonRequestError, fallback_code: &'static str) -> KnowledgeError {
    match error {
        PersonRequestError::Access(error) => KnowledgeError::Access(error),
        PersonRequestError::Caller(error) => KnowledgeError::Caller(error),
        PersonRequestError::Database(error) => KnowledgeError::Database(error),
        PersonRequestError::Knowledge(error) => error,
        PersonRequestError::NotFound => KnowledgeError::NotFound,
        PersonRequestError::RelayNotAllowed(message) => KnowledgeError::RelayNotAllowed(message),
        PersonRequestError::Problem(problem) => KnowledgeError::InvalidInput {
            field: "quote",
            code: fallback_code,
            detail: problem.detail.clone(),
        },
        PersonRequestError::Validation { field, detail } => KnowledgeError::InvalidInput {
            field,
            code: fallback_code,
            detail,
        },
        error @ PersonRequestError::TooManyCharacters { field, .. } => {
            KnowledgeError::InvalidInput {
                field,
                code: "invalid",
                detail: error.message(),
            }
        }
        other => KnowledgeError::Internal(anyhow::anyhow!(other)),
    }
}

fn validate_mark_items(
    write: &Write<'_>,
    items: &[KnowledgeMarkTarget],
) -> Result<(), KnowledgeError> {
    let limit = u64::from(write.state().settings().core.pages.largest);
    if items.is_empty() || items.len() as u64 > limit {
        return Err(KnowledgeError::InvalidMarkBatch { limit });
    }
    if items.iter().any(|item| item.version < 1) {
        return Err(KnowledgeInputError::Version.into());
    }
    Ok(())
}

async fn lock_mark_entries(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    items: &[KnowledgeMarkTarget],
) -> Result<(String, SpaceRole, (Vec<Option<Uuid>>, Vec<entry::Model>)), KnowledgeError> {
    knowledge_write_space_with_lock_inner(write, caller, space, items).await
}

async fn knowledge_write_space_with_lock_inner(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    items: &[KnowledgeMarkTarget],
) -> Result<(String, SpaceRole, (Vec<Option<Uuid>>, Vec<entry::Model>)), KnowledgeError> {
    knowledge_mark_write_space(write, caller, space, async |tx, id, _| {
        let tenant_id = require_stored_id(&caller.tenant_id)?;
        let space_id = require_stored_id(id)?;
        let unresolved: Vec<KnowledgeTarget> = items
            .iter()
            .filter(|item| item.resolved_id.is_none())
            .map(|item| item.target.clone())
            .collect();
        let maps = if unresolved.is_empty() {
            None
        } else {
            Some(load_target_maps(tx, (tenant_id, space_id), &unresolved).await?)
        };
        let mut unresolved_iter = unresolved.iter();
        let mut resolved_ids = Vec::with_capacity(items.len());
        for item in items {
            let resolved = match item.resolved_id {
                Some(id) => id,
                None => match (maps.as_ref(), unresolved_iter.next()) {
                    (Some(maps), Some(target)) => pick_target_row(maps, target)
                        .filter(|row| row.deleted_at.is_none() && row.latest_version.is_some())
                        .map(|row| row.id),
                    _ => None,
                },
            };
            resolved_ids.push(resolved);
        }
        let repo = KnowledgeRepository::builder().connection(tx).build();
        let ids: BTreeSet<Uuid> = resolved_ids.iter().copied().flatten().collect();
        let locked = repo.lock_space_ids(tenant_id, space_id, &ids).await?;
        Ok((resolved_ids, locked))
    })
    .await
}

async fn plan_marks(
    tx: &DatabaseTransaction,
    scope: &MarkScope,
    (items, resolved_ids, readable): (&[KnowledgeMarkTarget], &[Option<Uuid>], &[entry::Model]),
    now: DateTime<Utc>,
) -> Result<(Vec<PlannedMark>, Vec<RefusedPlan>), KnowledgeError> {
    let resolved = resolve_and_dedupe(items, resolved_ids, readable)?;
    let state = load_mark_state(tx, scope.tenant_id, &resolved).await?;
    let created_at = stored_time(now.timestamp_millis())?;
    let mut planned = Vec::new();
    let mut refused = Vec::new();
    for (index, row, wanted_version) in resolved {
        match evaluate_mark(
            scope,
            &state,
            (index, row, wanted_version),
            (now, created_at),
        ) {
            Ok(item) => planned.push(item),
            Err(item) => refused.push(item),
        }
    }
    Ok((planned, refused))
}

async fn load_mark_state(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    resolved: &[(usize, Option<entry::Model>, i64)],
) -> Result<LoadedMarkState, KnowledgeError> {
    let entry_ids: Vec<Uuid> = resolved
        .iter()
        .filter_map(|(_, row, _)| row.as_ref().map(|entry| entry.id))
        .collect();
    let pairs: Vec<(Uuid, i64)> = resolved
        .iter()
        .filter_map(|(_, row, _)| {
            let entry = row.as_ref()?;
            Some((entry.id, entry.latest_version?))
        })
        .collect();
    let version_rows = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .by_exact_pairs(tenant_id, &pairs)
        .await?;
    let versions: HashMap<(Uuid, i64), version::Model> = version_rows
        .into_iter()
        .map(|row| ((row.knowledge_id, row.version), row))
        .collect();
    let marks = KnowledgeMarkRepository::builder()
        .connection(tx)
        .build()
        .for_entries(tenant_id, &entry_ids)
        .await?;
    let mut marks_by_entry: HashMap<Uuid, Vec<mark::Model>> = HashMap::new();
    for row in marks {
        marks_by_entry
            .entry(row.knowledge_id)
            .or_default()
            .push(row);
    }
    let sources: Vec<ProvenanceSource> = pairs
        .iter()
        .filter_map(|pair| versions.get(pair).map(ProvenanceSource::from))
        .collect();
    let parties = pairs
        .iter()
        .map(|(id, _)| *id)
        .zip(version_parties(tx, &sources).await?)
        .collect();
    Ok(LoadedMarkState {
        versions,
        marks_by_entry,
        parties,
    })
}

fn evaluate_mark(
    scope: &MarkScope,
    state: &LoadedMarkState,
    (index, row, wanted_version): (usize, Option<entry::Model>, i64),
    (now, created_at): (DateTime<Utc>, DateTimeWithTimeZone),
) -> Result<PlannedMark, RefusedPlan> {
    let Some(entry) = row else {
        return Err(refused_missing(index));
    };
    let current_version = entry.latest_version.unwrap_or(0);
    if current_version != wanted_version {
        return Err(RefusedPlan {
            index,
            entry_id: Some(entry.id),
            error: KnowledgeError::VersionChanged { current_version },
        });
    }
    let Some(version) = state.versions.get(&(entry.id, current_version)).cloned() else {
        return Err(refused_missing(index));
    };
    let party = state.parties.get(&entry.id).cloned().unwrap_or_default();
    // Self-relay refusal precedes the overlapping Contributor own-party refusal.
    if let Some(refused) = self_relay_refusal(scope, &entry, &party, index) {
        return Err(refused);
    }
    let own_party = party.contains_person(scope.person_id);
    if own_party && !matches!(scope.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(RefusedPlan {
            index,
            entry_id: Some(entry.id),
            error: KnowledgeError::OwnVersionMark,
        });
    }
    let (cleared_review_date, cleared_changed, cleared) =
        plan_cleared_flags(&entry, &version, state, (&party, own_party), now);
    let model = mark::Model {
        id: primary_key(),
        tenant_id: scope.tenant_id,
        space_id: scope.space_id,
        knowledge_id: entry.id,
        version: current_version,
        marked_by: scope.person_id,
        own_party,
        review_date: entry.review_date,
        review_date_id: entry.review_date_id,
        cleared_review_date,
        cleared_changed,
        created_at,
    };
    Ok(PlannedMark {
        index,
        entry,
        version,
        mark: model,
        cleared,
        party,
    })
}

fn self_relay_refusal(
    scope: &MarkScope,
    entry: &entry::Model,
    party: &VersionParty,
    index: usize,
) -> Option<RefusedPlan> {
    let agent_id = scope.agent_id?;
    if !party.contains_agent(agent_id) {
        return None;
    }
    let agent = scope.agent_name.as_deref().unwrap_or("This agent");
    let name = entry.display_name.as_deref().unwrap_or(&entry.path);
    Some(RefusedPlan {
        index,
        entry_id: Some(entry.id),
        error: KnowledgeError::RelayNotAllowed(message!(
            messages,
            "knowledge-mark-self-relay",
            name = Value::Text(name.to_owned()),
            agent = Value::Text(agent.to_owned()),
            person = Value::Text(scope.person_name.clone()),
        )),
    })
}

fn refused_missing(index: usize) -> RefusedPlan {
    RefusedPlan {
        index,
        entry_id: None,
        error: KnowledgeError::NotFound,
    }
}

fn plan_cleared_flags(
    entry: &entry::Model,
    version: &version::Model,
    state: &LoadedMarkState,
    (party, own_party): (&VersionParty, bool),
    now: DateTime<Utc>,
) -> (bool, bool, Vec<KnowledgeFlagCode>) {
    let entry_marks: Vec<&mark::Model> = state
        .marks_by_entry
        .get(&entry.id)
        .map_or_else(Vec::new, |rows| rows.iter().collect());
    let cleared_review_date =
        overdue_review_date(entry, version, &entry_marks, now.date_naive()).is_some();
    let current_version = entry.latest_version.unwrap_or(0);
    let cleared_changed =
        !own_party && !(party.second_party || has_second_party_mark(&entry_marks, current_version));
    let mut cleared = Vec::new();
    if cleared_review_date {
        cleared.push(KnowledgeFlagCode::ReviewDatePassed);
    }
    if cleared_changed {
        cleared.push(KnowledgeFlagCode::ChangedSinceMarkedUpToDate);
    }
    (cleared_review_date, cleared_changed, cleared)
}

fn resolve_and_dedupe(
    items: &[KnowledgeMarkTarget],
    resolved_ids: &[Option<Uuid>],
    readable: &[entry::Model],
) -> Result<Vec<(usize, Option<entry::Model>, i64)>, KnowledgeError> {
    let by_id: HashMap<Uuid, &entry::Model> = readable.iter().map(|row| (row.id, row)).collect();
    let mut seen_versions: HashMap<Uuid, i64> = HashMap::new();
    let mut out = Vec::new();
    for (index, (item, resolved_id)) in items.iter().zip(resolved_ids.iter()).enumerate() {
        let found = resolved_id.and_then(|id| by_id.get(&id).copied()).cloned();
        if let Some(entry) = &found {
            if let Some(&first_version) = seen_versions.get(&entry.id) {
                if first_version != item.version {
                    return Err(KnowledgeError::InvalidMarkVersionConflict);
                }
                continue;
            }
            seen_versions.insert(entry.id, item.version);
        }
        out.push((index, found, item.version));
    }
    Ok(out)
}

async fn persist_marks(
    write: &mut Write<'_>,
    caller: &Caller,
    scope: &MarkScope,
    (planned, refused, relay_ctx): (&[PlannedMark], &[RefusedPlan], Option<&RelayContext>),
    now: DateTime<Utc>,
) -> Result<Uuid, KnowledgeError> {
    let run_id = primary_key();
    let created_at = stored_time(now.timestamp_millis())?;
    let mark_models = planned
        .iter()
        .map(|item| item.mark.clone().into_active_model())
        .collect();
    let outcomes = outcome_models(scope, run_id, created_at, (planned, refused));
    let repo = KnowledgeMarkRepository::builder()
        .connection(write.transaction())
        .build();
    repo.insert_many(mark_models).await?;
    repo.insert_outcomes(outcomes).await?;
    if let Some(relay_ctx) = relay_ctx {
        record_relayed_marks(write, caller, relay_ctx, planned).await?;
    }
    record_mark_metadata(write, scope, planned, relay_ctx.is_some());
    Ok(run_id)
}

async fn record_relayed_marks(
    write: &mut Write<'_>,
    caller: &Caller,
    relay_ctx: &RelayContext,
    planned: &[PlannedMark],
) -> Result<(), KnowledgeError> {
    let mut relay_models = Vec::with_capacity(planned.len());
    for item in planned {
        relay_models.push(
            relay_ctx
                .active_model(
                    write,
                    caller,
                    RelayTarget::Mark(&item.entry),
                    (None, item.mark.id, RelayAct::UpToDate, None, None),
                )
                .map_err(|error| map_relay_error(error, "invalid"))?,
        );
    }
    relay_ctx
        .record_many(write, relay_models)
        .await
        .map_err(|error| map_relay_error(error, "invalid"))
}

fn record_mark_metadata(
    write: &mut Write<'_>,
    scope: &MarkScope,
    planned: &[PlannedMark],
    relayed: bool,
) {
    for item in planned {
        let mut refs = object_refs("knowledge", item.entry.id, Some(scope.space_id));
        refs.version = Some(item.version.version);
        if let Some(record) = &mut refs.record {
            record.key = Some(format_key(KeyKind::Knowledge, item.entry.number));
        }
        let mut metadata: BTreeMap<String, serde_json::Value> = [
            ("relayed".to_owned(), json!(relayed)),
            ("decision".to_owned(), json!(item.mark.id.to_string())),
            ("mark_id".to_owned(), json!(item.mark.id.to_string())),
            ("version".to_owned(), json!(item.version.version)),
            ("own_party".to_owned(), json!(item.mark.own_party)),
        ]
        .into_iter()
        .collect();
        if relayed {
            metadata.insert(
                "recorded_for".to_owned(),
                json!(scope.person_id.to_string()),
            );
        }
        write.record_metadata(
            WriteOperation::UpToDateKnowledge,
            &scope.caller_tenant,
            vec![refs],
            metadata,
        );
    }
}

fn outcome_models(
    scope: &MarkScope,
    run_id: Uuid,
    created_at: DateTimeWithTimeZone,
    (planned, refused): (&[PlannedMark], &[RefusedPlan]),
) -> Vec<outcome::ActiveModel> {
    let mut out = Vec::with_capacity(planned.len() + refused.len());
    for item in planned {
        out.push(
            outcome::Model {
                id: primary_key(),
                tenant_id: scope.tenant_id,
                space_id: scope.space_id,
                run_id,
                position: i32::try_from(item.index).unwrap_or(i32::MAX),
                entry_id: Some(item.entry.id),
                mark_id: Some(item.mark.id),
                refusal_code: None,
                created_at,
            }
            .into_active_model(),
        );
    }
    for item in refused {
        out.push(
            outcome::Model {
                id: primary_key(),
                tenant_id: scope.tenant_id,
                space_id: scope.space_id,
                run_id,
                position: i32::try_from(item.index).unwrap_or(i32::MAX),
                entry_id: item.entry_id,
                mark_id: None,
                refusal_code: Some(public_refusal_code(&item.error).to_owned()),
                created_at,
            }
            .into_active_model(),
        );
    }
    out
}

async fn build_batch_result(
    write: &mut Write<'_>,
    caller: &Caller,
    run_id: Uuid,
    (planned, refused): (Vec<PlannedMark>, Vec<RefusedPlan>),
    relay_ctx: Option<&RelayContext>,
) -> Result<KnowledgeMarkBatchResult, KnowledgeError> {
    let outcome = if refused.is_empty() {
        KnowledgeMarkOutcome::Done
    } else {
        KnowledgeMarkOutcome::PartlyDone
    };
    let people = people_names(
        write.transaction(),
        &caller.tenant_id,
        from_ref(&caller.person_id),
    )
    .await?;
    let space_id = planned.first().map(|item| item.entry.space_id);
    let (agents, relayed_by) =
        load_relayed_by(write.transaction(), caller, space_id, relay_ctx).await?;
    let (pairs, meta) = batch_entry_meta(
        planned,
        &people,
        &agents,
        (relayed_by.as_ref(), write.state().settings()),
    );
    let entries = finish_batch_entries(
        (write.state(), caller),
        write.handle(),
        space_id,
        pairs,
        meta,
    )
    .await?;
    let refused = refused
        .into_iter()
        .map(|item| KnowledgeMarkRefused {
            index: item.index,
            entry_id: item.entry_id.map(|id| id.to_string()),
            code: public_refusal_code(&item.error).to_owned(),
            message: item.error.message().english(),
        })
        .collect();
    Ok(KnowledgeMarkBatchResult {
        outcome,
        entries,
        refused,
        run_id,
    })
}

async fn load_relayed_by(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_id: Option<Uuid>,
    relay_ctx: Option<&RelayContext>,
) -> Result<(HashMap<Uuid, String>, Option<KnowledgeMarkRelayAgent>), KnowledgeError> {
    let Some((sid, _)) = space_id.zip(relay_ctx) else {
        return Ok((HashMap::new(), None));
    };
    let agents = agent_names(tx, &[sid]).await?;
    let relayed_by = caller.agent_id().map(|agent_id| KnowledgeMarkRelayAgent {
        id: agent_id.to_string(),
        name: agents.get(&agent_id).cloned().unwrap_or_default(),
    });
    Ok((agents, relayed_by))
}

fn batch_entry_meta(
    planned: Vec<PlannedMark>,
    people: &HashMap<String, String>,
    agents: &HashMap<Uuid, String>,
    (relayed_by, settings): (Option<&KnowledgeMarkRelayAgent>, &LibrarySettings),
) -> (Vec<(entry::Model, version::Model)>, Vec<MarkEntryMeta>) {
    let (empty_relays, empty_not_me) = (HashMap::new(), HashMap::new());
    let sm = MarkSummaryMeta {
        people,
        agents,
        relays: &empty_relays,
        not_me: &empty_not_me,
        show_not_me: false,
    };
    planned
        .into_iter()
        .map(|item| {
            let mut summary =
                latest_mark_summary(&[&item.mark], &sm, &item.party, item.version.version);
            if let Some(s) = summary.as_mut() {
                s.relayed_by = relayed_by.cloned();
                if relayed_by.is_some() {
                    s.not_me = Some(Box::new(not_me_mark_entry(
                        item.mark.id,
                        &item.entry,
                        settings,
                    )));
                }
            }
            ((item.entry, item.version), (item.cleared, summary))
        })
        .unzip()
}

type MarkEntryMeta = (Vec<KnowledgeFlagCode>, Option<KnowledgeMarkSummary>);

async fn finish_batch_entries(
    (state, caller): (&LibraryState, &Caller),
    handle: crate::OperationHandle<'_>,
    space_id: Option<Uuid>,
    pairs: Vec<(entry::Model, version::Model)>,
    meta: Vec<MarkEntryMeta>,
) -> Result<Vec<KnowledgeMarkCleared>, KnowledgeError> {
    let named = match space_id {
        Some(space_id) => named_entries_bulk((state, caller), handle, space_id, pairs).await?,
        None => Vec::new(),
    };
    Ok(named
        .into_iter()
        .zip(meta)
        .map(|(mut entry, (cleared, summary))| {
            if let Some(provenance) = entry.provenance.as_mut() {
                provenance.marked_up_to_date = summary;
            }
            KnowledgeMarkCleared { entry, cleared }
        })
        .collect())
}

struct ReplayLoaded {
    rows: Vec<outcome::Model>,
    marks_by_id: HashMap<Uuid, mark::Model>,
    entries_by_id: HashMap<Uuid, entry::Model>,
    versions: HashMap<(Uuid, i64), version::Model>,
    summaries: HashMap<(Uuid, i64), KnowledgeMarkSummary>,
}

/// Rebuilds the exact answer of a committed mark-up-to-date call without repeating writes
/// or exposing historical versions of entries that have since been edited.
pub async fn read_knowledge_mark_run(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    run_id: Uuid,
) -> Result<KnowledgeMarkBatchResult, KnowledgeError> {
    state
        .run_read(
            caller,
            "get_knowledge",
            CallTarget::Space(space),
            async |handle| {
                let space_access =
                    check_space(OperationAccess::Read(handle), caller, space, WRITE_ROLES).await?;
                let (tenant_id, space_id) = (space_access.space.tenant_id, space_access.space.id);
                let person_id = require_stored_id(&caller.person_id)?;
                let loaded = load_replay_data(
                    (state, caller),
                    handle.transaction(),
                    (tenant_id, space_id, person_id),
                    run_id,
                )
                .await?;
                assemble_replay((state, caller), handle, run_id, loaded).await
            },
        )
        .await
}

async fn load_replay_data(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    run_id: Uuid,
) -> Result<ReplayLoaded, KnowledgeError> {
    let repo = KnowledgeMarkRepository::builder().connection(tx).build();
    let rows = repo.outcomes_for_run(tenant_id, space_id, run_id).await?;
    if rows.is_empty() {
        return Err(KnowledgeError::NotFound);
    }
    let marks_by_id = load_scoped_marks(&repo, &rows, (tenant_id, space_id, person_id)).await?;
    let entry_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.entry_id).collect();
    let readable =
        load_readable_space_entries((state, caller), tx, (tenant_id, space_id), &entry_ids).await?;
    let (versions, summaries) = load_current_versions_and_summaries(
        (&repo, tx, state.settings(), caller),
        (tenant_id, space_id),
        &readable,
        (&entry_ids, &rows),
    )
    .await?;
    let entries_by_id = readable.into_iter().map(|row| (row.id, row)).collect();
    Ok(ReplayLoaded {
        rows,
        marks_by_id,
        entries_by_id,
        versions,
        summaries,
    })
}

async fn load_scoped_marks(
    repo: &KnowledgeMarkRepository<'_, DatabaseTransaction>,
    rows: &[outcome::Model],
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
) -> Result<HashMap<Uuid, mark::Model>, KnowledgeError> {
    let mark_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.mark_id).collect();
    let mark_rows = repo.by_ids(tenant_id, &mark_ids).await?;
    if mark_rows
        .iter()
        .any(|row| row.space_id != space_id || row.marked_by != person_id)
    {
        return Err(KnowledgeError::NotFound);
    }
    Ok(mark_rows.into_iter().map(|row| (row.id, row)).collect())
}

async fn load_readable_space_entries(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (tenant_id, space_id): (Uuid, Uuid),
    entry_ids: &[Uuid],
) -> Result<Vec<entry::Model>, KnowledgeError> {
    let raw_entries = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(entry_ids)
        .await?;
    let in_space: Vec<entry::Model> = raw_entries
        .into_iter()
        .filter(|row| row.tenant_id == tenant_id && row.space_id == space_id)
        .collect();
    Ok(readable_entries(state, tx, Some(caller), in_space).await?)
}

async fn load_current_versions_and_summaries(
    (repo, tx, settings, caller): (
        &KnowledgeMarkRepository<'_, DatabaseTransaction>,
        &DatabaseTransaction,
        &LibrarySettings,
        &Caller,
    ),
    (tenant_id, space_id): (Uuid, Uuid),
    readable: &[entry::Model],
    (entry_ids, rows): (&[Uuid], &[outcome::Model]),
) -> Result<
    (
        HashMap<(Uuid, i64), version::Model>,
        HashMap<(Uuid, i64), KnowledgeMarkSummary>,
    ),
    KnowledgeError,
> {
    let current_pairs: Vec<(Uuid, i64)> = readable
        .iter()
        .filter_map(|row| Some((row.id, row.latest_version?)))
        .collect();
    let version_rows = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .by_exact_pairs(tenant_id, &current_pairs)
        .await?;
    let versions: HashMap<(Uuid, i64), version::Model> = version_rows
        .into_iter()
        .map(|row| ((row.knowledge_id, row.version), row))
        .collect();
    let sources: Vec<ProvenanceSource> = current_pairs
        .iter()
        .filter_map(|pair| versions.get(pair).map(ProvenanceSource::from))
        .collect();
    let parties = version_parties(tx, &sources).await?;
    let all_marks = repo.for_entries(tenant_id, entry_ids).await?;
    let marks_by_entry = group_marks_by_entry(&all_marks);
    let mut summaries = load_mark_summaries(
        tx,
        ((tenant_id, space_id), caller, settings),
        &marks_by_entry,
        &entry_mark_parties_map(readable, &parties),
    )
    .await?;
    if caller.is_agent() {
        attach_replay_mark_not_me(
            tx,
            (tenant_id, caller, settings),
            readable,
            (&marks_by_entry, rows),
            &mut summaries,
        )
        .await?;
    }
    Ok((versions, summaries))
}

async fn assemble_replay(
    (state, caller): (&LibraryState, &Caller),
    handle: crate::OperationHandle<'_>,
    run_id: Uuid,
    loaded: ReplayLoaded,
) -> Result<KnowledgeMarkBatchResult, KnowledgeError> {
    let mut pairs = Vec::new();
    let mut meta = Vec::new();
    let mut refused = Vec::new();
    let mut any_refused = false;
    for row in loaded.rows {
        let index = usize::try_from(row.position).unwrap_or(0);
        if let Some(mark_id) = row.mark_id {
            let Some(mark) = loaded.marks_by_id.get(&mark_id) else {
                continue;
            };
            let Some(entry) = loaded.entries_by_id.get(&mark.knowledge_id).cloned() else {
                any_refused = true;
                refused.push(missing_refusal(index));
                continue;
            };
            let Some(latest_ver) = entry.latest_version else {
                any_refused = true;
                refused.push(missing_refusal(index));
                continue;
            };
            let Some(version) = loaded.versions.get(&(entry.id, latest_ver)).cloned() else {
                continue;
            };
            let summary = loaded.summaries.get(&(entry.id, latest_ver)).cloned();
            meta.push((cleared_flags(mark), summary));
            pairs.push((entry, version));
        } else if let Some(code) = row.refusal_code {
            any_refused = true;
            refused.push(replay_refusal(
                index,
                row.entry_id,
                &code,
                &loaded.entries_by_id,
            ));
        }
    }
    let space_id = pairs.first().map(|(entry, _)| entry.space_id);
    let entries = finish_batch_entries((state, caller), handle, space_id, pairs, meta).await?;
    let outcome = if any_refused {
        KnowledgeMarkOutcome::PartlyDone
    } else {
        KnowledgeMarkOutcome::Done
    };
    Ok(KnowledgeMarkBatchResult {
        outcome,
        entries,
        refused,
        run_id,
    })
}

fn cleared_flags(mark: &mark::Model) -> Vec<KnowledgeFlagCode> {
    let mut cleared = Vec::new();
    if mark.cleared_review_date {
        cleared.push(KnowledgeFlagCode::ReviewDatePassed);
    }
    if mark.cleared_changed {
        cleared.push(KnowledgeFlagCode::ChangedSinceMarkedUpToDate);
    }
    cleared
}

fn public_refusal_code(error: &KnowledgeError) -> &'static str {
    match error {
        KnowledgeError::NotFound => "not_found.generic",
        _ => error.code(),
    }
}

fn missing_refusal(index: usize) -> KnowledgeMarkRefused {
    KnowledgeMarkRefused {
        index,
        entry_id: None,
        code: "not_found.generic".to_owned(),
        message: KnowledgeError::NotFound.message().english(),
    }
}

fn replay_refusal(
    index: usize,
    raw_entry_id: Option<Uuid>,
    code: &str,
    readable: &HashMap<Uuid, entry::Model>,
) -> KnowledgeMarkRefused {
    let Some(visible) = raw_entry_id.and_then(|id| readable.get(&id)) else {
        return missing_refusal(index);
    };
    if code == "knowledge.version_changed" {
        return match visible.latest_version {
            Some(current_version) => KnowledgeMarkRefused {
                index,
                entry_id: Some(visible.id.to_string()),
                code: code.to_owned(),
                message: KnowledgeError::VersionChanged { current_version }
                    .message()
                    .english(),
            },
            None => missing_refusal(index),
        };
    }
    if matches!(code, "knowledge.not_found" | "not_found.generic") {
        return missing_refusal(index);
    }
    let message = match code {
        "access.role_not_allowed" => KnowledgeError::OwnVersionMark.message().english(),
        "request.relay_not_allowed" => KnowledgeError::RelayNotAllowed(message!(
            messages,
            "knowledge-mark-self-relay",
            name = Value::Text(
                visible
                    .display_name
                    .clone()
                    .unwrap_or_else(|| visible.path.clone())
            ),
            agent = Value::Text("This agent".to_owned()),
            person = Value::Text("the person".to_owned()),
        ))
        .message()
        .english(),
        _ => KnowledgeError::NotFound.message().english(),
    };
    KnowledgeMarkRefused {
        index,
        entry_id: Some(visible.id.to_string()),
        code: code.to_owned(),
        message,
    }
}

pub(super) async fn load_mark_summaries(
    tx: &DatabaseTransaction,
    ((tenant_id, space_id), caller, settings): ((Uuid, Uuid), &Caller, &LibrarySettings),
    marks_by_entry: &HashMap<Uuid, Vec<&mark::Model>>,
    parties: &HashMap<(Uuid, i64), VersionParty>,
) -> anyhow::Result<HashMap<(Uuid, i64), KnowledgeMarkSummary>> {
    if marks_by_entry.is_empty() {
        return Ok(HashMap::new());
    }
    let mark_ids: Vec<Uuid> = marks_by_entry
        .values()
        .flatten()
        .map(|row| row.id)
        .collect();
    let relays = load_mark_relay_map(tx, tenant_id, &mark_ids).await?;
    let agents = if relays.is_empty() {
        HashMap::new()
    } else {
        agent_names(tx, &[space_id]).await?
    };
    let show_not_me = !caller.is_agent();
    let not_me = if show_not_me {
        load_mark_not_me(tx, (tenant_id, caller, settings), &relays).await?
    } else {
        HashMap::new()
    };
    let people_ids: Vec<String> = marks_by_entry
        .values()
        .flatten()
        .map(|row| row.marked_by.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let people = people_names(tx, &tenant_id.to_string(), &people_ids).await?;
    let sm = MarkSummaryMeta {
        people: &people,
        agents: &agents,
        relays: &relays,
        not_me: &not_me,
        show_not_me,
    };
    let mut out = HashMap::new();
    for pair in parties.keys().copied() {
        if let Some(party) = parties.get(&pair)
            && let Some(entry_marks) = marks_by_entry.get(&pair.0)
            && let Some(summary) = latest_mark_summary(entry_marks, &sm, party, pair.1)
        {
            out.insert(pair, summary);
        }
    }
    Ok(out)
}

async fn load_mark_relay_map(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    mark_ids: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, relay::Model>> {
    Ok(RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant_id, mark_ids)
        .await?
        .into_iter()
        .filter(|row| row.tenant_id == tenant_id && row.operation == "up_to_date_knowledge")
        .map(|row| (row.id, row))
        .collect())
}

async fn load_mark_not_me(
    tx: &DatabaseTransaction,
    (tenant_id, caller, settings): (Uuid, &Caller, &LibrarySettings),
    relays: &HashMap<Uuid, relay::Model>,
) -> anyhow::Result<HashMap<Uuid, NotMe>> {
    let Some(reader) = stored_id(&caller.person_id) else {
        return Ok(HashMap::new());
    };
    let targets: Vec<DecisionTarget> = relays
        .values()
        .filter(|row| row.person_id == reader)
        .map(|row| DecisionTarget::KnowledgeMark { mark_id: row.id })
        .collect();
    if targets.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(Box::pin(read_not_me_states(
        tx, tenant_id, reader, &targets, settings,
    ))
    .await?
    .into_iter()
    .filter_map(|(target, read)| match (target, read) {
        (DecisionTarget::KnowledgeMark { mark_id }, NotMeRead::State(state)) => {
            Some((mark_id, *state))
        }
        _ => None,
    })
    .collect())
}

async fn attach_replay_mark_not_me(
    tx: &DatabaseTransaction,
    (tenant_id, caller, settings): (Uuid, &Caller, &LibrarySettings),
    readable: &[entry::Model],
    (marks_by_entry, rows): (&HashMap<Uuid, Vec<&mark::Model>>, &[outcome::Model]),
    summaries: &mut HashMap<(Uuid, i64), KnowledgeMarkSummary>,
) -> anyhow::Result<()> {
    let (Some(person_id), Some(agent_id)) = (stored_id(&caller.person_id), caller.agent_id())
    else {
        return Ok(());
    };
    let outcome_marks: HashMap<Uuid, Uuid> = rows
        .iter()
        .filter_map(|row| Some((row.entry_id?, row.mark_id?)))
        .collect();
    let mark_ids: Vec<Uuid> = outcome_marks.values().copied().collect();
    let relays = load_mark_relay_map(tx, tenant_id, &mark_ids).await?;
    for entry in readable {
        let Some(version) = entry.latest_version else {
            continue;
        };
        let Some(summary) = summaries.get_mut(&(entry.id, version)) else {
            continue;
        };
        let Some(&outcome_mark_id) = outcome_marks.get(&entry.id) else {
            continue;
        };
        let latest_id = marks_by_entry.get(&entry.id).and_then(|rows| {
            rows.iter()
                .filter(|item| item.version == version)
                .max_by_key(|item| (item.created_at, item.id))
                .map(|item| item.id)
        });
        if latest_id == Some(outcome_mark_id)
            && let Some(relay) = relays.get(&outcome_mark_id)
            && relay.person_id == person_id
            && relay.agent_id == agent_id
            && relay.voided_at.is_none()
        {
            summary.not_me = Some(Box::new(not_me_mark_entry(relay.id, entry, settings)));
        }
    }
    Ok(())
}

/// Entry metadata returned alongside a standing relayed Knowledge mark decision.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayedDecisionEntry {
    pub id: String,
    pub key: String,
    pub path: String,
    pub name: String,
}

/// One standing relayed Knowledge mark decision visible to the recording person's own agent.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayedDecisionItem {
    pub operation: String,
    pub not_me: NotMe,
    pub entry: RelayedDecisionEntry,
    pub version: i64,
    pub at: i64,
    pub relayed_by: KnowledgeMarkRelayAgent,
}

/// Lists standing relayed Knowledge mark decisions recorded for `caller`'s person in `space`.
pub async fn list_relayed_decisions(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
) -> Result<Page<RelayedDecisionItem>, KnowledgeError> {
    state
        .run_read(
            caller,
            "list_requests",
            CallTarget::Space(space),
            async |handle| {
                let tx = handle.transaction();
                if conceals_request_details(state, tx, caller).await? {
                    let error = shared_relay_refusal((state, tx), caller, None)
                        .await
                        .unwrap_or_else(|err| err);
                    return Err(map_relay_error(error, "invalid"));
                }
                let space_access =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let (tenant_id, space_id) = (space_access.space.tenant_id, space_access.space.id);
                let person_id = require_stored_id(&caller.person_id)?;
                let binding = cursor_binding(format!("relayed-decisions:{space_id}"), 1, caller);
                let after = decode_relayed_cursor(&binding, options.cursor.as_deref())?;
                let limit = options.page_size.max(1);
                let (items, next_raw) = load_relayed_decision_page(
                    (state, caller),
                    tx,
                    (tenant_id, space_id, person_id),
                    (after, limit),
                )
                .await?;
                let next_cursor = next_raw.map(|(at, id)| {
                    encode_keyset(
                        &binding,
                        SortKey::Text(at.timestamp_micros().to_string()),
                        id,
                    )
                });
                Ok(Page { items, next_cursor })
            },
        )
        .await
}

fn decode_relayed_cursor(
    binding: &lorebay_types::CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(DateTimeWithTimeZone, Uuid)>, KnowledgeError> {
    let Some(pos) = decode_keyset(binding, cursor, KnowledgeError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(raw) = pos.sort_key else {
        return Err(KnowledgeError::InvalidCursor);
    };
    let micros: i64 = raw.parse().map_err(|_| KnowledgeError::InvalidCursor)?;
    let at = DateTime::from_timestamp_micros(micros)
        .ok_or(KnowledgeError::InvalidCursor)?
        .fixed_offset();
    Ok(Some((at, pos.id)))
}

async fn load_relayed_decision_page(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    (mut after, limit): (Option<(DateTimeWithTimeZone, Uuid)>, u64),
) -> Result<
    (
        Vec<RelayedDecisionItem>,
        Option<(DateTimeWithTimeZone, Uuid)>,
    ),
    KnowledgeError,
> {
    let batch_size = limit.saturating_add(1);
    let target = usize::try_from(limit).unwrap_or(usize::MAX);
    let repo = RequestRelayRepository::builder().connection(tx).build();
    let agents = agent_names(tx, &[space_id]).await?;
    let mut out = Vec::new();
    let mut last_cursor = None;
    let mut has_more = false;
    loop {
        let relays = repo
            .standing_marks_for_person((tenant_id, space_id, person_id), after, batch_size)
            .await?;
        if relays.is_empty() {
            break;
        }
        let exhausted = (relays.len() as u64) < batch_size;
        let last_row = relays.last().map(|r| (r.created_at, r.id));
        let built =
            build_relayed_batch((state, caller), tx, (tenant_id, space_id), &relays, &agents)
                .await?;
        for (cursor, item) in built {
            if out.len() == target {
                has_more = true;
                break;
            }
            last_cursor = Some(cursor);
            out.push(item);
        }
        if has_more || exhausted {
            break;
        }
        after = last_row;
    }
    Ok((out, has_more.then_some(last_cursor).flatten()))
}

async fn build_relayed_batch(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (tenant_id, space_id): (Uuid, Uuid),
    relays: &[relay::Model],
    agents: &HashMap<Uuid, String>,
) -> Result<Vec<((DateTimeWithTimeZone, Uuid), RelayedDecisionItem)>, KnowledgeError> {
    let mark_ids: Vec<Uuid> = relays.iter().map(|row| row.id).collect();
    let marks: HashMap<Uuid, mark::Model> = KnowledgeMarkRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant_id, &mark_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let entry_ids: Vec<Uuid> = marks
        .values()
        .map(|row| row.knowledge_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let entries: HashMap<Uuid, entry::Model> =
        load_readable_space_entries((state, caller), tx, (tenant_id, space_id), &entry_ids)
            .await?
            .into_iter()
            .filter(|row| row.deleted_at.is_none())
            .map(|row| (row.id, row))
            .collect();
    Ok(relays
        .iter()
        .filter_map(|relay| build_relayed_item(relay, &marks, &entries, agents, state.settings()))
        .collect())
}

fn build_relayed_item(
    relay: &relay::Model,
    marks: &HashMap<Uuid, mark::Model>,
    entries: &HashMap<Uuid, entry::Model>,
    agents: &HashMap<Uuid, String>,
    settings: &LibrarySettings,
) -> Option<((DateTimeWithTimeZone, Uuid), RelayedDecisionItem)> {
    let mark = marks.get(&relay.id)?;
    let entry = entries.get(&mark.knowledge_id)?;
    let name = agents.get(&relay.agent_id).cloned().unwrap_or_default();
    Some((
        (relay.created_at, relay.id),
        RelayedDecisionItem::builder()
            .operation("up_to_date_knowledge")
            .not_me(not_me_mark_entry(relay.id, entry, settings))
            .entry(
                RelayedDecisionEntry::builder()
                    .id(entry.id.to_string())
                    .key(format_key(KeyKind::Knowledge, entry.number))
                    .path(entry.path.clone())
                    .name(display_name_or_derived(
                        &entry.path,
                        entry.display_name.as_deref(),
                        entry.derived_display_name.as_deref(),
                    ))
                    .build(),
            )
            .version(mark.version)
            .at(wire_time(relay.created_at))
            .relayed_by(
                KnowledgeMarkRelayAgent::builder()
                    .id(relay.agent_id.to_string())
                    .name(name)
                    .build(),
            )
            .build(),
    ))
}

pub(super) fn entry_mark_parties_map(
    entries: &[entry::Model],
    parties: &[VersionParty],
) -> HashMap<(Uuid, i64), VersionParty> {
    let mut out = HashMap::new();
    for (row, party) in entries.iter().zip(parties.iter()) {
        if let Some(version) = row.latest_version {
            out.insert((row.id, version), party.clone());
        }
    }
    out
}
