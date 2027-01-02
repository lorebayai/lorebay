use std::collections::{BTreeMap, HashMap, HashSet};
use std::iter::once;
use std::slice::from_ref;

use lorebay_types::{SortKey, sha256_hex};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names_for_caller, former_person_name};
use super::id::primary_key;
use super::key::{KeyKind, format_key};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::names_and_former;
use super::task_marks::{add_agent_marks, result_slots};
use super::task_passages::ResolvedPassage;
use super::task_result_sections::{
    ConfidenceLevel, OpenNoteInput, PreparedResultSections, ResultConfidence,
    ResultDeliverableTombstone, char_count, check_section_limit, decision_matches,
    empty_sections_for, insert_decisions, insert_open_notes, load_decisions_for_results,
    load_deliverables_for_results, load_open_notes_for_results, open_note_matches, place_passages,
    resolve_decision_checkpoints, resolve_open_note_checkpoints, resolve_verified_checkpoints,
    snapshot_deliverables, verified_matches,
};
use super::task_review::{
    TaskReviewState, append_used_by, delivered_review_words, unreviewed_to_review_words,
};
use super::task_verdicts::{TaskVerdict, VerdictResultMeta, build_verdicts_by_result};
use super::task_verified::{VerifiedItem, insert_verified_items, load_verified_for_results};
use super::tasks::task_in_space;
use super::{
    AgentMark, Checkpoint, CheckpointResult, CheckpointResultAdded, Page, PageOptions,
    ResultSection, TaskError, TaskResult, TaskTextError,
};
use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::{
    space_person_request, space_task, space_task_result, space_task_result_decision,
    space_task_result_open_note, space_task_verified_item,
};
use crate::repository::{
    CheckpointRepository, PersonRequestRepository, RESULT_BATCH, RequestRelayRepository,
    TaskResultDecisionRepository, TaskResultDeliverableRepository, TaskResultOpenNoteRepository,
    TaskResultRepository, TaskVerdictRepository, TaskVerifiedItemRepository,
    TaskVerifiedOutcomeRepository,
};
use crate::search_text::folded_text;
use crate::{
    AgentFile, AgentIdentity, Allowance, CallContext, CallOperation, CallTarget, Caller,
    LibraryState, OperationHandle, ResultDeliverable, TargetKind, TextSettings, check_changed,
    check_length, fold_letters,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskResultVersion {
    pub version: i64,
    pub result: TaskResult,
    pub review: TaskReviewState,
    pub review_words: String,
    pub review_revision: i64,
    #[builder(default = None)]
    pub used_by: Option<AgentIdentity>,
    pub verdicts: Vec<TaskVerdict>,
    pub person: String,
    pub person_id: String,
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person_former: bool,
    pub agent_id: String,
    pub agent_name: String,
    #[builder(default = None)]
    #[serde(skip)]
    pub agent_mark: Option<Box<AgentMark>>,
    pub created_at: i64,
}

pub async fn read_task_results(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
    options: PageOptions,
) -> Result<Page<TaskResultVersion>, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Space(space),
            async |handle| {
                let task = task_in_space(handle, caller, space, key).await?;
                let mut page = result_page(handle, (state, caller), &task, options).await?;
                filter_task_files(
                    (state, caller),
                    handle,
                    &task.space_id.to_string(),
                    &mut Vec::new(),
                    page.items.iter_mut().map(|version| &mut version.result),
                )
                .await?;
                let slots = page.items.iter_mut().flat_map(result_slots).collect();
                add_agent_marks(state, handle.transaction(), &caller.tenant_id, slots).await?;
                Ok(page)
            },
        )
        .await
}

type PriorResult<'a> = (
    &'a space_task_result::Model,
    &'a [space_task_result_decision::Model],
    &'a [space_task_verified_item::Model],
    &'a [space_task_result_open_note::Model],
);

