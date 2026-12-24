use std::collections::{BTreeSet, HashMap, HashSet};

use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, TimeDelta, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use serde_json::Value;
use uuid::Uuid;

use super::super::changes::{
    EVENT_LIMIT, OUTSIDE_OUTLINE, erasure_fingerprint, request_id, request_tasks, resets_context,
};
use super::super::{OutlineRead, TaskError};
use crate::TaskState;
use crate::domain::knowledge_rules::is_rule_change;
use crate::domain::person_request_list::proposal_outdated;
use crate::domain::stored::stored_id;
use crate::entity::space_person_request;
use crate::events::{
    EVENT_RETENTION, Event, FILE_LINKED, FILE_UPLOADED, FILE_VERSION_DELETED, KNOWLEDGE_APPROVED,
    KNOWLEDGE_DECLINED, KNOWLEDGE_DISMISSED, KNOWLEDGE_EDITED, KNOWLEDGE_OUT_OF_DATE,
    KNOWLEDGE_PROPOSED, KNOWLEDGE_REMOVED, KNOWLEDGE_RESTORED, KNOWLEDGE_RULE_CHANGED,
    KNOWLEDGE_TAKEN_BACK, Position, REQUEST_CREATED, REQUEST_DECISION_VOIDED, REQUEST_HELD,
    REQUEST_HOLD_TAKEN_BACK, REQUEST_PASSED_ON, REQUEST_RESOLVED, REQUEST_REVISED, REQUEST_STALE,
    REQUEST_WITHDRAWN, TASK_CANCELED, TASK_CHANGED, TASK_CHECKPOINT_ADDED, TASK_CLAIMED,
    TASK_PLANNED, TASK_STARTED, TASK_UNCLAIMED, has_uncommitted_space_event, head_event,
    head_position, outline_event_by_id, read_events,
};
use crate::repository::{KnowledgeProposalRepository, KnowledgeRepository};

const TEXT_REVISION_VERSION: u8 = 1;
const TOKEN_LEN: usize = 63;

pub(super) struct RebuiltChanges {
    pub revision: String,
    pub dropped_checkpoints: BTreeSet<Uuid>,
    pub dropped_requests: BTreeSet<Uuid>,
    pub dropped_children: BTreeSet<Uuid>,
    pub dropped_files: BTreeSet<Uuid>,
    pub dropped_file_versions: BTreeSet<(Uuid, u64)>,
    pub dropped_results: BTreeSet<i64>,
    pub dropped_verdicts: BTreeSet<String>,
    pub dropped_outcome_counts: HashMap<(i64, String), usize>,
    pub reopened_requests: HashMap<Uuid, Option<Uuid>>,
    pub restored_state: Option<TaskState>,
    pub live_scope_changed: bool,
    pub has_existing_child_change: bool,
}

impl RebuiltChanges {
    pub fn check_live_scope(&self, active_scope: bool) -> Result<(), TaskError> {
        if active_scope && (self.live_scope_changed || self.has_existing_child_change) {
            return Err(reset_revision());
        }
        Ok(())
    }
}

