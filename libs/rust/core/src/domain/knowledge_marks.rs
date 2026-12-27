use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, NaiveDate, Utc};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::primary_key;
use super::key::{ItemRef, KeyKind, is_key_shaped};
use super::knowledge::{
    SpaceWriteLock, knowledge_write_entry, knowledge_write_space_with_lock, latest, named_entry,
    readable_entries,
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
use super::{KnowledgeEntry, KnowledgeError, KnowledgeTarget, PersonRequestPerson};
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
        let version = latest(write.transaction(), &entry).await?;
        let review_date = entry.review_date.map(|date| date.to_string());
        let mut named =
            named_entry((write.state(), caller), write.handle(), entry, version).await?;
        named.review_date = review_date;
        write.finish_without_record();
        return Ok(named);
    }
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
    let version = latest(write.transaction(), &updated).await?;
    let review_date = updated.review_date.map(|date| date.to_string());
    let mut named = named_entry((write.state(), caller), write.handle(), updated, version).await?;
    named.review_date = review_date;
    Ok(named)
}

struct PlannedMark {
    index: usize,
    entry: entry::Model,
    version: version::Model,
    mark: mark::Model,
    cleared: Vec<KnowledgeFlagCode>,
}

struct RefusedPlan {
    index: usize,
    entry_id: Option<Uuid>,
    error: KnowledgeError,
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
    let limit = u64::from(write.state().settings().core.pages.largest);
    if items.is_empty() || items.len() as u64 > limit {
        return Err(KnowledgeError::InvalidMarkBatch { limit });
    }
    let target_refs: Vec<&KnowledgeTarget> = items.iter().map(|item| &item.target).collect();
    let (space_id, role, locked) = knowledge_write_space_with_lock(
        write,
        caller,
        space,
        SpaceWriteLock::Share,
        async |tx, id, _| {
            Ok(KnowledgeRepository::builder()
                .connection(tx)
                .build()
                .lock_targets(id, &target_refs, &BTreeSet::new())
                .await?)
        },
    )
    .await?;
    let space_uuid = require_stored_id(&space_id)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let person_id = require_stored_id(&caller.person_id)?;
    let tx = write.transaction();
    let live_locked: Vec<entry::Model> = locked
        .into_iter()
        .filter(|row| row.deleted_at.is_none() && row.latest_version.is_some())
        .collect();
    let readable = readable_entries(write.state(), tx, Some(caller), live_locked).await?;
    let now = live_database_now(tx).await?;
    let (planned, refused) = plan_marks(
        tx,
        (tenant_id, space_uuid, person_id, role),
        (&items, &readable),
        now,
    )
    .await?;
    if planned.is_empty() {
        let first = refused
            .into_iter()
            .next()
            .map_or(KnowledgeError::NotFound, |item| item.error);
        return Err(first);
    }
    let run_id = persist_marks(
        write,
        &caller.tenant_id,
        (tenant_id, space_uuid),
        &planned,
        &refused,
        now,
    )
    .await?;
    build_batch_result(write, caller, run_id, planned, refused).await
}