pub(super) async fn filter_task_files<'a>(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space: &str,
    files: &mut Vec<AgentFile>,
    results: impl Iterator<Item = &'a mut TaskResult>,
) -> Result<(), TaskError> {
    let mut results = results.collect::<Vec<_>>();
    let mut ids: HashSet<_> = files.iter().map(|file| file.id.clone()).collect();
    for result in &results {
        ids.extend(result.deliverables.iter().filter_map(|entry| match entry {
            ResultDeliverable::File(file) => Some(file.file.id.clone()),
            ResultDeliverable::Tombstone(_) => None,
        }));
        let passages = result.open.iter().filter_map(|note| note.passage.as_ref());
        ids.extend(passages.map(|passage| passage.file.id.clone()));
    }
    if ids.is_empty() {
        return Ok(());
    }
    let ids = ids.into_iter().collect::<Vec<_>>();
    let calls = once(CallTarget::Space(space))
        .chain(
            ids.iter()
                .map(|id| CallTarget::Object(TargetKind::File, id)),
        )
        .map(|target| {
            CallContext::builder()
                .caller(caller)
                .operation(CallOperation::Read("get_file"))
                .target(target)
                .build()
        })
        .collect::<Vec<_>>();
    let tx = handle.transaction();
    let mut answers = Vec::with_capacity(calls.len());
    for batch in calls.chunks(RESULT_BATCH) {
        answers.extend(state.allow_caller_policy_batch(tx, batch).await?);
    }
    let space_allowed = matches!(answers.first(), Some(Allowance::Allowed));
    let allowed = ids
        .into_iter()
        .zip(answers.into_iter().skip(1))
        .filter_map(|(id, answer)| {
            (space_allowed && matches!(answer, Allowance::Allowed)).then_some(id)
        })
        .collect::<HashSet<_>>();
    files.retain(|file| allowed.contains(&file.id));
    for result in &mut results {
        result.deliverables.retain(|entry| match entry {
            ResultDeliverable::File(file) => allowed.contains(&file.file.id),
            ResultDeliverable::Tombstone(_) => true,
        });
        result.empty_sections = empty_sections_for(result);
        for note in &mut result.open {
            note.passage = note
                .passage
                .take()
                .filter(|passage| allowed.contains(&passage.file.id));
        }
    }
    Ok(())
}

pub(super) async fn upsert_draft_result(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    (prepared, resolved_passages, limits): (
        PreparedResultSections,
        Vec<Option<ResolvedPassage>>,
        &crate::TextSettings,
    ),
    now: i64,
) -> Result<(), TaskError> {
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let key = format_key(KeyKind::Task, task.number);
    let created_at = stored_time(now.max(wire_time(task.last_activity_at)))?;
    let latest_cp = CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .latest_id_for_task(task.id)
        .await?;
    let replacement = (
        &prepared,
        latest_cp,
        created_at,
        limits,
        key.as_str(),
        &resolved_passages[..],
    );
    let (result_id, decision_cps, verified_cps, open_cps) =
        match result_repo.by_task_version(task.id, 0).await? {
            Some(existing) => {
                replace_existing_draft(transaction, caller, existing, replacement).await?
            }
            None => {
                check_result_lengths((&prepared, &resolved_passages), None, limits, &key)?;
                let inserted =
                    insert_draft_row(transaction, caller, task, &prepared, created_at).await?;
                (
                    inserted.id,
                    vec![latest_cp; prepared.decisions.len()],
                    vec![latest_cp; prepared.verified.len()],
                    vec![latest_cp; prepared.open.len()],
                )
            }
        };
    let decisions = prepared.decisions.into_iter().zip(decision_cps).collect();
    let verified = prepared.verified.into_iter().zip(verified_cps).collect();
    let open = prepared
        .open
        .into_iter()
        .zip(open_cps)
        .zip(resolved_passages)
        .map(|((item, checkpoint_id), resolved)| (item, checkpoint_id, resolved))
        .collect();
    let target = (task.tenant_id, result_id);
    insert_decisions(transaction, target, decisions, created_at).await?;
    insert_verified_items(transaction, target, verified, created_at).await?;
    insert_open_notes(transaction, target, open, created_at).await?;
    Ok(())
}

pub(super) async fn promote_draft_to_done(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<Uuid, TaskError> {
    let headline = task
        .result_headline
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Done task missing result headline"))?;
    let created_at = task
        .ended_at
        .ok_or_else(|| anyhow::anyhow!("Done task missing finish time"))?;
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let result_id = if let Some(draft) = result_repo.by_task_version(task.id, 0).await? {
        let mut active = draft.into_active_model();
        active.version = Set(task.result_version);
        active.headline = Set(Some(headline));
        active.person_id = Set(require_stored_id(&caller.person_id)?);
        active.agent_id = Set(require_stored_id(caller.agent()?)?);
        active.no_reviewer_yet = Set(false);
        active.created_at = Set(created_at);
        active.updated_at = Set(created_at);
        result_repo.update(active).await?.id
    } else {
        result_repo
            .insert(space_task_result::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(task.tenant_id),
                task_id: Set(task.id),
                version: Set(task.result_version),
                text_folded: Set(Some(fold_letters(&headline))),
                headline: Set(Some(headline)),
                next: Set(None),
                confidence_level: Set(None),
                confidence_reason: Set(None),
                person_id: Set(require_stored_id(&caller.person_id)?),
                agent_id: Set(require_stored_id(caller.agent()?)?),
                no_reviewer_yet: Set(false),
                review_state: Set("unreviewed".to_owned()),
                review_changed_at: Set(None),
                used_by_agent_id: Set(None),
                used_at: Set(None),
                checkpoint_id: Set(None),
                created_at: Set(created_at),
                updated_at: Set(created_at),
            })
            .await?
            .id
    };
    promote_done_files(transaction, task, result_id, created_at).await?;
    Ok(result_id)
}

