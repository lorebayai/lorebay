use std::collections::{BTreeSet, HashMap, HashSet};

use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::digest::{Context, SHA256};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::Value;
use uuid::Uuid;

use super::super::changes::{
    EVENT_LIMIT, changed_children, erasure_fingerprint, event_task, filter_space_outline_events,
    has_knowledge_conflict, is_unrebuildable_base, knowledge_events, request_id, request_tasks,
    reset_for, resets_context,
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
    EVENT_RETENTION, Event, FILE_LINKED, FILE_UPLOADED, KNOWLEDGE_APPROVED, KNOWLEDGE_DECLINED,
    KNOWLEDGE_DISMISSED, KNOWLEDGE_OUT_OF_DATE, KNOWLEDGE_PROPOSED, REQUEST_CREATED, REQUEST_HELD,
    REQUEST_HOLD_TAKEN_BACK, REQUEST_PASSED_ON, REQUEST_RESOLVED, REQUEST_REVISED, REQUEST_STALE,
    REQUEST_WITHDRAWN, TASK_CANCELED, TASK_CHANGED, TASK_CHECKPOINT_ADDED, TASK_CLAIMED,
    TASK_PLANNED, TASK_STARTED, TASK_UNCLAIMED, event_by_id, events_in_seq_window,
    tenant_events_since, tenant_head_event, tenant_max_seq,
};
use crate::repository::KnowledgeProposalRepository;

const TEXT_REVISION_VERSION: u8 = 2;
const SEQ_WINDOW_SIZE: i64 = 10_000;
const WINDOW_DIGEST_LEN: usize = 12;
const TOKEN_LEN: usize = 82;

#[derive(Default)]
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

pub(super) fn reset_revision() -> TaskError {
    reset_for("revision")
}

pub(super) async fn issue_revision(read: &OutlineRead<'_>) -> Result<String, TaskError> {
    let tx = read.handle.transaction();
    let head = tenant_head_event(tx, read.task.tenant_id)
        .await
        .map_err(anyhow::Error::from)?;
    let (event_id, max_seq, window_digest) = match head {
        Some((pos, id)) => {
            let max_seq = tenant_max_seq(tx, read.task.tenant_id)
                .await
                .map_err(anyhow::Error::from)?
                .unwrap_or(pos.seq);
            let digest = seq_window_digest(read, max_seq).await?;
            (id, max_seq, digest)
        }
        None => (Uuid::nil(), 0, [0_u8; WINDOW_DIGEST_LEN]),
    };
    let floor = lorebay_storage::tombstone_window_start(tx)
        .await
        .map_err(anyhow::Error::from)?;
    let token = RevisionToken {
        event_id,
        floor: floor.map(|at| {
            let utc = at.with_timezone(&Utc);
            (utc.timestamp(), utc.timestamp_subsec_nanos())
        }),
        fingerprint: erasure_fingerprint(tx, read.task.tenant_id, floor).await?,
        max_seq,
        window_digest,
    };
    seal_token(read, &token)
}

pub(super) async fn open_and_read_changes(
    read: &OutlineRead<'_>,
    encoded: &str,
) -> Result<RebuiltChanges, TaskError> {
    let token = open_token(read, encoded)?;
    let tx = read.handle.transaction();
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
    if current_floor < token.floor
        || erasure_fingerprint(tx, read.task.tenant_id, token_floor).await? != token.fingerprint
    {
        return Err(reset_revision());
    }
    let events = read_events_since(read, &token).await?;
    analyze_events(read, encoded.to_owned(), events).await
}

async fn seq_window_digest(
    read: &OutlineRead<'_>,
    max_seq: i64,
) -> Result<[u8; WINDOW_DIGEST_LEN], TaskError> {
    let rows = events_in_seq_window(
        read.handle.transaction(),
        read.task.tenant_id,
        read.task.space_id,
        max_seq.saturating_sub(SEQ_WINDOW_SIZE),
        max_seq,
    )
    .await
    .map_err(anyhow::Error::from)?;
    let mut ctx = Context::new(&SHA256);
    ctx.update(&(rows.len() as u64).to_le_bytes());
    for (xid, seq, id) in rows {
        ctx.update(&xid.to_le_bytes());
        ctx.update(&seq.to_le_bytes());
        ctx.update(id.as_bytes());
    }
    let full = ctx.finish();
    let mut out = [0_u8; WINDOW_DIGEST_LEN];
    out.copy_from_slice(&full.as_ref()[..WINDOW_DIGEST_LEN]);
    Ok(out)
}

async fn read_events_since(
    read: &OutlineRead<'_>,
    token: &RevisionToken,
) -> Result<Vec<Event>, TaskError> {
    let tx = read.handle.transaction();
    if token.event_id.is_nil() {
        return tenant_head_event(tx, read.task.tenant_id)
            .await
            .map_err(anyhow::Error::from)?
            .is_none()
            .then(Vec::new)
            .ok_or_else(reset_revision);
    }
    let Some(base) = event_by_id(tx, token.event_id)
        .await
        .map_err(anyhow::Error::from)?
    else {
        return Err(reset_revision());
    };
    if seq_window_digest(read, token.max_seq).await? != token.window_digest {
        return Err(reset_revision());
    }
    let mut events = tenant_events_since(
        tx,
        read.task.tenant_id,
        base.position.xid,
        token.max_seq,
        EVENT_LIMIT + 1,
    )
    .await
    .map_err(anyhow::Error::from)?;
    if events.is_empty() {
        return Ok(Vec::new());
    }
    let age = read
        .state
        .read_time()
        .signed_duration_since(base.occurred_at);
    if age < TimeDelta::zero() || age.to_std().is_ok_and(|d| d >= EVENT_RETENTION) {
        return Err(reset_revision());
    }
    if events.len() as u64 > EVENT_LIMIT {
        return Err(reset_revision());
    }
    events.retain(|event| {
        ![REQUEST_HELD.name, REQUEST_HOLD_TAKEN_BACK.name].contains(&event.kind.as_str())
    });
    if events.iter().any(|event| resets_context(read, event)) {
        return Err(reset_revision());
    }
    filter_space_outline_events(read, &mut events);
    Ok(events)
}