async fn plan_marks(
    tx: &DatabaseTransaction,
    (tenant_id, space_id, person_id, role): (Uuid, Uuid, Uuid, SpaceRole),
    (items, readable): (&[KnowledgeMarkTarget], &[entry::Model]),
    now: DateTime<Utc>,
) -> Result<(Vec<PlannedMark>, Vec<RefusedPlan>), KnowledgeError> {
    let resolved = resolve_and_dedupe(items, readable)?;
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
    let parties = version_parties(tx, &sources).await?;
    let party_by_id: HashMap<Uuid, VersionParty> =
        pairs.iter().map(|(id, _)| *id).zip(parties).collect();
    let created_at = stored_time(now.timestamp_millis())?;
    let today_utc = now.date_naive();
    let mut planned = Vec::new();
    let mut refused = Vec::new();
    for (index, row, wanted_version) in resolved {
        let Some(entry) = row else {
            refused.push(RefusedPlan {
                index,
                entry_id: None,
                error: KnowledgeError::NotFound,
            });
            continue;
        };
        let current_version = entry.latest_version.unwrap_or(0);
        if current_version != wanted_version {
            refused.push(RefusedPlan {
                index,
                entry_id: Some(entry.id),
                error: KnowledgeError::VersionChanged { current_version },
            });
            continue;
        }
        let Some(version) = versions.get(&(entry.id, current_version)).cloned() else {
            refused.push(RefusedPlan {
                index,
                entry_id: None,
                error: KnowledgeError::NotFound,
            });
            continue;
        };
        let party = party_by_id.get(&entry.id).cloned().unwrap_or_default();
        let own_party = party.contains_person(person_id);
        if own_party && !matches!(role, SpaceRole::Owner | SpaceRole::Admin) {
            refused.push(RefusedPlan {
                index,
                entry_id: Some(entry.id),
                error: KnowledgeError::OwnVersionMark,
            });
            continue;
        }
        let cleared_review_date =
            overdue_review_date(&entry, &version, &marks, today_utc).is_some();
        let already_second_party =
            party.second_party || has_second_party_mark(&marks, entry.id, current_version);
        let cleared_changed = !own_party && !already_second_party;
        let mut cleared = Vec::new();
        if cleared_review_date {
            cleared.push(KnowledgeFlagCode::ReviewDatePassed);
        }
        if cleared_changed {
            cleared.push(KnowledgeFlagCode::ChangedSinceMarkedUpToDate);
        }
        let model = mark::Model {
            id: primary_key(),
            tenant_id,
            space_id,
            knowledge_id: entry.id,
            version: current_version,
            marked_by: person_id,
            own_party,
            review_date: entry.review_date,
            review_date_id: entry.review_date_id,
            cleared_review_date,
            cleared_changed,
            created_at,
        };
        planned.push(PlannedMark {
            index,
            entry,
            version,
            mark: model,
            cleared,
        });
    }
    Ok((planned, refused))
}