async fn promote_done_files(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    result_id: Uuid,
    created_at: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    let (versions, file_numbers) =
        snapshot_deliverables(transaction, task, result_id, created_at).await?;
    bind_verified_evidence(transaction, task.tenant_id, result_id, &file_numbers).await?;
    let files = crate::repository::AgentFileVersionRepository::builder()
        .connection(transaction)
        .build();
    files
        .promote_task_drafts_to_final(task.id, &versions)
        .await?;
    files
        .promote_person_task_drafts((task.tenant_id, task.space_id, task.id))
        .await?;
    Ok(())
}

pub(super) async fn delete_results_for_task(
    transaction: &DatabaseTransaction,
    task_id: Uuid,
    now: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    let verdicts = TaskVerdictRepository::builder()
        .connection(transaction)
        .build();
    verdicts.clear_decline_of(task_id, now).await?;
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let result_ids = result_repo.ids_for_task(task_id).await?;
    if result_ids.is_empty() {
        return Ok(());
    }
    RequestRelayRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    verdicts.delete_for_results(&result_ids).await?;
    let item_repo = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build();
    let item_ids = item_repo.ids_for_results(&result_ids).await?;
    TaskVerifiedOutcomeRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_items(&item_ids)
        .await?;
    item_repo.delete_for_results(&result_ids).await?;
    TaskResultDecisionRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    TaskResultOpenNoteRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    TaskResultDeliverableRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    result_repo.delete_for_task(task_id).await?;
    Ok(())
}

pub(super) async fn result_page(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    task: &space_task::Model,
    options: PageOptions,
) -> Result<Page<TaskResultVersion>, TaskError> {
    options.validate(state.settings().core.pages.largest)?;
    let binding = cursor_binding(
        format!("task-results:{}", sha256_hex(&task.id.to_string())),
        1,
        caller,
    );
    let before = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        TaskError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Integer(version) if version > 0 => Some(version),
            _ => return Err(TaskError::InvalidCursor),
        },
        None => None,
    };
    let mut rows = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .list(&task.id.to_string(), before, options.page_size + 1)
        .await?;
    let has_more = rows.len() > options.page_size as usize;
    rows.truncate(options.page_size as usize);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_keyset(&binding, SortKey::Integer(row.version), row.id));
    let items = build_result_versions(handle, (state, caller), task, rows).await?;
    Ok(Page { items, next_cursor })
}

pub(super) async fn hydrate_task_results<C: ConnectionTrait>(
    connection: &C,
    (caller, settings): (&Caller, &crate::LibrarySettings),
    task: &space_task::Model,
    rows: &[space_task_result::Model],
    preloaded_agents: Option<&HashMap<Uuid, String>>,
) -> Result<HashMap<Uuid, TaskResult>, TaskError> {
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let owned_agents;
    let agents = match preloaded_agents {
        Some(map) => map,
        None => {
            owned_agents = agent_names_for_caller(connection, &[task.space_id], caller).await?;
            &owned_agents
        }
    };
    let task_numbers = HashMap::from([(task.id, task.number)]);
    hydrate_results_for_tasks(
        connection,
        (&caller.tenant_id, task.space_id, Some(caller)),
        (&task_numbers, agents, settings),
        rows,
        |_, _, _| {},
    )
    .await
}

pub(super) async fn hydrate_results_for_tasks<C: ConnectionTrait>(
    connection: &C,
    (tenant_id, space_id, reader): (&str, Uuid, Option<&Caller>),
    (task_numbers, agents, settings): (
        &HashMap<Uuid, i64>,
        &HashMap<Uuid, String>,
        &crate::LibrarySettings,
    ),
    rows: &[space_task_result::Model],
    note_file: impl FnMut(Uuid, Uuid, Option<Uuid>),
) -> Result<HashMap<Uuid, TaskResult>, TaskError> {
    let result_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut deliverables = load_deliverables_for_results(
        connection,
        (tenant_id, space_id, reader),
        (task_numbers, agents, settings),
        rows,
        note_file,
    )
    .await?;
    let mut decisions = load_decisions_for_results(connection, &result_ids).await?;
    let mut verified = load_verified_for_results(
        connection,
        (tenant_id, reader),
        space_id,
        rows,
        Some(agents),
    )
    .await?;
    let mut open_notes = load_open_notes_for_results(connection, &result_ids).await?;
    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        let confidence = match (&row.confidence_level, &row.confidence_reason) {
            (Some(level), Some(reason)) => Some(ResultConfidence {
                level: ConfidenceLevel::try_from(level.as_str())?,
                reason: reason.clone(),
            }),
            _ => None,
        };
        let (verified_items, verified_count) = verified.remove(&row.id).unwrap_or_default();
        let row_deliverables = deliverables.remove(&row.id).unwrap_or_default();
        let verified_items = attach_verified_tombstones(verified_items, &row_deliverables);
        let open = place_passages(
            open_notes.remove(&row.id).unwrap_or_default(),
            &row_deliverables,
        );
        let result = TaskResult {
            headline: row.headline.clone(),
            deliverables: row_deliverables,
            decisions: decisions.remove(&row.id).unwrap_or_default(),
            verified: verified_items,
            verified_count,
            open,
            next: row.next.clone(),
            confidence,
            empty_sections: Vec::new(),
        }
        .with_empty_sections();
        map.insert(row.id, result);
    }
    Ok(map)
}

