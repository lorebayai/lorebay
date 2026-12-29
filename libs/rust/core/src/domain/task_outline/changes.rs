use std::collections::{BTreeMap, BTreeSet, HashMap};

use aws_lc_rs::digest::{Context, SHA256};
use lorebay_messages::message;
use lorebay_storage::{TombstoneWindow, read_tombstone_window};
use sea_orm::DatabaseTransaction;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::cursor::{CursorRead, Revision, Subject};
use super::{
    OutlineRead, Records, TaskError, TaskOutlineContent as Content, TaskOutlineHeaderField as Field,
};
use crate::domain::stored::stored_id;
use crate::entity::space_person_request;
use crate::events::{
    Event, FILE_LINKED, FILE_VERSION_DELETED, KNOWLEDGE_APPROVED, KNOWLEDGE_EDITED,
    KNOWLEDGE_REMOVED, KNOWLEDGE_RESTORED, KNOWLEDGE_RULE_CHANGED, KNOWLEDGE_TAKEN_BACK, Position,
    REQUEST_ANSWER_NOT_SENT, REQUEST_DECISION_VOIDED, REQUEST_HELD, REQUEST_HOLD_TAKEN_BACK,
    TASK_PLANNED, TASK_VERDICT_VOIDED, backfill_position, outline_event_id, read_events,
};
use crate::repository::{PersonRequestRepository, TaskRepository};
use crate::{Allowance, CallContext, CallOperation, CallTarget, messages};

pub(in crate::domain) const OUTSIDE_OUTLINE: [&str; 4] = [
    "request.opened",
    "request.reminder_due",
    "file.store_ended",
    "file.bytes_freed",
];

#[derive(Default, PartialEq)]
pub(super) struct Changes {
    pub fields: BTreeSet<Field>,
    pub completion: bool,
    pub checkpoints: BTreeSet<Uuid>,
    pub children: BTreeSet<Uuid>,
    pub files: BTreeMap<Uuid, u64>,
    pub requests: BTreeSet<Uuid>,
    pub results: BTreeSet<i64>,
}

impl Changes {
    pub fn filter_records(
        &self,
        records: &mut Records,
        first_new: Option<i64>,
    ) -> Result<(), TaskError> {
        // A new chapter can take any record whose timestamp follows its checkpoint.
        records.retain(|key, content| {
            first_new.is_some_and(|first| key.0 >= first) || self.includes(key.3, content)
        });
        let children = records
            .iter()
            .filter_map(|(key, content)| matches!(content, Content::Child(_)).then_some(key.3))
            .collect();
        let files = records
            .values()
            .filter_map(|content| match content {
                Content::File(file) => file.file.id.parse().ok(),
                _ => None,
            })
            .collect::<BTreeSet<Uuid>>();
        if !self.children.is_subset(&children) || self.files.keys().any(|id| !files.contains(id)) {
            return Err(reset());
        }
        Ok(())
    }

    pub fn only_summary(&self) -> bool {
        self.results.is_empty()
            && self
                .header_fields()
                .iter()
                .all(|field| matches!(field, Field::Summary | Field::Timing))
    }

    pub fn header_fields(&self) -> Vec<Field> {
        self.fields
            .iter()
            .copied()
            .chain(
                [
                    (!self.children.is_empty(), Field::Children),
                    (!self.requests.is_empty(), Field::Requests),
                    (self.completion || !self.files.is_empty(), Field::Files),
                ]
                .into_iter()
                .filter_map(|(changed, field)| changed.then_some(field)),
            )
            .collect()
    }

    fn includes(&self, id: Uuid, content: &Content) -> bool {
        match content {
            Content::Child(_) => self.children.contains(&id),
            Content::Request(_) | Content::RequestLink(_) | Content::Outcome(_) => {
                self.requests.contains(&id)
            }
            Content::File(file) | Content::LinkStatus(file) => {
                self.completion
                    || file
                        .file
                        .id
                        .parse()
                        .ok()
                        .and_then(|id| self.files.get(&id))
                        .is_some_and(|version| file.file.version.unwrap_or_default() >= *version)
            }
            Content::Result(row) => self.results.contains(&row.version),
            Content::Verdict(row) => self.results.contains(&row.version),
            Content::Decision(version, _)
            | Content::OpenNote(version, _)
            | Content::Verification(version, _)
            | Content::VerificationOutcome(version, _, _) => self.results.contains(version),
            Content::Checkpoint(_) => self.checkpoints.contains(&id),
        }
    }

