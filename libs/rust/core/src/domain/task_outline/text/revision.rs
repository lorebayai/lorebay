use std::collections::{BTreeSet, HashMap, HashSet};

use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::Value;
use uuid::Uuid;

use super::super::changes::{
    changed_children, erasure_fingerprint, event_task, filter_space_outline_events,
    has_knowledge_conflict, is_unrebuildable_base, knowledge_events, load_outline_events,
    request_id, request_tasks, reset_for,
};
use super::super::{OutlineRead, TaskError};
use crate::TaskState;
use crate::domain::knowledge_rules::is_rule_change;
use crate::domain::person_request_list::proposal_outdated;
use crate::domain::stored::stored_id;
use crate::domain::task_leases::TASK_FINISHED;
use crate::domain::task_verdicts::{TASK_ACCEPTED, TASK_DECLINED, TASK_RETURNED};
use crate::domain::task_verified::TASK_ITEM_VERIFIED;
use crate::events::{
    Event, FILE_LINKED, FILE_RESTORED, FILE_UPLOADED, KNOWLEDGE_APPROVED, KNOWLEDGE_DECLINED,
    KNOWLEDGE_DISMISSED, KNOWLEDGE_OUT_OF_DATE, KNOWLEDGE_PROPOSED, Position, REQUEST_CREATED,
    REQUEST_HANDED_OFF, REQUEST_PASSED_ON, REQUEST_REASSIGNED, REQUEST_RESOLVED, REQUEST_REVISED,
    REQUEST_STALE, REQUEST_WITHDRAWN, SUGGESTION_ADDRESSED, SUGGESTION_DECLINED,
    SUGGESTION_PICKED_UP, SUGGESTION_SENT, SUGGESTION_WITHDRAWN, TASK_CANCELED, TASK_CHANGED,
    TASK_CHECKPOINT_ADDED, TASK_CLAIMED, TASK_PLANNED, TASK_STARTED, TASK_UNCLAIMED,
    has_uncommitted_space_event, head_event, head_position, outline_event_by_id,
};
use crate::repository::{
    KnowledgeProposalRepository, MemberSuggestionRepository, TaskResultRepository,
};

const TEXT_REVISION_VERSION: u8 = 1;
const TOKEN_LEN: usize = 63;

#[derive(Default)]
pub(super) struct RebuiltChanges {
    pub revision: String,
    pub dropped_checkpoints: BTreeSet<Uuid>,
    pub dropped_requests: BTreeSet<Uuid>,
    pub dropped_children: BTreeSet<Uuid>,
    pub dropped_files: BTreeSet<Uuid>,
    pub dropped_file_versions: BTreeSet<(Uuid, u64)>,
    pub dropped_verdicts: BTreeSet<String>,
    pub dropped_outcome_counts: HashMap<(i64, String), usize>,
    pub reopened_requests: HashMap<Uuid, Option<Uuid>>,
    pub restored_state: Option<TaskState>,
    /// The state, title, holder or draft of the task or of an existing child changed.
    pub task_changed: bool,
    /// This task's state crossed the working/waiting boundary after the revision was issued.
    pub task_waiting_changed: bool,
    /// An existing child recorded other work, which the live chapter's line for it shows.
    pub child_worked: bool,
}

pub(super) fn reset_revision() -> TaskError {
    reset_for("revision")
}

type RevisionScope<'a> = (&'a OutlineRead<'a>, &'a str);