fn resolve_and_dedupe(
    items: &[KnowledgeMarkTarget],
    readable: &[entry::Model],
) -> Result<Vec<(usize, Option<entry::Model>, i64)>, KnowledgeError> {
    let mut seen_versions: HashMap<Uuid, i64> = HashMap::new();
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let found = match_locked(&item.target, readable);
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

fn match_locked(target: &KnowledgeTarget, readable: &[entry::Model]) -> Option<entry::Model> {
    if let Some(path) = &target.path {
        let lower = path.to_lowercase();
        return readable
            .iter()
            .find(|row| row.path_key.as_deref() == Some(lower.as_str()))
            .cloned();
    }
    let key = target.key.as_deref()?;
    if let Ok(id) = Uuid::parse_str(key) {
        return readable.iter().find(|row| row.id == id).cloned();
    }
    if is_key_shaped(KeyKind::Knowledge, key)
        && let ItemRef::Key(number) = ItemRef::parse(KeyKind::Knowledge, key)
    {
        return readable.iter().find(|row| row.number == number).cloned();
    }
    None
}

async fn persist_marks(
    write: &mut Write<'_>,
    caller_tenant: &str,
    (tenant_id, space_id): (Uuid, Uuid),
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
    let mut outcomes = Vec::with_capacity(planned.len() + refused.len());
    for item in planned {
        outcomes.push(
            outcome::Model {
                id: primary_key(),
                tenant_id,
                space_id,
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
        outcomes.push(
            outcome::Model {
                id: primary_key(),
                tenant_id,
                space_id,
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
    let repo = KnowledgeMarkRepository::builder()
        .connection(write.transaction())
        .build();
    repo.insert_many(mark_models).await?;
    repo.insert_outcomes(outcomes).await?;
    for item in planned {
        let mut refs = object_refs("knowledge", item.entry.id, Some(space_id));
        refs.version = Some(item.version.version);
        write.record_metadata(
            WriteOperation::UpToDateKnowledge,
            caller_tenant,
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
    let mut entries = Vec::with_capacity(planned.len());
    for item in planned {
        let entry = named_entry(
            (write.state(), caller),
            write.handle(),
            item.entry,
            item.version,
        )
        .await?;
        entries.push(KnowledgeMarkCleared {
            entry,
            cleared: item.cleared,
        });
    }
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

/// Rebuilds the exact answer of a committed mark-up-to-date call without repeating writes.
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
                let tenant_id = space_access.space.tenant_id;
                let tx = handle.transaction();
                let repo = KnowledgeMarkRepository::builder().connection(tx).build();
                let rows = repo.outcomes_for_run(tenant_id, run_id).await?;
                if rows.is_empty() {
                    return Err(KnowledgeError::NotFound);
                }
                let mark_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.mark_id).collect();
                let mark_rows = repo.by_ids(tenant_id, &mark_ids).await?;
                let marks_by_id: HashMap<Uuid, mark::Model> =
                    mark_rows.into_iter().map(|row| (row.id, row)).collect();
                let entry_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.entry_id).collect();
                let entry_rows = KnowledgeRepository::builder()
                    .connection(tx)
                    .build()
                    .by_ids(&entry_ids)
                    .await?;
                let readable = readable_entries(state, tx, Some(caller), entry_rows).await?;
                let readable_by_id: HashMap<Uuid, entry::Model> =
                    readable.into_iter().map(|row| (row.id, row)).collect();
                let pairs: Vec<(Uuid, i64)> = marks_by_id
                    .values()
                    .map(|item| (item.knowledge_id, item.version))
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
                let mut entries = Vec::new();
                let mut refused = Vec::new();
                let mut any_refused = false;
                for row in rows {
                    let index = usize::try_from(row.position).unwrap_or(0);
                    if let Some(mark_id) = row.mark_id {
                        let Some(mark) = marks_by_id.get(&mark_id) else {
                            continue;
                        };
                        let Some(entry) = readable_by_id.get(&mark.knowledge_id).cloned() else {
                            any_refused = true;
                            refused.push(KnowledgeMarkRefused {
                                index,
                                entry_id: None,
                                code: "not_found.generic".to_owned(),
                                message: KnowledgeError::NotFound.message().english(),
                            });
                            continue;
                        };
                        let Some(version) =
                            versions.get(&(mark.knowledge_id, mark.version)).cloned()
                        else {
                            continue;
                        };
                        let mut cleared = Vec::new();
                        if mark.cleared_review_date {
                            cleared.push(KnowledgeFlagCode::ReviewDatePassed);
                        }
                        if mark.cleared_changed {
                            cleared.push(KnowledgeFlagCode::ChangedSinceMarkedUpToDate);
                        }
                        let named = named_entry((state, caller), handle, entry, version).await?;
                        entries.push(KnowledgeMarkCleared {
                            entry: named,
                            cleared,
                        });
                    } else if let Some(code) = row.refusal_code {
                        any_refused = true;
                        let entry_id = row
                            .entry_id
                            .filter(|id| readable_by_id.contains_key(id))
                            .map(|id| id.to_string());
                        let message = refusal_message(&code);
                        refused.push(KnowledgeMarkRefused {
                            index,
                            entry_id,
                            code,
                            message,
                        });
                    }
                }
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
            },
        )
        .await
}

fn refusal_message(code: &str) -> String {
    match code {
        "access.role_not_allowed" => KnowledgeError::OwnVersionMark.message().english(),
        "knowledge.version_changed" => KnowledgeError::VersionChanged { current_version: 0 }
            .message()
            .english(),
        _ => KnowledgeError::NotFound.message().english(),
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