pub(super) async fn issue_revision(read: &OutlineRead<'_>) -> Result<String, TaskError> {
    let tx = read.handle.transaction();
    let head = head_event(tx).await.map_err(anyhow::Error::from)?;
    let event_id = head.map_or_else(Uuid::nil, |(_, id)| id);
    let floor = lorebay_storage::tombstone_window_start(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let fingerprint = erasure_fingerprint(tx, read.task.tenant_id, floor).await?;
    let uncommitted = has_uncommitted_space_event(tx, read.task.space_id).await?;
    let token = Token {
        version: TEXT_REVISION_VERSION,
        event_id,
        floor: floor.map(to_secs_nanos),
        fingerprint,
        uncommitted,
    };
    seal_token(read, &token)
}

pub(super) async fn open_and_read_changes(
    read: &OutlineRead<'_>,
    encoded: &str,
) -> Result<RebuiltChanges, TaskError> {
    let token = open_token(read, encoded)?;
    if token.uncommitted {
        return Err(reset_revision());
    }
    let tx = read.handle.transaction();
    if has_uncommitted_space_event(tx, read.task.space_id).await? {
        return Err(reset_revision());
    }
    let current_floor = lorebay_storage::tombstone_window_start(tx)
        .await
        .map_err(anyhow::Error::from)?
        .map(to_secs_nanos);
    let token_floor = token.floor.and_then(from_secs_nanos);
    if current_floor < token.floor
        || erasure_fingerprint(tx, read.task.tenant_id, token_floor).await? != token.fingerprint
    {
        return Err(reset_revision());
    }
    let events = read_events_since(read, token.event_id).await?;
    analyze_events(read, encoded.to_owned(), events).await
}

pub(super) fn reset_revision() -> TaskError {
    TaskError::Validation {
        field: "revision",
        code: "invalid",
        detail: "Read the outline again.".into(),
    }
}

async fn read_events_since(
    read: &OutlineRead<'_>,
    event_id: Uuid,
) -> Result<Vec<Event>, TaskError> {
    let tx = read.handle.transaction();
    let head = head_position(tx).await.map_err(anyhow::Error::from)?;
    let base_position = if event_id.is_nil() {
        if head != Position::START {
            return Err(reset_revision());
        }
        return Ok(Vec::new());
    } else {
        let Some(base_event) = outline_event_by_id(tx, event_id)
            .await
            .map_err(anyhow::Error::from)?
        else {
            return Err(reset_revision());
        };
        if base_event.position == head {
            return Ok(Vec::new());
        }
        let age = read
            .state
            .read_time()
            .signed_duration_since(base_event.occurred_at);
        if age < TimeDelta::zero()
            || age
                .to_std()
                .is_ok_and(|duration| duration >= EVENT_RETENTION)
        {
            return Err(reset_revision());
        }
        base_event.position
    };
    let mut events = read_events(tx, base_position, EVENT_LIMIT + 1)
        .await
        .map_err(anyhow::Error::from)?;
    if events.len() as u64 > EVENT_LIMIT {
        return Err(reset_revision());
    }
    events.retain(|event| {
        ![REQUEST_HELD.name, REQUEST_HOLD_TAKEN_BACK.name].contains(&event.kind.as_str())
    });
    Ok(events)
}

async fn analyze_events(
    read: &OutlineRead<'_>,
    revision: String,
    mut events: Vec<Event>,
) -> Result<RebuiltChanges, TaskError> {
    events.retain(|event| event.tenant_id == Some(read.task.tenant_id));
    if events.iter().any(|event| resets_context(read, event)) {
        return Err(reset_revision());
    }
    events.retain(|event| {
        event.refs.space_id == Some(read.task.space_id)
            && !OUTSIDE_OUTLINE.contains(&event.kind.as_str())
    });
    let task_requests = read.repo().requests().await?;
    check_space_knowledge_changes(&task_requests, &events)?;
    let req_map = request_tasks(read, &events).await?;
    let mut rebuilt = empty_rebuilt(revision);
    let mut batch_state = BatchCheck::default();
    let mut planned_children = BTreeSet::new();
    let mut child_events = Vec::new();
    for event in &events {
        let Some(record) = &event.refs.record else {
            continue;
        };
        let req_id = request_id(event);
        let task = event_task(event, record.kind.as_str(), record.id, req_id, &req_map);
        if task == Some(read.task.id) {
            let kind_id = req_id.map_or((record.kind.as_str(), record.id), |id| ("request", id));
            apply_task_event(&mut rebuilt, &mut batch_state, event, kind_id)?;
        } else if let Some(child_id) = task {
            if event.kind == TASK_PLANNED.name {
                planned_children.insert(child_id);
            } else {
                child_events.push(child_id);
            }
        }
    }
    rebuilt.has_existing_child_change = child_events
        .into_iter()
        .any(|id| !planned_children.contains(&id));
    finalize_batch_checks(read, &batch_state).await?;
    Ok(rebuilt)
}

#[derive(Default)]
struct BatchCheck {
    created_requests: HashSet<Uuid>,
    proposed_requests: HashSet<Uuid>,
    resolved_decisions: HashSet<Uuid>,
    proposal_decisions: HashSet<Uuid>,
    declined_or_dismissed_requests: HashSet<Uuid>,
}

fn check_space_knowledge_changes(
    task_requests: &[space_person_request::Model],
    events: &[Event],
) -> Result<(), TaskError> {
    let knowledge_events: Vec<&Event> = events
        .iter()
        .filter(|event| {
            matches!(
                event.kind.as_str(),
                kind if kind == KNOWLEDGE_APPROVED.name
                    || kind == KNOWLEDGE_EDITED.name
                    || kind == KNOWLEDGE_OUT_OF_DATE.name
                    || kind == KNOWLEDGE_REMOVED.name
                    || kind == KNOWLEDGE_RESTORED.name
                    || kind == KNOWLEDGE_RULE_CHANGED.name
                    || kind == KNOWLEDGE_TAKEN_BACK.name
            )
        })
        .collect();
    if knowledge_events.is_empty() {
        return Ok(());
    }
    for row in task_requests {
        if row.kind == "knowledge"
            && knowledge_events.iter().any(|event| {
                event.kind == KNOWLEDGE_TAKEN_BACK.name
                    || event.kind == KNOWLEDGE_OUT_OF_DATE.name
                    || request_id(event) != Some(row.id)
            })
        {
            return Err(reset_revision());
        }
    }
    Ok(())
}

fn event_task(
    event: &Event,
    record_kind: &str,
    record_id: Uuid,
    req_id: Option<Uuid>,
    req_map: &HashMap<Uuid, Uuid>,
) -> Option<Uuid> {
    match (req_id, record_kind) {
        (Some(id), _) => req_map
            .get(&id)
            .copied()
            .or_else(|| event.metadata.get("task_id")?.as_str()?.parse().ok()),
        (_, "task") => Some(record_id),
        (_, "checkpoint" | "file") => event
            .refs
            .outermost
            .as_ref()
            .filter(|outer| outer.kind == "task")
            .map(|outer| outer.id),
        _ => None,
    }
}

fn apply_task_event(
    rebuilt: &mut RebuiltChanges,
    batch: &mut BatchCheck,
    event: &Event,
    (kind, id): (&str, Uuid),
) -> Result<(), TaskError> {
    if is_unrebuildable_event(event) {
        return Err(reset_revision());
    }
    match kind {
        "checkpoint" if event.kind == TASK_CHECKPOINT_ADDED.name => {
            rebuilt.dropped_checkpoints.insert(id);
        }
        "request" => apply_request_event(rebuilt, batch, event, id)?,
        "file" => apply_file_event(rebuilt, event, id),
        "task" if event.kind.starts_with("task.") => apply_task_record_event(rebuilt, event, id)?,
        _ => {}
    }
    Ok(())
}

fn is_unrebuildable_event(event: &Event) -> bool {
    event.kind == FILE_VERSION_DELETED.name
        || event.operation == "DeleteTask"
        || event.kind == REQUEST_DECISION_VOIDED.name
        || event.kind == REQUEST_REVISED.name
        || event.kind == REQUEST_PASSED_ON.name
        || (event.kind == FILE_LINKED.name
            && event.metadata.get("created").and_then(Value::as_bool) != Some(true))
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
        let waits_on = event
            .metadata
            .get("waits_on_before")
            .and_then(Value::as_str)
            .and_then(stored_id);
        if waits_on.is_none() {
            return Err(reset_revision());
        }
        rebuilt.reopened_requests.entry(id).or_insert(waits_on);
    } else if kind == REQUEST_RESOLVED.name {
        if event.operation == "WithdrawRequest" {
            return Err(reset_revision());
        }
        if let Some(decision) = uuid_meta(event, "decision") {
            batch.resolved_decisions.insert(decision);
        }
        if matches!(
            event.operation.as_str(),
            "RejectPersonRequest" | "DismissKnowledge"
        ) {
            batch.declined_or_dismissed_requests.insert(id);
        }
        let waits_on = uuid_meta(event, "waits_on_before");
        rebuilt.reopened_requests.entry(id).or_insert(waits_on);
    } else if kind == REQUEST_STALE.name {
        let waits_on = uuid_meta(event, "waits_on_before");
        rebuilt.reopened_requests.entry(id).or_insert(waits_on);
    } else if kind == KNOWLEDGE_APPROVED.name
        || kind == KNOWLEDGE_DECLINED.name
        || kind == KNOWLEDGE_DISMISSED.name
    {
        if let Some(decision) = uuid_meta(event, "decision") {
            batch.proposal_decisions.insert(decision);
        }
        if kind == KNOWLEDGE_DECLINED.name || kind == KNOWLEDGE_DISMISSED.name {
            batch.declined_or_dismissed_requests.insert(id);
        }
    }
    Ok(())
}