    pub async fn read(
        read: &OutlineRead<'_>,
        base: &Revision,
        through: Position,
        continuation: bool,
    ) -> Result<Self, TaskError> {
        let tx = read.handle.transaction();
        let age = read.state.now_millis()?.saturating_sub(base.issued_at);
        if age < 0
            || age as u128 >= read.state.settings().core.changes_kept.as_millis()
            || (!continuation && base.parent_id != read.task.parent_id)
            || base.position > through
            || (base.position != Position::START
                && (base.position < backfill_position(tx).await.map_err(anyhow::Error::from)?
                    || base.anchor.is_none()
                    || outline_event_id(tx, base.position).await? != base.anchor))
        {
            return Err(reset());
        }
        if base.position == through {
            return Ok(Self::default());
        }
        let events = load_outline_events(read, base.position, Some(through), "since").await?;
        Self::select(read, events).await
    }

    async fn select(read: &OutlineRead<'_>, mut events: Vec<Event>) -> Result<Self, TaskError> {
        let count_reader = request_count_reader(read, &events);
        filter_space_outline_events(read, &mut events);
        let requests = request_tasks(read, &events).await?;
        let mut changes = Self::default();
        let mut other = BTreeSet::new();
        let mut planned = BTreeSet::new();
        let mut refresh_titles = false;
        for event in &events {
            let Some(record) = &event.refs.record else {
                continue;
            };
            let request = request_id(event);
            let task = event_task(event, request, &requests);
            if task == Some(read.task.id) {
                let (kind, id) =
                    request.map_or((record.kind.as_str(), record.id), |id| ("request", id));
                changes.task_event(event, kind, id)?;
                refresh_titles |= kind == "task"
                    && matches!(event.operation.as_str(), "ChangeTask" | "FinishTask");
            } else if let Some(task) = task {
                other.insert(task);
                if event.kind == TASK_PLANNED.name {
                    planned.insert(task);
                }
            }
        }
        changes.children = changed_children(read, other, &planned).await?;
        changes
            .refresh_requests(read, &events, refresh_titles, count_reader)
            .await?;
        if changes != Self::default() {
            changes.fields.insert(Field::Summary);
        }
        Ok(changes)
    }

    async fn refresh_requests(
        &mut self,
        read: &OutlineRead<'_>,
        events: &[Event],
        refresh_titles: bool,
        count_reader: Option<Uuid>,
    ) -> Result<(), TaskError> {
        let knowledge = knowledge_events(events, None);
        if !refresh_titles && count_reader.is_none() && knowledge.is_empty() {
            return Ok(());
        }
        let rows = read.repo().requests().await?;
        if has_knowledge_conflict(&rows, &knowledge, None) {
            return Err(reset());
        }
        for row in rows {
            if (refresh_titles && matches!(row.kind.as_str(), "question" | "approval" | "result"))
                || (row.status == "pending"
                    && row.requester_agent_id.is_some()
                    && count_reader.is_some_and(|person| row.waits_on == Some(person)))
            {
                self.requests.insert(row.id);
            }
        }
        Ok(())
    }