async fn replace_existing_draft(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    existing: space_task_result::Model,
    (prepared, latest_cp, created_at, limits, key, passages): (
        &PreparedResultSections,
        Option<Uuid>,
        DateTimeWithTimeZone,
        &crate::TextSettings,
        &str,
        &[Option<ResolvedPassage>],
    ),
) -> Result<
    (
        Uuid,
        Vec<Option<Uuid>>,
        Vec<Option<Uuid>>,
        Vec<Option<Uuid>>,
    ),
    TaskError,
> {
    let id = existing.id;
    let id_slice = from_ref(&id);
    let decision_repo = TaskResultDecisionRepository::builder()
        .connection(transaction)
        .build();
    let verified_repo = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build();
    let open_repo = TaskResultOpenNoteRepository::builder()
        .connection(transaction)
        .build();
    let prior_decisions = decision_repo.for_results(id_slice).await?;
    let prior_verified = verified_repo.for_results(id_slice).await?;
    let prior_open = open_repo.for_results(id_slice).await?;
    check_result_lengths(
        (prepared, passages),
        Some((&existing, &prior_decisions, &prior_verified, &prior_open)),
        limits,
        key,
    )?;
    let decision_cps =
        resolve_decision_checkpoints(&prepared.decisions, &prior_decisions, latest_cp);
    let verified_cps = resolve_verified_checkpoints(&prepared.verified, &prior_verified, latest_cp);
    let open_cps = resolve_open_note_checkpoints(&prepared.open, &prior_open, latest_cp);
    decision_repo.delete_for_results(id_slice).await?;
    verified_repo.delete_for_results(id_slice).await?;
    open_repo.delete_for_results(id_slice).await?;
    let (confidence_level, confidence_reason) = confidence_columns(&prepared.confidence);
    let mut active = existing.into_active_model();
    active.headline = Set(prepared.headline.clone());
    active.next = Set(prepared.next.clone());
    active.confidence_level = Set(confidence_level);
    active.confidence_reason = Set(confidence_reason);
    active.person_id = Set(require_stored_id(&caller.person_id)?);
    active.agent_id = Set(require_stored_id(caller.agent()?)?);
    active.created_at = Set(created_at);
    active.updated_at = Set(created_at);
    TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .update(active)
        .await?;
    Ok((id, decision_cps, verified_cps, open_cps))
}

async fn insert_draft_row(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    prepared: &PreparedResultSections,
    created_at: DateTimeWithTimeZone,
) -> Result<space_task_result::Model, TaskError> {
    let (confidence_level, confidence_reason) = confidence_columns(&prepared.confidence);
    let text_folded = folded_text([
        prepared.headline.as_deref(),
        prepared.next.as_deref(),
        confidence_reason.as_deref(),
    ]);
    Ok(TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .insert(space_task_result::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(task.tenant_id),
            task_id: Set(task.id),
            version: Set(0),
            headline: Set(prepared.headline.clone()),
            next: Set(prepared.next.clone()),
            confidence_level: Set(confidence_level),
            confidence_reason: Set(confidence_reason),
            text_folded: Set(Some(text_folded)),
            person_id: Set(require_stored_id(&caller.person_id)?),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            no_reviewer_yet: Set(false),
            review_state: Set("unreviewed".to_owned()),
            review_changed_at: Set(None),
            used_by_agent_id: Set(None),
            used_at: Set(None),
            checkpoint_id: Set(None),
            created_at: Set(created_at),
            updated_at: Set(created_at),
        })
        .await?)
}

pub(super) async fn snapshot_draft(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    checkpoint_id: Uuid,
) -> Result<(), TaskError> {
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let draft = result_repo
        .by_task_version(task.id, 0)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing draft task result for snapshot"))?;
    let snapshot_id = primary_key();
    result_repo
        .insert(space_task_result::ActiveModel {
            id: Set(snapshot_id),
            tenant_id: Set(draft.tenant_id),
            task_id: Set(draft.task_id),
            version: Set(0),
            headline: Set(draft.headline),
            next: Set(draft.next),
            confidence_level: Set(draft.confidence_level),
            confidence_reason: Set(draft.confidence_reason),
            text_folded: Set(None),
            person_id: Set(draft.person_id),
            agent_id: Set(draft.agent_id),
            no_reviewer_yet: Set(false),
            review_state: Set("unreviewed".to_owned()),
            review_changed_at: Set(None),
            used_by_agent_id: Set(None),
            used_at: Set(None),
            checkpoint_id: Set(Some(checkpoint_id)),
            created_at: Set(draft.created_at),
            updated_at: Set(draft.updated_at),
        })
        .await?;
    let draft_slice = from_ref(&draft.id);
    let (_, file_numbers) =
        snapshot_deliverables(transaction, task, snapshot_id, draft.created_at).await?;
    copy_snapshot_sections(transaction, draft_slice, snapshot_id, &file_numbers).await?;
    Ok(())
}