fn apply_file_event(rebuilt: &mut RebuiltChanges, event: &Event, id: Uuid) {
    if event.kind == FILE_LINKED.name {
        rebuilt.dropped_files.insert(id);
    } else if event.kind == FILE_UPLOADED.name
        && let Some(version) = event.refs.version.and_then(|v| u64::try_from(v).ok())
    {
        rebuilt.dropped_file_versions.insert((id, version));
    }
}

fn apply_task_record_event(
    rebuilt: &mut RebuiltChanges,
    event: &Event,
    id: Uuid,
) -> Result<(), TaskError> {
    match event.kind.as_str() {
        kind if kind == TASK_PLANNED.name => {
            rebuilt.dropped_children.insert(id);
        }
        "task.finished" => {
            rebuilt.live_scope_changed = true;
            if let Some(ver) = event.refs.version {
                rebuilt.dropped_results.insert(ver);
            }
        }
        kind if kind == TASK_CANCELED.name => {
            rebuilt.live_scope_changed = true;
        }
        kind if kind == TASK_CHANGED.name => {
            if event.operation == "ChangeTask" {
                rebuilt.live_scope_changed = true;
            } else if rebuilt.restored_state.is_none()
                && let Some(before) = event
                    .states
                    .as_ref()
                    .and_then(|states| states.before.as_deref())
                    .or_else(|| event.metadata.get("before").and_then(Value::as_str))
            {
                rebuilt.restored_state = parse_task_state(before);
            }
        }
        kind if kind == TASK_STARTED.name
            || kind == TASK_CLAIMED.name
            || kind == TASK_UNCLAIMED.name
            || kind == "task.returned" =>
        {
            rebuilt.live_scope_changed = true;
        }
        "task.accepted" | "task.declined" => {
            if let Some(decision) = uuid_meta(event, "decision") {
                rebuilt.dropped_verdicts.insert(decision.to_string());
            }
        }
        "task.item_verified" => {
            if let (Some(ver), Some(item)) = (
                event.refs.version,
                event.metadata.get("item").and_then(Value::as_str),
            ) {
                *rebuilt
                    .dropped_outcome_counts
                    .entry((ver, item.to_owned()))
                    .or_default() += 1;
            }
        }
        _ => {}
    }
    Ok(())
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
    let declined_ids: Vec<Uuid> = batch
        .declined_or_dismissed_requests
        .iter()
        .copied()
        .collect();
    if declined_ids.is_empty() {
        return Ok(());
    }
    let tx = read.handle.transaction();
    let children = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .children(&declined_ids)
        .await?;
    let entry_ids: Vec<Uuid> = children
        .iter()
        .filter_map(|(child, _)| {
            matches!(child.status.as_str(), "rejected" | "dismissed").then_some(child.knowledge_id)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let entries: HashMap<Uuid, _> = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&entry_ids)
        .await?
        .into_iter()
        .map(|entry| (entry.id, entry))
        .collect();
    for (child, loaded_entry) in children {
        if !matches!(child.status.as_str(), "rejected" | "dismissed") {
            continue;
        }
        let Some(entry) = loaded_entry
            .as_ref()
            .or_else(|| entries.get(&child.knowledge_id))
        else {
            continue;
        };
        if proposal_outdated(&child, entry) || is_rule_change(entry, &child) {
            return Err(reset_revision());
        }
    }
    Ok(())
}

fn empty_rebuilt(revision: String) -> RebuiltChanges {
    RebuiltChanges {
        revision,
        dropped_checkpoints: BTreeSet::new(),
        dropped_requests: BTreeSet::new(),
        dropped_children: BTreeSet::new(),
        dropped_files: BTreeSet::new(),
        dropped_file_versions: BTreeSet::new(),
        dropped_results: BTreeSet::new(),
        dropped_verdicts: BTreeSet::new(),
        dropped_outcome_counts: HashMap::new(),
        reopened_requests: HashMap::new(),
        restored_state: None,
        live_scope_changed: false,
        has_existing_child_change: false,
    }
}

fn uuid_meta(event: &Event, key: &str) -> Option<Uuid> {
    event
        .metadata
        .get(key)
        .and_then(Value::as_str)
        .and_then(stored_id)
}

fn parse_task_state(state: &str) -> Option<TaskState> {
    match state {
        "planned" => Some(TaskState::Planned),
        "working" => Some(TaskState::Working),
        "waiting" => Some(TaskState::Waiting),
        "done" => Some(TaskState::Done),
        "failed" => Some(TaskState::Failed),
        "canceled" => Some(TaskState::Canceled),
        _ => None,
    }
}

struct Token {
    version: u8,
    event_id: Uuid,
    floor: Option<(i64, u32)>,
    fingerprint: [u8; 32],
    uncommitted: bool,
}

fn to_secs_nanos(at: DateTimeWithTimeZone) -> (i64, u32) {
    let utc = at.with_timezone(&Utc);
    (utc.timestamp(), utc.timestamp_subsec_nanos())
}

fn from_secs_nanos((secs, nanos): (i64, u32)) -> Option<DateTimeWithTimeZone> {
    DateTime::from_timestamp(secs, nanos).map(|dt| dt.fixed_offset())
}

fn cipher_for(read: &OutlineRead<'_>) -> Result<(LessSafeKey, String), TaskError> {
    let key = UnboundKey::new(&AES_256_GCM_SIV, &read.state.task_outline_text_key())
        .map_err(|_| anyhow::anyhow!("Could not initialize outline text revision key"))?;
    let aad = format!(
        "task-outline-text:{}:{}:{}",
        read.task.tenant_id, read.task.space_id, read.task.id
    );
    Ok((LessSafeKey::new(key), aad))
}

fn seal_token(read: &OutlineRead<'_>, token: &Token) -> Result<String, TaskError> {
    let (cipher, aad) = cipher_for(read)?;
    let mut bytes = Vec::with_capacity(TOKEN_LEN + AES_256_GCM_SIV.tag_len());
    bytes.push(token.version);
    bytes.extend_from_slice(token.event_id.as_bytes());
    let (has_floor, secs, nanos) = match token.floor {
        Some((secs, nanos)) => (1_u8, secs, nanos),
        None => (0_u8, 0_i64, 0_u32),
    };
    bytes.push(has_floor);
    bytes.extend_from_slice(&secs.to_le_bytes());
    bytes.extend_from_slice(&nanos.to_le_bytes());
    bytes.extend_from_slice(&token.fingerprint);
    bytes.push(u8::from(token.uncommitted));
    let nonce = Nonce::assume_unique_for_key([0_u8; NONCE_LEN]);
    cipher
        .seal_in_place_append_tag(nonce, Aad::from(aad.as_bytes()), &mut bytes)
        .map_err(|_| anyhow::anyhow!("Could not seal outline text revision"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn open_token(read: &OutlineRead<'_>, encoded: &str) -> Result<Token, TaskError> {
    if encoded.len() > lorebay_http::DEFAULT_BODY_LIMIT {
        return Err(reset_revision());
    }
    let mut bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| reset_revision())?;
    let (cipher, aad) = cipher_for(read)?;
    let nonce = Nonce::assume_unique_for_key([0_u8; NONCE_LEN]);
    let body = cipher
        .open_in_place(nonce, Aad::from(aad.as_bytes()), &mut bytes)
        .map_err(|_| reset_revision())?;
    if body.len() != TOKEN_LEN || body[0] != TEXT_REVISION_VERSION {
        return Err(reset_revision());
    }
    let event_id = Uuid::from_slice(&body[1..17]).map_err(|_| reset_revision())?;
    let has_floor = body[17];
    let secs = i64::from_le_bytes(body[18..26].try_into().map_err(|_| reset_revision())?);
    let nanos = u32::from_le_bytes(body[26..30].try_into().map_err(|_| reset_revision())?);
    let floor = match has_floor {
        0 => None,
        1 => Some((secs, nanos)),
        _ => return Err(reset_revision()),
    };
    let fingerprint: [u8; 32] = body[30..62].try_into().map_err(|_| reset_revision())?;
    let uncommitted = match body[62] {
        0 => false,
        1 => true,
        _ => return Err(reset_revision()),
    };
    Ok(Token {
        version: body[0],
        event_id,
        floor,
        fingerprint,
        uncommitted,
    })
}