pub(super) async fn issue_revision((read, zone): RevisionScope<'_>) -> Result<String, TaskError> {
    let tx = read.handle.transaction();
    let head = head_event(tx).await.map_err(anyhow::Error::from)?;
    let floor = lorebay_storage::tombstone_window_start(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let limit = read.state.settings().core.tasks.outline_changes;
    let token = RevisionToken {
        event_id: head.map_or_else(Uuid::nil, |(_, id)| id),
        floor: floor.map(|at| {
            let utc = at.with_timezone(&Utc);
            (utc.timestamp(), utc.timestamp_subsec_nanos())
        }),
        fingerprint: erasure_fingerprint(tx, read.task.tenant_id, floor, limit).await?,
        uncommitted: has_uncommitted_space_event(tx, read.task.tenant_id, read.task.space_id)
            .await?,
    };
    seal_token((read, zone), &token)
}

pub(super) async fn open_and_read_changes(
    (read, zone): RevisionScope<'_>,
    encoded: &str,
) -> Result<RebuiltChanges, TaskError> {
    let token = open_token((read, zone), encoded)?;
    let tx = read.handle.transaction();
    if token.uncommitted
        || has_uncommitted_space_event(tx, read.task.tenant_id, read.task.space_id).await?
    {
        return Err(reset_revision());
    }
    let current_floor = lorebay_storage::tombstone_window_start(tx)
        .await
        .map_err(anyhow::Error::from)?
        .map(|at| {
            let utc = at.with_timezone(&Utc);
            (utc.timestamp(), utc.timestamp_subsec_nanos())
        });
    let token_floor = token
        .floor
        .and_then(|(s, n)| DateTime::from_timestamp(s, n).map(|dt| dt.fixed_offset()));
    let limit = read.state.settings().core.tasks.outline_changes;
    if current_floor < token.floor
        || erasure_fingerprint(tx, read.task.tenant_id, token_floor, limit).await?
            != token.fingerprint
    {
        return Err(reset_revision());
    }
    let events = read_events_since(read, token.event_id).await?;
    analyze_events(read, encoded.to_owned(), events).await
}

async fn read_events_since(
    read: &OutlineRead<'_>,
    event_id: Uuid,
) -> Result<Vec<Event>, TaskError> {
    let tx = read.handle.transaction();
    let head = head_position(tx).await.map_err(anyhow::Error::from)?;
    if event_id.is_nil() {
        return (head == Position::START)
            .then(Vec::new)
            .ok_or_else(reset_revision);
    }
    let Some(base) = outline_event_by_id(tx, event_id)
        .await
        .map_err(anyhow::Error::from)?
    else {
        return Err(reset_revision());
    };
    if base.position == head {
        return Ok(Vec::new());
    }
    let age = read
        .state
        .read_time()
        .signed_duration_since(base.occurred_at);
    if age < TimeDelta::zero()
        || age
            .to_std()
            .is_ok_and(|d| d >= read.state.settings().core.changes_kept)
    {
        return Err(reset_revision());
    }
    let mut events = load_outline_events(read, base.position, None, "revision").await?;
    filter_space_outline_events(read, &mut events);
    Ok(events)
}

async fn analyze_events(
    read: &OutlineRead<'_>,
    revision: String,
    events: Vec<Event>,
) -> Result<RebuiltChanges, TaskError> {
    check_suggestion_events(read, &events).await?;
    let knowledge = knowledge_events(&events, Some(KNOWLEDGE_OUT_OF_DATE.name));
    if !knowledge.is_empty()
        && has_knowledge_conflict(
            &read.repo().requests().await?,
            &knowledge,
            Some(KNOWLEDGE_OUT_OF_DATE.name),
        )
    {
        return Err(reset_revision());
    }
    let req_map = request_tasks(read, &events).await?;
    let mut rebuilt = RebuiltChanges {
        revision,
        ..Default::default()
    };
    let mut batch = BatchCheck::default();
    let mut other = BTreeSet::new();
    let mut planned = BTreeSet::new();
    let mut changed = BTreeSet::new();
    let mut checkpoints = Vec::new();
    for event in &events {
        let Some(record) = &event.refs.record else {
            continue;
        };
        let req_id = request_id(event);
        let Some(task_id) = event_task(event, req_id, &req_map) else {
            continue;
        };
        if record.kind == "checkpoint" {
            checkpoints.push(record.id);
        }
        if changes_task(event) && !(task_id == read.task.id && is_wait_flip(event)) {
            changed.insert(task_id);
        }
        if task_id == read.task.id {
            if is_waiting_state_change(event) {
                rebuilt.task_waiting_changed = true;
            }
            let kind_id = if record.kind == "task" {
                ("task", record.id)
            } else {
                req_id.map_or((record.kind.as_str(), record.id), |id| ("request", id))
            };
            apply_task_event(&mut rebuilt, &mut batch, event, kind_id)?;
        } else {
            other.insert(task_id);
            if event.kind == TASK_PLANNED.name {
                planned.insert(task_id);
            }
        }
    }
    apply_child_and_draft_checks(read, &mut rebuilt, (other, planned, changed, checkpoints))
        .await?;
    finalize_batch_checks(read, &batch).await?;
    Ok(rebuilt)
}

async fn check_suggestion_events(
    read: &OutlineRead<'_>,
    events: &[Event],
) -> Result<(), TaskError> {
    let ids: Vec<Uuid> = events
        .iter()
        .filter_map(|event| {
            let record = event.refs.record.as_ref()?;
            (record.kind == "suggestion"
                && [
                    SUGGESTION_SENT.name,
                    SUGGESTION_PICKED_UP.name,
                    SUGGESTION_WITHDRAWN.name,
                    SUGGESTION_ADDRESSED.name,
                    SUGGESTION_DECLINED.name,
                ]
                .contains(&event.kind.as_str()))
            .then_some(record.id)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let rows = MemberSuggestionRepository::builder()
        .connection(read.handle.transaction())
        .build()
        .by_ids(&ids)
        .await?;
    if rows.len() != ids.len() || rows.iter().any(|row| row.task_id == Some(read.task.id)) {
        return Err(reset_revision());
    }
    Ok(())
}

async fn apply_child_and_draft_checks(
    read: &OutlineRead<'_>,
    rebuilt: &mut RebuiltChanges,
    (other, planned, mut changed, checkpoints): (
        BTreeSet<Uuid>,
        BTreeSet<Uuid>,
        BTreeSet<Uuid>,
        Vec<Uuid>,
    ),
) -> Result<(), TaskError> {
    // A draft saved with a checkpoint changes its task without a task event.
    let drafts = TaskResultRepository::builder()
        .connection(read.handle.transaction())
        .build()
        .for_checkpoints(&checkpoints)
        .await?;
    changed.extend(drafts.into_iter().map(|draft| draft.task_id));
    rebuilt.task_changed = changed.contains(&read.task.id);
    for id in changed_children(read, other, &planned).await? {
        if planned.contains(&id) {
            rebuilt.dropped_children.insert(id);
        } else if changed.contains(&id) {
            rebuilt.task_changed = true;
        } else {
            rebuilt.child_worked = true;
        }
    }
    Ok(())
}

/// Whether the event changes a task's state, title, holder or draft.
fn changes_task(event: &Event) -> bool {
    is_waiting_state_change(event) || event.kind == TASK_CHANGED.name
}

fn is_waiting_state_change(event: &Event) -> bool {
    [
        TASK_CANCELED,
        TASK_CLAIMED,
        TASK_FINISHED,
        TASK_RETURNED,
        TASK_STARTED,
        TASK_UNCLAIMED,
    ]
    .iter()
    .any(|kind| kind.name == event.kind)
}

// A request's wait is rebuilt for the task itself, so asking and answering keep its revision.
fn is_wait_flip(event: &Event) -> bool {
    event.kind == TASK_CHANGED.name && event.operation != "ChangeTask"
}

#[derive(Default)]
struct BatchCheck {
    created_requests: HashSet<Uuid>,
    proposed_requests: HashSet<Uuid>,
    resolved_decisions: HashSet<Uuid>,
    proposal_decisions: HashSet<Uuid>,
    declined_or_dismissed_requests: HashSet<Uuid>,
}

fn apply_task_event(
    rebuilt: &mut RebuiltChanges,
    batch: &mut BatchCheck,
    event: &Event,
    (kind, id): (&str, Uuid),
) -> Result<(), TaskError> {
    if is_unrebuildable_base(event)
        || event.kind == REQUEST_REVISED.name
        || event.kind == REQUEST_PASSED_ON.name
        || event.kind == REQUEST_HANDED_OFF.name
        || event.kind == REQUEST_REASSIGNED.name
    {
        return Err(reset_revision());
    }
    match kind {
        "checkpoint" if event.kind == TASK_CHECKPOINT_ADDED.name => {
            rebuilt.dropped_checkpoints.insert(id);
        }
        "request" => apply_request_event(rebuilt, batch, event, id)?,
        "file" if event.kind == FILE_LINKED.name => {
            rebuilt.dropped_files.insert(id);
        }
        "file" if [FILE_UPLOADED.name, FILE_RESTORED.name].contains(&event.kind.as_str()) => {
            if let Some(ver) = event.refs.version.and_then(|v| u64::try_from(v).ok()) {
                rebuilt.dropped_file_versions.insert((id, ver));
            }
        }
        "task" if event.kind.starts_with("task.") => apply_task_record_event(rebuilt, event),
        _ => {}
    }
    Ok(())
}

fn apply_request_event(
    rebuilt: &mut RebuiltChanges,
    batch: &mut BatchCheck,
    event: &Event,
    id: Uuid,
) -> Result<(), TaskError> {
    let kind = event.kind.as_str();
    if kind == REQUEST_CREATED.name {
        batch.created_requests.insert(id);
        rebuilt.dropped_requests.insert(id);
    } else if kind == KNOWLEDGE_PROPOSED.name {
        batch.proposed_requests.insert(id);
    } else if kind == REQUEST_WITHDRAWN.name {
        if event.operation == "WithdrawRequest" {
            return Err(reset_revision());
        }
        let waits_on = uuid_meta(event, "waits_on_before").ok_or_else(reset_revision)?;
        rebuilt
            .reopened_requests
            .entry(id)
            .or_insert(Some(waits_on));
    } else if kind == REQUEST_RESOLVED.name || kind == REQUEST_STALE.name {
        if kind == REQUEST_RESOLVED.name && event.operation == "WithdrawRequest" {
            return Err(reset_revision());
        }
        batch
            .resolved_decisions
            .extend(uuid_meta(event, "decision"));
        if matches!(
            event.operation.as_str(),
            "RejectPersonRequest" | "DismissKnowledge"
        ) {
            batch.declined_or_dismissed_requests.insert(id);
        }
        rebuilt
            .reopened_requests
            .entry(id)
            .or_insert_with(|| uuid_meta(event, "waits_on_before"));
    } else if kind == KNOWLEDGE_APPROVED.name
        || kind == KNOWLEDGE_DECLINED.name
        || kind == KNOWLEDGE_DISMISSED.name
    {
        batch
            .proposal_decisions
            .extend(uuid_meta(event, "decision"));
        if kind != KNOWLEDGE_APPROVED.name {
            batch.declined_or_dismissed_requests.insert(id);
        }
    }
    Ok(())
}

fn apply_task_record_event(rebuilt: &mut RebuiltChanges, event: &Event) {
    let kind = event.kind.as_str();
    if is_wait_flip(event) {
        if rebuilt.restored_state.is_none()
            && let Some(before) = event
                .states
                .as_ref()
                .and_then(|s| s.before.as_deref())
                .or_else(|| event.metadata.get("before").and_then(Value::as_str))
        {
            rebuilt.restored_state = TaskState::try_from(before).ok();
        }
    } else if [TASK_ACCEPTED.name, TASK_DECLINED.name].contains(&kind) {
        if let Some(d) = uuid_meta(event, "decision") {
            rebuilt.dropped_verdicts.insert(d.to_string());
        }
    } else if kind == TASK_ITEM_VERIFIED.name
        && let (Some(ver), Some(item)) = (
            event.refs.version,
            event.metadata.get("item").and_then(Value::as_str),
        )
    {
        *rebuilt
            .dropped_outcome_counts
            .entry((ver, item.to_owned()))
            .or_default() += 1;
    }
}

async fn finalize_batch_checks(
    read: &OutlineRead<'_>,
    batch: &BatchCheck,
) -> Result<(), TaskError> {
    if !batch.proposed_requests.is_subset(&batch.created_requests)
        || !batch
            .proposal_decisions
            .is_subset(&batch.resolved_decisions)
    {
        return Err(reset_revision());
    }
    if batch.declined_or_dismissed_requests.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = batch
        .declined_or_dismissed_requests
        .iter()
        .copied()
        .collect();
    for (child, entry) in KnowledgeProposalRepository::builder()
        .connection(read.handle.transaction())
        .build()
        .children(&ids)
        .await?
    {
        if matches!(child.status.as_str(), "rejected" | "dismissed")
            && let Some(entry) = entry.as_ref()
            && (proposal_outdated(&child, entry) || is_rule_change(entry, &child))
        {
            return Err(reset_revision());
        }
    }
    Ok(())
}

fn uuid_meta(event: &Event, key: &str) -> Option<Uuid> {
    event
        .metadata
        .get(key)
        .and_then(Value::as_str)
        .and_then(stored_id)
}

struct RevisionToken {
    event_id: Uuid,
    floor: Option<(i64, u32)>,
    fingerprint: [u8; 32],
    uncommitted: bool,
}

fn cipher_for((read, zone): RevisionScope<'_>) -> Result<(LessSafeKey, String), TaskError> {
    let key = UnboundKey::new(&AES_256_GCM_SIV, &read.state.task_outline_text_key())
        .map_err(|_| anyhow::anyhow!("Could not initialize outline text revision key"))?;
    // A change in the reader's zone can move records between parts.
    let aad = format!(
        "task-outline-text:{}:{}:{}:{zone}",
        read.task.tenant_id, read.task.space_id, read.task.id
    );
    Ok((LessSafeKey::new(key), aad))
}

fn seal_token(scope: RevisionScope<'_>, token: &RevisionToken) -> Result<String, TaskError> {
    let (cipher, aad) = cipher_for(scope)?;
    let mut bytes = Vec::with_capacity(TOKEN_LEN + AES_256_GCM_SIV.tag_len());
    bytes.push(TEXT_REVISION_VERSION);
    bytes.extend_from_slice(token.event_id.as_bytes());
    let (has_floor, secs, nanos) = token.floor.map_or((0_u8, 0_i64, 0_u32), |(s, n)| (1, s, n));
    bytes.push(has_floor);
    bytes.extend_from_slice(&secs.to_le_bytes());
    bytes.extend_from_slice(&nanos.to_le_bytes());
    bytes.extend_from_slice(&token.fingerprint);
    bytes.push(u8::from(token.uncommitted));
    cipher
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key([0_u8; NONCE_LEN]),
            Aad::from(aad.as_bytes()),
            &mut bytes,
        )
        .map_err(|_| anyhow::anyhow!("Could not seal outline text revision"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn open_token(scope: RevisionScope<'_>, encoded: &str) -> Result<RevisionToken, TaskError> {
    let mut bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| reset_revision())?;
    let (cipher, aad) = cipher_for(scope)?;
    let body = cipher
        .open_in_place(
            Nonce::assume_unique_for_key([0_u8; NONCE_LEN]),
            Aad::from(aad.as_bytes()),
            &mut bytes,
        )
        .map_err(|_| reset_revision())?;
    if body.len() != TOKEN_LEN || body[0] != TEXT_REVISION_VERSION {
        return Err(reset_revision());
    }
    let event_id = Uuid::from_slice(&body[1..17]).map_err(|_| reset_revision())?;
    let secs = i64::from_le_bytes(body[18..26].try_into().map_err(|_| reset_revision())?);
    let nanos = u32::from_le_bytes(body[26..30].try_into().map_err(|_| reset_revision())?);
    let floor = match body[17] {
        0 => None,
        1 => Some((secs, nanos)),
        _ => return Err(reset_revision()),
    };
    let uncommitted = match body[62] {
        0 => false,
        1 => true,
        _ => return Err(reset_revision()),
    };
    Ok(RevisionToken {
        event_id,
        floor,
        fingerprint: body[30..62].try_into().map_err(|_| reset_revision())?,
        uncommitted,
    })
}