async fn copy_snapshot_sections(
    transaction: &DatabaseTransaction,
    draft_id: &[Uuid],
    snapshot_id: Uuid,
    file_numbers: &HashMap<Uuid, i64>,
) -> Result<(), TaskError> {
    copy_snapshot_decisions(transaction, draft_id, snapshot_id).await?;
    copy_snapshot_verified(transaction, draft_id, snapshot_id, file_numbers).await?;
    copy_snapshot_open_notes(transaction, draft_id, snapshot_id).await?;
    Ok(())
}

async fn copy_snapshot_decisions(
    transaction: &DatabaseTransaction,
    draft_id: &[Uuid],
    snapshot_id: Uuid,
) -> Result<(), TaskError> {
    let repo = TaskResultDecisionRepository::builder()
        .connection(transaction)
        .build();
    let models = repo
        .for_results(draft_id)
        .await?
        .into_iter()
        .map(|row| space_task_result_decision::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            task_result_id: Set(snapshot_id),
            number: Set(row.number),
            choice: Set(row.choice),
            reason: Set(row.reason),
            alternatives_ruled_out: Set(row.alternatives_ruled_out),
            dead_ends: Set(row.dead_ends),
            text_folded: Set(None),
            checkpoint_id: Set(row.checkpoint_id),
            created_at: Set(row.created_at),
        })
        .collect();
    repo.insert_many(models).await?;
    Ok(())
}

async fn copy_snapshot_verified(
    transaction: &DatabaseTransaction,
    draft_id: &[Uuid],
    snapshot_id: Uuid,
    file_numbers: &HashMap<Uuid, i64>,
) -> Result<(), TaskError> {
    let repo = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build();
    let models = repo
        .for_results(draft_id)
        .await?
        .into_iter()
        .map(|row| {
            let evidence_file_number = row
                .evidence_file_number
                .or_else(|| evidence_file_number(row.evidence.as_deref(), file_numbers));
            space_task_verified_item::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(row.tenant_id),
                task_result_id: Set(snapshot_id),
                number: Set(row.number),
                what: Set(row.what),
                agent_outcome: Set(row.agent_outcome),
                evidence: Set(row.evidence),
                evidence_file_number: Set(evidence_file_number),
                text_folded: Set(None),
                checkpoint_id: Set(row.checkpoint_id),
                created_at: Set(row.created_at),
            }
        })
        .collect();
    repo.insert_many(models).await?;
    Ok(())
}

async fn bind_verified_evidence(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    result_id: Uuid,
    file_numbers: &HashMap<Uuid, i64>,
) -> Result<(), TaskError> {
    if file_numbers.is_empty() {
        return Ok(());
    }
    let repo = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build();
    let mut bindings: BTreeMap<i64, Vec<Uuid>> = BTreeMap::new();
    for row in repo.for_results(from_ref(&result_id)).await? {
        if row.evidence_file_number.is_some() {
            continue;
        }
        if let Some(number) = evidence_file_number(row.evidence.as_deref(), file_numbers) {
            bindings.entry(number).or_default().push(row.id);
        }
    }
    if !bindings.is_empty() {
        repo.set_evidence_file_numbers(tenant_id, bindings).await?;
    }
    Ok(())
}

fn evidence_file_number(evidence: Option<&str>, file_numbers: &HashMap<Uuid, i64>) -> Option<i64> {
    let id = Uuid::parse_str(evidence?.trim()).ok()?;
    file_numbers.get(&id).copied()
}

fn attach_verified_tombstones(
    mut items: Vec<VerifiedItem>,
    deliverables: &[ResultDeliverable],
) -> Vec<VerifiedItem> {
    let tombstones: HashMap<&str, &ResultDeliverableTombstone> = deliverables
        .iter()
        .filter_map(|item| match item {
            ResultDeliverable::Tombstone(tombstone) => Some((tombstone.key.as_str(), tombstone)),
            ResultDeliverable::File(_) => None,
        })
        .collect();
    for item in &mut items {
        if let Some(key) = item.evidence_file_key.as_deref()
            && let Some(tombstone) = tombstones.get(key)
        {
            let mut copy = (*tombstone).clone();
            copy.newer = None;
            item.evidence_tombstone = Some(copy);
        }
    }
    items
}