    fn task_event(&mut self, event: &Event, record: &str, id: Uuid) -> Result<(), TaskError> {
        if is_unrebuildable_base(event) {
            return Err(reset());
        }
        match record {
            "checkpoint" => {
                self.checkpoints.insert(id);
                self.fields.extend([Field::Timing, Field::Draft]);
            }
            "request" => {
                self.requests.insert(id);
            }
            "file" => {
                let version = event
                    .refs
                    .version
                    .and_then(|number| u64::try_from(number).ok())
                    .unwrap_or_default()
                    .saturating_sub(1);
                self.files
                    .entry(id)
                    .and_modify(|previous| *previous = (*previous).min(version))
                    .or_insert(version);
                self.fields.insert(Field::Draft);
            }
            "task" if event.kind.starts_with("task.") => {
                self.fields.insert(Field::Summary);
                match event.kind.as_str() {
                    "task.finished" | "task.canceled" => {
                        self.completion |= event.kind == "task.finished";
                        self.fields.extend([Field::Timing, Field::Draft]);
                    }
                    "task.changed" => {
                        self.fields.insert(Field::Draft);
                    }
                    "task.started" | "task.claimed" | "task.returned" | "task.unclaimed" => {
                        self.fields.insert(Field::Timing);
                    }
                    _ => {}
                }
                self.results.extend(event.refs.version);
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) async fn load_outline_events(
    read: &OutlineRead<'_>,
    after: Position,
    through: Option<Position>,
    field: &'static str,
) -> Result<Vec<Event>, TaskError> {
    load_events(
        &CursorRead {
            handle: read.handle,
            state: read.state,
            caller: read.caller,
            subject: Subject::Task(read.task),
        },
        after,
        through,
        field,
    )
    .await
}

pub(in crate::domain) async fn load_events(
    read: &CursorRead<'_>,
    after: Position,
    through: Option<Position>,
    field: &'static str,
) -> Result<Vec<Event>, TaskError> {
    let limit = read.state.settings().core.tasks.outline_changes;
    let mut events = read_events(read.handle.transaction(), after, limit + 1)
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(through) = through {
        events.retain(|event| event.position <= through);
        if events.len() as u64 > limit
            || events.last().is_none_or(|event| event.position != through)
        {
            return Err(reset_for(field));
        }
    } else if events.len() as u64 > limit {
        return Err(reset_for(field));
    }
    // A held Not me is its holder's alone: nothing in the outline changes until it settles.
    events.retain(|event| {
        ![
            REQUEST_ANSWER_NOT_SENT.name,
            REQUEST_HELD.name,
            REQUEST_HOLD_TAKEN_BACK.name,
        ]
        .contains(&event.kind.as_str())
            && event.tenant_id == Some(read.subject.scope().1)
    });
    if events
        .iter()
        .any(|event| resets_space_context(read.subject.scope().2, event))
    {
        return Err(reset_for(field));
    }
    Ok(events)
}

pub(super) fn filter_space_outline_events(read: &OutlineRead<'_>, events: &mut Vec<Event>) {
    events.retain(|event| {
        event.refs.space_id == Some(read.task.space_id)
            && !OUTSIDE_OUTLINE.contains(&event.kind.as_str())
    });
}

pub(in crate::domain) fn event_task(
    event: &Event,
    request: Option<Uuid>,
    requests: &HashMap<Uuid, Uuid>,
) -> Option<Uuid> {
    let record = event.refs.record.as_ref()?;
    match (request, record.kind.as_str()) {
        (Some(id), _) => requests
            .get(&id)
            .copied()
            .or_else(|| event.metadata.get("task_id")?.as_str()?.parse().ok()),
        (_, "task") => Some(record.id),
        (_, "checkpoint" | "file") => event
            .refs
            .outermost
            .as_ref()
            .filter(|outer| outer.kind == "task")
            .map(|outer| outer.id),
        _ => None,
    }
}

pub(super) fn is_unrebuildable_base(event: &Event) -> bool {
    event.kind == FILE_VERSION_DELETED.name
        || event.operation == "DeleteTask"
        || event.kind == REQUEST_DECISION_VOIDED.name
        || event.kind == TASK_VERDICT_VOIDED.name
        || (event.kind == FILE_LINKED.name
            && event
                .metadata
                .get("created")
                .and_then(serde_json::Value::as_bool)
                != Some(true))
}

pub(super) fn knowledge_events<'a>(events: &'a [Event], extra: Option<&str>) -> Vec<&'a Event> {
    events
        .iter()
        .filter(|event| {
            let k = event.kind.as_str();
            k == KNOWLEDGE_APPROVED.name
                || k == KNOWLEDGE_EDITED.name
                || k == KNOWLEDGE_REMOVED.name
                || k == KNOWLEDGE_RESTORED.name
                || k == KNOWLEDGE_RULE_CHANGED.name
                || k == KNOWLEDGE_TAKEN_BACK.name
                || extra.is_some_and(|e| k == e)
        })
        .collect()
}

pub(super) fn has_knowledge_conflict(
    rows: &[space_person_request::Model],
    events: &[&Event],
    extra: Option<&str>,
) -> bool {
    !events.is_empty()
        && rows.iter().any(|row| {
            row.kind == "knowledge"
                && events.iter().any(|event| {
                    (event.kind == KNOWLEDGE_TAKEN_BACK.name
                        && event.metadata.get("mark_id").is_none())
                        || extra.is_some_and(|e| event.kind == e)
                        || (event.kind != KNOWLEDGE_TAKEN_BACK.name
                            && request_id(event) != Some(row.id))
                })
        })
}

fn resets_space_context(space_id: Uuid, event: &Event) -> bool {
    let space = event.refs.space_id;
    // A rename updates agent memberships across the tenant in one write.
    matches!(
        event.kind.as_str(),
        "agent.renamed"
            | "person.changed"
            | "person.grants_changed"
            | "person.space_role_cap_changed"
    ) || (event.kind == "space.hold_changed" && space.is_none())
        || (space == Some(space_id)
            && matches!(
                event.kind.as_str(),
                "space.changed"
                    | "space.hold_changed"
                    | "space.archived"
                    | "space.restored"
                    | "member.changed"
                    | "member.left"
                    | "member.removed"
                    | "member.added"
                    | "member.joined"
                    | "agent.removed_from_space"
            ))
}

fn request_count_reader(read: &OutlineRead<'_>, events: &[Event]) -> Option<Uuid> {
    if read.caller.is_agent()
        || !events.iter().any(|event| {
            !matches!(
                event.kind.as_str(),
                "request.opened" | "request.reminder_due"
            ) && (event.kind.starts_with("request.") || request_id(event).is_some())
        })
    {
        return None;
    }
    stored_id(read.caller.person_id())
}

pub(super) async fn changed_children(
    read: &OutlineRead<'_>,
    other: BTreeSet<Uuid>,
    planned: &BTreeSet<Uuid>,
) -> Result<BTreeSet<Uuid>, TaskError> {
    let repo = TaskRepository::builder()
        .connection(read.handle.transaction())
        .build();
    let rows = repo.by_ids(&other.into_iter().collect::<Vec<_>>()).await?;
    // Planning a task also renews its parent's claim.
    let parents = rows
        .iter()
        .filter(|row| planned.contains(&row.id))
        .filter_map(|row| row.parent_id)
        .filter(|id| *id != read.task.id)
        .collect::<BTreeSet<_>>();
    Ok(rows
        .into_iter()
        .chain(
            repo.by_ids(&parents.into_iter().collect::<Vec<_>>())
                .await?,
        )
        .filter(|row| {
            row.parent_id == Some(read.task.id)
                && row.tenant_id == read.task.tenant_id
                && row.space_id == read.task.space_id
        })
        .map(|row| row.id)
        .collect())
}

#[derive(Deserialize, PartialEq, Serialize)]
pub(in crate::domain) struct Guard {
    from: Option<DateTimeWithTimeZone>,
    fingerprint: String,
    allowed: Vec<bool>,
}

pub(super) async fn erasure_fingerprint(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    from: Option<DateTimeWithTimeZone>,
    limit: u64,
) -> Result<[u8; 32], TaskError> {
    let window = read_tombstone_window(tx, tenant_id, from, limit)
        .await
        .map_err(anyhow::Error::from)?;
    let mut context = Context::new(&SHA256);
    match window {
        TombstoneWindow::Count(count) => {
            context.update(b"count:");
            context.update(&count.to_le_bytes());
        }
        TombstoneWindow::Ids(mut ids) => {
            ids.sort_unstable();
            context.update(b"ids:");
            for id in ids {
                context.update(id.as_bytes());
            }
        }
    }
    let mut digest = [0_u8; 32];
    digest.copy_from_slice(context.finish().as_ref());
    Ok(digest)
}

impl Guard {
    pub async fn read(
        read: &CursorRead<'_>,
        from: Option<DateTimeWithTimeZone>,
    ) -> Result<Self, TaskError> {
        let digest = erasure_fingerprint(
            read.handle.transaction(),
            read.subject.scope().1,
            from,
            read.state.settings().core.tasks.outline_changes,
        )
        .await?;
        let fingerprint = digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let space = read.subject.scope().2.to_string();
        let calls = read
            .subject
            .reads()
            .iter()
            .map(|operation| CallContext {
                caller: read.caller,
                operation: CallOperation::Read(operation),
                target: CallTarget::Space(&space),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            })
            .collect::<Vec<_>>();
        let allowed = read
            .state
            .allow_caller_policy_batch(read.handle.transaction(), &calls)
            .await?
            .into_iter()
            .map(|allowance| matches!(allowance, Allowance::Allowed))
            .collect();
        Ok(Self {
            from,
            fingerprint,
            allowed,
        })
    }

