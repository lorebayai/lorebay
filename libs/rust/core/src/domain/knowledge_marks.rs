use std::collections::{BTreeSet, HashMap};
use std::slice::from_ref;

use chrono::{DateTime, NaiveDate, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::primary_key;
use super::knowledge::{
    SpaceWriteLock, knowledge_write_entry, knowledge_write_space_with_lock, latest,
    named_entries_bulk, named_entry, readable_entries, readable_entry,
};
use super::knowledge_flags::{KnowledgeFlagCode, review_passed};
use super::knowledge_provenance::{
    KnowledgeMarkSummary, ProvenanceSource, VersionParty, version_parties,
};
use super::people::people_names;
use super::person_request_list::own_party_approval_mark;
use super::request_decide::live_database_now;
use super::space_access::{SpaceAccessError, SpaceRole, WRITE_ROLES, check_space};
use super::stored::{require_stored_id, stored_time, wire_time};
use super::{
    KnowledgeEntry, KnowledgeError, KnowledgeInputError, KnowledgeTarget, PersonRequestPerson,
};
use crate::entity::{
    space_knowledge as entry, space_knowledge_mark as mark,
    space_knowledge_mark_outcome as outcome, space_knowledge_version as version,
};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{KnowledgeMarkRepository, KnowledgeRepository, KnowledgeVersionRepository};
use crate::{CallTarget, Caller, LibraryState, Write, WriteOperation};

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

/// Returns the overdue review date for `entry` at `version`, if the flag is currently raised.
pub(super) fn overdue_review_date(
    row: &entry::Model,
    version: &version::Model,
    marks: &[mark::Model],
    today_utc: NaiveDate,
) -> Option<NaiveDate> {
    let date = row.review_date?;
    let date_version = row.review_date_version?;
    let date_id = row.review_date_id?;
    let changed_day = (version.version > date_version).then(|| version.created_at.date_naive());
    let marked_on_or_after = marks.iter().any(|item| {
        item.knowledge_id == row.id
            && item.review_date_id == Some(date_id)
            && item.created_at.date_naive() >= date
    });
    review_passed(date, today_utc, changed_day, marked_on_or_after).then_some(date)
}

/// Returns whether `marks` holds a second-party mark on `(knowledge_id, version)`.
pub(super) fn has_second_party_mark(
    marks: &[mark::Model],
    knowledge_id: Uuid,
    version: i64,
) -> bool {
    marks
        .iter()
        .any(|item| item.knowledge_id == knowledge_id && item.version == version && !item.own_party)
}

/// Builds the latest `marked_up_to_date` summary for one version from loaded mark rows.
pub(super) fn latest_mark_summary(
    marks: &[mark::Model],
    people: &HashMap<String, String>,
    party: &VersionParty,
    (knowledge_id, version): (Uuid, i64),
) -> Option<KnowledgeMarkSummary> {
    let latest = marks
        .iter()
        .filter(|item| item.knowledge_id == knowledge_id && item.version == version)
        .max_by_key(|item| (item.created_at, item.id))?;
    let by_id = latest.marked_by.to_string();
    let by_name = people.get(&by_id)?.clone();
    let own_party_mark = latest
        .own_party
        .then(|| own_party_approval_mark(&by_name, party.person_has_agent(latest.marked_by)));
    Some(KnowledgeMarkSummary {
        by: PersonRequestPerson {
            id: by_id,
            name: by_name,
        },
        at: wire_time(latest.created_at),
        own_party_mark,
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
                caller.person()?;
                let repo = KnowledgeRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let mut found = Vec::with_capacity(targets.len());
                for target in targets {
                    let row = readable_entry(
                        &repo,
                        &caller.tenant_id,
                        &space_access.space.id.to_string(),
                        target,
                        caller,
                    )
                    .await?
                    .filter(|row| row.deleted_at.is_none() && row.latest_version.is_some());
                    let id = match row {
                        Some(entry) => {
                            readable_entries(state, handle.transaction(), Some(caller), vec![entry])
                                .await?
                                .into_iter()
                                .next()
                                .map(|entry| entry.id)
                        }
                        None => None,
                    };
                    found.push(id);
                }
                Ok(found)
            },
        )
        .await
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
    role: SpaceRole,
}

struct LoadedMarkState {
    versions: HashMap<(Uuid, i64), version::Model>,
    marks: Vec<mark::Model>,
    parties: HashMap<Uuid, VersionParty>,
}

/// Marks one or several Knowledge entries up to date without changing their content.
pub async fn mark_knowledge_up_to_date(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    items: Vec<KnowledgeMarkTarget>,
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
    let scope = MarkScope {
        caller_tenant: caller.tenant_id.clone(),
        tenant_id: require_stored_id(&caller.tenant_id)?,
        space_id: require_stored_id(&space_id)?,
        person_id: require_stored_id(&caller.person_id)?,
        role,
    };
    let live: Vec<entry::Model> = locked
        .into_iter()
        .filter(|row| row.deleted_at.is_none() && row.latest_version.is_some())
        .collect();
    let readable = readable_entries(write.state(), write.transaction(), Some(caller), live).await?;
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
    let run_id = persist_marks(write, &scope, &planned, &refused, now).await?;
    build_batch_result(write, caller, run_id, planned, refused).await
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
    knowledge_write_space_with_lock(
        write,
        caller,
        space,
        SpaceWriteLock::Share,
        async |tx, id, _| {
            let tenant_id = require_stored_id(&caller.tenant_id)?;
            let space_id = require_stored_id(id)?;
            let repo = KnowledgeRepository::builder().connection(tx).build();
            let mut resolved_ids = Vec::with_capacity(items.len());
            for item in items {
                let resolved = match item.resolved_id {
                    Some(id) => id,
                    None => readable_entry(&repo, &caller.tenant_id, id, &item.target, caller)
                        .await?
                        .filter(|row| row.deleted_at.is_none() && row.latest_version.is_some())
                        .map(|row| row.id),
                };
                resolved_ids.push(resolved);
            }
            let ids: BTreeSet<Uuid> = resolved_ids.iter().copied().flatten().collect();
            let locked = repo.lock_space_ids(tenant_id, space_id, &ids).await?;
            Ok((resolved_ids, locked))
        },
    )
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
        marks,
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
    let cleared_review_date =
        overdue_review_date(entry, version, &state.marks, now.date_naive()).is_some();
    let current_version = entry.latest_version.unwrap_or(0);
    let cleared_changed = !own_party
        && !(party.second_party || has_second_party_mark(&state.marks, entry.id, current_version));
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
    scope: &MarkScope,
    planned: &[PlannedMark],
    refused: &[RefusedPlan],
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
    for item in planned {
        let mut refs = object_refs("knowledge", item.entry.id, Some(scope.space_id));
        refs.version = Some(item.version.version);
        write.record_metadata(
            WriteOperation::UpToDateKnowledge,
            &scope.caller_tenant,
            vec![refs],
            [
                ("relayed".to_owned(), json!(false)),
                ("mark_id".to_owned(), json!(item.mark.id.to_string())),
                ("version".to_owned(), json!(item.version.version)),
                ("own_party".to_owned(), json!(item.mark.own_party)),
            ]
            .into_iter()
            .collect(),
        );
    }
    Ok(run_id)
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
                refusal_code: Some(item.error.code().to_owned()),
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
    planned: Vec<PlannedMark>,
    refused: Vec<RefusedPlan>,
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
    let (pairs, meta): (Vec<_>, Vec<_>) = planned
        .into_iter()
        .map(|item| {
            let summary = latest_mark_summary(
                from_ref(&item.mark),
                &people,
                &item.party,
                (item.entry.id, item.version.version),
            );
            ((item.entry, item.version), (item.cleared, summary))
        })
        .unzip();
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
            code: item.error.code().to_owned(),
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
                caller.person()?;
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
    let (versions, summaries) =
        load_current_versions_and_summaries(&repo, tx, tenant_id, &readable, &entry_ids).await?;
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
    repo: &KnowledgeMarkRepository<'_, DatabaseTransaction>,
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    readable: &[entry::Model],
    entry_ids: &[Uuid],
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
    let summaries = load_mark_summaries(
        tx,
        tenant_id,
        &all_marks,
        &entry_mark_parties_map(readable, &parties),
    )
    .await?;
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
    let visible = raw_entry_id.and_then(|id| readable.get(&id));
    if code == "knowledge.version_changed" {
        return match visible.and_then(|entry| entry.latest_version) {
            Some(current_version) => KnowledgeMarkRefused {
                index,
                entry_id: raw_entry_id.map(|id| id.to_string()),
                code: code.to_owned(),
                message: KnowledgeError::VersionChanged { current_version }
                    .message()
                    .english(),
            },
            None => missing_refusal(index),
        };
    }
    let message = match code {
        "access.role_not_allowed" => KnowledgeError::OwnVersionMark.message().english(),
        _ => KnowledgeError::NotFound.message().english(),
    };
    KnowledgeMarkRefused {
        index,
        entry_id: visible.map(|entry| entry.id.to_string()),
        code: code.to_owned(),
        message,
    }
}

pub(super) async fn load_mark_summaries(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    marks: &[mark::Model],
    parties: &HashMap<(Uuid, i64), VersionParty>,
) -> anyhow::Result<HashMap<(Uuid, i64), KnowledgeMarkSummary>> {
    if marks.is_empty() {
        return Ok(HashMap::new());
    }
    let people_ids: BTreeSet<String> = marks.iter().map(|row| row.marked_by.to_string()).collect();
    let ids: Vec<String> = people_ids.into_iter().collect();
    let people = people_names(tx, &tenant_id.to_string(), &ids).await?;
    let mut out = HashMap::new();
    for pair in parties.keys().copied() {
        if let Some(party) = parties.get(&pair)
            && let Some(summary) = latest_mark_summary(marks, &people, party, pair)
        {
            out.insert(pair, summary);
        }
    }
    Ok(out)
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