async fn copy_snapshot_open_notes(
    transaction: &DatabaseTransaction,
    draft_id: &[Uuid],
    snapshot_id: Uuid,
) -> Result<(), TaskError> {
    let repo = TaskResultOpenNoteRepository::builder()
        .connection(transaction)
        .build();
    let models = repo
        .for_results(draft_id)
        .await?
        .into_iter()
        .map(|row| space_task_result_open_note::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            task_result_id: Set(snapshot_id),
            number: Set(row.number),
            kind: Set(row.kind),
            text: Set(row.text),
            if_happens: Set(row.if_happens),
            text_folded: Set(None),
            passage_file_id: Set(row.passage_file_id),
            passage_version: Set(row.passage_version),
            passage_start: Set(row.passage_start),
            passage_end: Set(row.passage_end),
            passage_quote: Set(row.passage_quote),
            checkpoint_id: Set(row.checkpoint_id),
            created_at: Set(row.created_at),
        })
        .collect();
    repo.insert_many(models).await?;
    Ok(())
}

pub(super) async fn checkpoint_results<C: ConnectionTrait>(
    connection: &C,
    (caller, settings): (&Caller, &crate::LibrarySettings),
    task: &space_task::Model,
    checkpoints: &[&Checkpoint],
    preloaded_agents: Option<&HashMap<Uuid, String>>,
) -> Result<HashMap<Uuid, CheckpointResult>, TaskError> {
    let mut by_id = HashMap::with_capacity(checkpoints.len());
    let mut ids = Vec::with_capacity(checkpoints.len());
    for checkpoint in checkpoints {
        let id = Uuid::parse_str(&checkpoint.id).map_err(anyhow::Error::from)?;
        by_id.insert(id, checkpoint.chapter);
        ids.push(id);
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = TaskResultRepository::builder()
        .connection(connection)
        .build()
        .for_checkpoints(&ids)
        .await?;
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let mut hydrated = hydrate_task_results(
        connection,
        (caller, settings),
        task,
        &rows,
        preloaded_agents,
    )
    .await?;
    let mut out = HashMap::with_capacity(rows.len());
    for row in rows {
        let Some(cp_id) = row.checkpoint_id else {
            continue;
        };
        let Some(&chapter) = by_id.get(&cp_id) else {
            continue;
        };
        let Some(result) = hydrated.remove(&row.id) else {
            return Err(anyhow::anyhow!("Missing hydrated snapshot {}", row.id).into());
        };
        let added = checkpoint_added_items(cp_id, &result);
        let notes_since = u64::try_from(
            task.checkpoint_count
                .saturating_sub(chapter.saturating_sub(1)),
        )
        .map_err(anyhow::Error::from)?;
        out.insert(
            cp_id,
            CheckpointResult {
                result,
                added,
                notes_since,
            },
        );
    }
    Ok(out)
}

fn checkpoint_added_items(checkpoint_id: Uuid, result: &TaskResult) -> CheckpointResultAdded {
    let target = checkpoint_id.to_string();
    let is_target = |checkpoint: &Option<String>| checkpoint.as_deref() == Some(target.as_str());
    let decisions = result
        .decisions
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| is_target(&item.checkpoint).then_some((idx + 1) as i64))
        .collect();
    let verified = result
        .verified
        .iter()
        .filter(|item| is_target(&item.checkpoint))
        .map(|item| item.key.clone())
        .collect();
    let open = result
        .open
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| is_target(&item.checkpoint).then_some((idx + 1) as i64))
        .collect();
    CheckpointResultAdded {
        decisions,
        verified,
        open,
    }
}

fn confidence_columns(confidence: &Option<ResultConfidence>) -> (Option<String>, Option<String>) {
    match confidence {
        Some(confidence) => (
            Some(confidence.level.as_str().to_owned()),
            Some(confidence.reason.clone()),
        ),
        None => (None, None),
    }
}

pub(super) async fn build_result_versions(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    task: &space_task::Model,
    rows: Vec<space_task_result::Model>,
) -> Result<Vec<TaskResultVersion>, TaskError> {
    let tenant = &caller.tenant_id;
    let mut ids: Vec<_> = rows
        .iter()
        .flat_map(|row| [Some(row.person_id), task.planner_person_id])
        .flatten()
        .map(|id| id.to_string())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let (names, former) = names_and_former(handle.transaction(), tenant, &ids).await?;
    let agents = agent_names_for_caller(handle.transaction(), &[task.space_id], caller).await?;
    let mut hydrated = hydrate_task_results(
        handle.transaction(),
        (caller, state.settings()),
        task,
        &rows,
        Some(&agents),
    )
    .await?;
    let (mut verdicts, open_result, last_accepted) =
        load_result_reviews(handle.transaction(), (state, caller), task, &rows).await?;
    let context = ResultVersionContext {
        names: &names,
        former: &former,
        agents: &agents,
        open_result: open_result.as_ref(),
        last_accepted,
    };
    rows.into_iter()
        .map(|row| {
            let result_id = row.id;
            let result = hydrated
                .remove(&result_id)
                .ok_or_else(|| anyhow::anyhow!("Missing hydrated task result {result_id}"))?;
            result_version(
                task,
                row,
                result,
                verdicts.remove(&result_id).unwrap_or_default(),
                &context,
            )
        })
        .collect()
}