    pub async fn check(
        &self,
        read: &CursorRead<'_>,
        floor: Option<DateTimeWithTimeZone>,
    ) -> Result<(), TaskError> {
        if floor < self.from || *self != Self::read(read, self.from).await? {
            return Err(reset());
        }
        Ok(())
    }
}

pub(in crate::domain) fn reset() -> TaskError {
    reset_for("since")
}

pub(super) fn reset_for(field: &'static str) -> TaskError {
    TaskError::Validation {
        field,
        code: "invalid",
        detail: message!(messages, "core-validation-failed-outline-since"),
    }
}

pub(super) async fn request_tasks(
    read: &OutlineRead<'_>,
    events: &[Event],
) -> Result<HashMap<Uuid, Uuid>, TaskError> {
    let ids = events.iter().filter_map(request_id).collect::<Vec<_>>();
    Ok(PersonRequestRepository::builder()
        .connection(read.handle.transaction())
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|row| {
            row.tenant_id == read.task.tenant_id && row.space_id == Some(read.task.space_id)
        })
        .filter_map(|row| Some((row.id, row.from_task_id?)))
        .collect())
}

pub(in crate::domain) fn request_id(event: &Event) -> Option<Uuid> {
    let record = event.refs.record.as_ref()?;
    if record.kind == "request" {
        return Some(record.id);
    }
    event.metadata.get("request")?.as_str()?.parse().ok()
}