async fn analyze_events(
    read: &OutlineRead<'_>,
    revision: String,
    events: Vec<Event>,
) -> Result<RebuiltChanges, TaskError> {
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
    for event in &events {
        let Some(record) = &event.refs.record else {
            continue;
        };
        let req_id = request_id(event);
        match event_task(event, req_id, &req_map) {
            Some(id) if id == read.task.id => {
                let kind_id = if record.kind == "task" {
                    ("task", record.id)
                } else {
                    req_id.map_or((record.kind.as_str(), record.id), |id| ("request", id))
                };
                apply_task_event(&mut rebuilt, &mut batch, event, kind_id)?;
            }
            Some(task_id) => {
                other.insert(task_id);
                if event.kind == TASK_PLANNED.name {
                    planned.insert(task_id);
                }
            }
            None => {}
        }
    }
    for id in changed_children(read, other, &planned).await? {
        if planned.contains(&id) {
            rebuilt.dropped_children.insert(id);
        } else {
            rebuilt.has_existing_child_change = true;
        }
    }
    finalize_batch_checks(read, &batch).await?;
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

fn apply_task_event(
    rebuilt: &mut RebuiltChanges,
    batch: &mut BatchCheck,
    event: &Event,
    (kind, id): (&str, Uuid),
) -> Result<(), TaskError> {
    if is_unrebuildable_base(event)
        || event.kind == REQUEST_REVISED.name
        || event.kind == REQUEST_PASSED_ON.name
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
        "file" if event.kind == FILE_UPLOADED.name => {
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
    if kind == TASK_FINISHED.name {
        rebuilt.live_scope_changed = true;
        rebuilt.dropped_results.extend(event.refs.version);
    } else if kind == TASK_CHANGED.name {
        if event.operation == "ChangeTask" {
            rebuilt.live_scope_changed = true;
        } else if rebuilt.restored_state.is_none()
            && let Some(before) = event
                .states
                .as_ref()
                .and_then(|s| s.before.as_deref())
                .or_else(|| event.metadata.get("before").and_then(Value::as_str))
        {
            rebuilt.restored_state = TaskState::try_from(before).ok();
        }
    } else if [
        TASK_CANCELED.name,
        TASK_STARTED.name,
        TASK_CLAIMED.name,
        TASK_UNCLAIMED.name,
    ]
    .contains(&kind)
    {
        rebuilt.live_scope_changed = true;
    } else if [TASK_ACCEPTED.name, TASK_DECLINED.name, TASK_RETURNED.name].contains(&kind) {
        if kind == TASK_RETURNED.name {
            rebuilt.live_scope_changed = true;
        }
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
    max_seq: i64,
    window_digest: [u8; WINDOW_DIGEST_LEN],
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

fn seal_token(read: &OutlineRead<'_>, token: &RevisionToken) -> Result<String, TaskError> {
    let (cipher, aad) = cipher_for(read)?;
    let mut bytes = Vec::with_capacity(TOKEN_LEN + AES_256_GCM_SIV.tag_len());
    bytes.push(TEXT_REVISION_VERSION);
    bytes.extend_from_slice(token.event_id.as_bytes());
    let (has_floor, secs, nanos) = token.floor.map_or((0_u8, 0_i64, 0_u32), |(s, n)| (1, s, n));
    bytes.push(has_floor);
    bytes.extend_from_slice(&secs.to_le_bytes());
    bytes.extend_from_slice(&nanos.to_le_bytes());
    bytes.extend_from_slice(&token.fingerprint);
    bytes.extend_from_slice(&token.max_seq.to_le_bytes());
    bytes.extend_from_slice(&token.window_digest);
    cipher
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key([0_u8; NONCE_LEN]),
            Aad::from(aad.as_bytes()),
            &mut bytes,
        )
        .map_err(|_| anyhow::anyhow!("Could not seal outline text revision"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn open_token(read: &OutlineRead<'_>, encoded: &str) -> Result<RevisionToken, TaskError> {
    if encoded.len() > lorebay_http::DEFAULT_BODY_LIMIT {
        return Err(reset_revision());
    }
    let mut bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| reset_revision())?;
    let (cipher, aad) = cipher_for(read)?;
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
    let max_seq = i64::from_le_bytes(body[62..70].try_into().map_err(|_| reset_revision())?);
    Ok(RevisionToken {
        event_id,
        floor,
        fingerprint: body[30..62].try_into().map_err(|_| reset_revision())?,
        max_seq,
        window_digest: body[70..82].try_into().map_err(|_| reset_revision())?,
    })
}