pub(super) struct ResultVersionContext<'a> {
    pub names: &'a HashMap<String, String>,
    pub former: &'a HashSet<String>,
    pub agents: &'a HashMap<Uuid, String>,
    pub open_result: Option<&'a space_person_request::Model>,
    pub last_accepted: Option<i64>,
}

pub(super) fn result_version(
    task: &space_task::Model,
    row: space_task_result::Model,
    result: TaskResult,
    verdicts: Vec<TaskVerdict>,
    context: &ResultVersionContext<'_>,
) -> Result<TaskResultVersion, TaskError> {
    let review = TaskReviewState::try_from(row.review_state.as_str())?;
    let review_revision = verdicts
        .iter()
        .rfind(|verdict| verdict.voided_by.is_none())
        .map_or(0, |verdict| verdict.sequence);
    let person_id = row.person_id.to_string();
    let person = context
        .names
        .get(&person_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing result person name"))?;
    let person_former = context.former.contains(&person_id);
    let shown_person = former_person_name(&person, person_former);
    let planner = task_planner_name(task, context.names, context.former, context.agents);
    let used_by = row
        .used_by_agent_id
        .map(|id| {
            Ok::<_, TaskError>(AgentIdentity {
                id: id.to_string(),
                name: agent_name(context.agents, id)?,
            })
        })
        .transpose()?;
    let review_words = result_version_review_words(
        &row,
        review,
        (context.open_result, context.last_accepted),
        (
            &shown_person,
            planner.as_deref(),
            used_by.as_ref().map(|agent| agent.name.as_str()),
        ),
    );
    Ok(TaskResultVersion {
        version: row.version,
        result,
        review,
        review_words,
        review_revision,
        used_by,
        verdicts,
        person,
        person_id,
        person_former,
        agent_id: row.agent_id.to_string(),
        agent_name: agent_name(context.agents, row.agent_id)?,
        agent_mark: None,
        created_at: wire_time(row.created_at),
    })
}

type ResultReviewExtras = (
    HashMap<Uuid, Vec<TaskVerdict>>,
    Option<space_person_request::Model>,
    Option<i64>,
);

async fn load_result_reviews(
    transaction: &DatabaseTransaction,
    (state, caller): (&LibraryState, &Caller),
    task: &space_task::Model,
    rows: &[space_task_result::Model],
) -> Result<ResultReviewExtras, TaskError> {
    let result_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let task_key = format_key(KeyKind::Task, task.number);
    let result_meta: HashMap<Uuid, VerdictResultMeta> = rows
        .iter()
        .map(|row| {
            (
                row.id,
                VerdictResultMeta {
                    task_id: row.task_id,
                    version: row.version,
                    agent_id: row.agent_id,
                    task_key: task_key.clone(),
                },
            )
        })
        .collect();
    let verdict_rows = TaskVerdictRepository::builder()
        .connection(transaction)
        .build()
        .for_results(&result_ids)
        .await?;
    let verdicts = build_verdicts_by_result(
        (state, Some(caller)),
        (transaction, &caller.tenant_id),
        &result_meta,
        &verdict_rows,
    )
    .await?;
    let has_unreviewed = rows.iter().any(|row| row.review_state == "unreviewed");
    let open_result = if task.state == "done" && has_unreviewed {
        PersonRequestRepository::builder()
            .connection(transaction)
            .build()
            .open_result_for_task(task.id)
            .await?
    } else {
        None
    };
    let last_accepted = if rows
        .iter()
        .any(|row| row.version > 1 && row.review_state == "unreviewed")
    {
        TaskResultRepository::builder()
            .connection(transaction)
            .build()
            .last_accepted_versions(&[task.id])
            .await?
            .remove(&task.id)
    } else {
        None
    };
    Ok((verdicts, open_result, last_accepted))
}

fn task_planner_name(
    task: &space_task::Model,
    names: &HashMap<String, String>,
    former: &HashSet<String>,
    agents: &HashMap<Uuid, String>,
) -> Option<String> {
    task.planner_agent_id
        .and_then(|id| agents.get(&id).cloned())
        .or_else(|| {
            task.planner_person_id.and_then(|id| {
                let key = id.to_string();
                let name = names.get(&key)?;
                Some(former_person_name(name, former.contains(&key)))
            })
        })
}

fn result_version_review_words(
    row: &space_task_result::Model,
    review: TaskReviewState,
    (open_result, last_accepted): (Option<&space_person_request::Model>, Option<i64>),
    (person, planner, used_by): (&str, Option<&str>, Option<&str>),
) -> String {
    match review {
        TaskReviewState::Accepted
        | TaskReviewState::ChangesRequested
        | TaskReviewState::Declined => append_used_by(review.group_words().to_owned(), used_by),
        TaskReviewState::Unreviewed => {
            if open_result.is_some_and(|req| req.target_version == row.version) {
                append_used_by(
                    unreviewed_to_review_words(row.version, last_accepted),
                    used_by,
                )
            } else if row.no_reviewer_yet {
                delivered_review_words(person, used_by)
            } else if let Some(planner) = planner {
                used_by.map_or_else(
                    || format!("for {planner}"),
                    |agent| format!("used by {agent}"),
                )
            } else {
                delivered_review_words(person, used_by)
            }
        }
    }
}

fn check_result_lengths(
    (prepared, passages): (&PreparedResultSections, &[Option<ResolvedPassage>]),
    prior: Option<PriorResult<'_>>,
    limits: &TextSettings,
    key: &str,
) -> Result<(), TaskError> {
    let (row, decisions, verified, open) = prior.map_or(
        (None, &[][..], &[][..], &[][..]),
        |(row, decisions, verified, open)| (Some(row), decisions, verified, open),
    );
    check_scalar_result_lengths(prepared, row, limits, key)?;
    check_list_lengths(prepared, (decisions, verified), limits, key)?;
    check_open_length((&prepared.open, passages), open, limits, key)
}

fn check_scalar_result_lengths(
    prepared: &PreparedResultSections,
    row: Option<&space_task_result::Model>,
    limits: &TextSettings,
    key: &str,
) -> Result<(), TaskError> {
    if let Some(headline) = &prepared.headline {
        check_changed(
            headline,
            row.and_then(|row| row.headline.as_deref()),
            limits.title,
        )
        .map_err(|length| TaskError::Text {
            field: "result.headline",
            error: TaskTextError::TooLong(length),
        })?;
    }
    let confidence = prepared
        .confidence
        .as_ref()
        .map(|value| value.reason.as_str());
    for (text, stored, section) in [
        (
            prepared.next.as_deref(),
            row.and_then(|row| row.next.as_deref()),
            ResultSection::Next,
        ),
        (
            confidence,
            row.and_then(|row| row.confidence_reason.as_deref()),
            ResultSection::Confidence,
        ),
    ] {
        if let Some(text) = text {
            check_changed(text, stored, limits.note).map_err(|length| {
                TaskError::ResultSectionTooLong {
                    key: key.to_owned(),
                    section,
                    actual: length.actual,
                    limit: length.limit,
                }
            })?;
        }
    }
    Ok(())
}

fn check_list_lengths(
    prepared: &PreparedResultSections,
    (decisions, verified): (
        &[space_task_result_decision::Model],
        &[space_task_verified_item::Model],
    ),
    limits: &TextSettings,
    key: &str,
) -> Result<(), TaskError> {
    if prepared.decisions.len() != decisions.len()
        || prepared
            .decisions
            .iter()
            .zip(decisions)
            .any(|(item, row)| !decision_matches(item, row))
    {
        let count = prepared
            .decisions
            .iter()
            .map(|item| {
                item.choice.chars().count()
                    + char_count(item.reason.as_deref())
                    + char_count(item.alternatives_ruled_out.as_deref())
                    + char_count(item.dead_ends.as_deref())
            })
            .sum();
        check_section_limit(key, ResultSection::Decisions, count, limits.note)?;
    }
    if prepared.verified.len() != verified.len()
        || prepared
            .verified
            .iter()
            .zip(verified)
            .any(|(item, row)| !verified_matches(item, row))
    {
        let count = prepared
            .verified
            .iter()
            .map(|item| item.what.chars().count() + char_count(item.evidence.as_deref()))
            .sum();
        check_section_limit(key, ResultSection::Verified, count, limits.note)?;
    }
    Ok(())
}

fn check_open_length(
    (items, passages): (&[OpenNoteInput], &[Option<ResolvedPassage>]),
    prior: &[space_task_result_open_note::Model],
    limits: &TextSettings,
    key: &str,
) -> Result<(), TaskError> {
    let unchanged = items.len() == prior.len()
        && items
            .iter()
            .zip(passages)
            .zip(prior)
            .all(|((item, passage), row)| {
                open_note_matches(item, row)
                    && item.passage.as_ref().map(|passage| passage.quote.as_str())
                        == row.passage_quote.as_deref()
                    && passage.as_ref().map(|passage| passage.file_id) == row.passage_file_id
                    && passage.as_ref().map(|passage| passage.version) == row.passage_version
                    && passage.as_ref().map(|passage| passage.start) == row.passage_start
                    && passage.as_ref().map(|passage| passage.end) == row.passage_end
            });
    if unchanged {
        return Ok(());
    }
    for quote in items
        .iter()
        .filter_map(|item| item.passage.as_ref().map(|passage| passage.quote.as_str()))
    {
        check_length(quote, limits.passage).map_err(|length| TaskError::Text {
            field: "result.open",
            error: TaskTextError::TooLong(length),
        })?;
    }
    let count = items
        .iter()
        .map(|item| {
            item.text.chars().count()
                + char_count(item.if_happens.as_deref())
                + char_count(item.passage.as_ref().map(|passage| passage.quote.as_str()))
        })
        .sum();
    check_section_limit(key, ResultSection::Open, count, limits.note)
}
