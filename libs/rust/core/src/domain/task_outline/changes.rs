use std::collections::{BTreeMap, BTreeSet, HashMap};

use lorebay_storage::{TombstoneWindow, read_tombstone_window};
use lorebay_types::Sha256;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::cursor::Revision;
use super::{
    OutlineRead, Records, TaskError, TaskOutlineContent as Content, TaskOutlineHeaderField as Field,
};
use crate::events::{
    EVENT_RETENTION, Event, FILE_LINKED, FILE_VERSION_DELETED, Position, REQUEST_DECISION_VOIDED,
    backfill_position, outline_event_id, read_events,
};
use crate::repository::{PersonRequestRepository, TaskRepository};
use crate::{Allowance, CallContext, CallOperation, CallTarget};

const EVENT_LIMIT: u64 = 500;
const TOMBSTONE_LIMIT: u64 = 500;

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
    pub fn check_visibility(&self, records: &Records) -> Result<(), TaskError> {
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

    pub fn includes(&self, id: Uuid, content: &Content) -> bool {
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
            || age as u128 >= EVENT_RETENTION.as_millis()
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
        let events = read_events(tx, base.position, EVENT_LIMIT + 1)
            .await
            .map_err(anyhow::Error::from)?;
        let events = events
            .into_iter()
            .take_while(|event| event.position <= through)
            .collect::<Vec<_>>();
        if events.len() as u64 > EVENT_LIMIT
            || events.last().is_none_or(|event| event.position != through)
        {
            return Err(reset());
        }
        Self::select(read, events).await
    }

    async fn select(read: &OutlineRead<'_>, mut events: Vec<Event>) -> Result<Self, TaskError> {
        let tx = read.handle.transaction();
        events.retain(|event| {
            event.tenant_id == Some(read.task.tenant_id)
                && event.refs.space_id == Some(read.task.space_id)
                && !matches!(
                    event.kind.as_str(),
                    "request.reminder_due" | "file.store_ended" | "file.bytes_freed"
                )
        });
        let requests = request_tasks(read, &events).await?;
        let mut changes = Self::default();
        let mut other = BTreeSet::new();
        for event in events {
            let Some(record) = &event.refs.record else {
                continue;
            };
            let request = request_id(&event);
            let task = match (request, record.kind.as_str()) {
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
            };
            if task == Some(read.task.id) {
                let (kind, id) =
                    request.map_or((record.kind.as_str(), record.id), |id| ("request", id));
                changes.task_event(&event, kind, id)?;
            } else if let Some(task) = task {
                other.insert(task);
            }
        }
        changes.children = TaskRepository::builder()
            .connection(tx)
            .build()
            .by_ids(&other.into_iter().collect::<Vec<_>>())
            .await?
            .into_iter()
            .filter(|row| {
                row.parent_id == Some(read.task.id)
                    && row.tenant_id == read.task.tenant_id
                    && row.space_id == read.task.space_id
            })
            .map(|row| row.id)
            .collect();
        Ok(changes)
    }

    fn task_event(&mut self, event: &Event, record: &str, id: Uuid) -> Result<(), TaskError> {
        if event.kind == FILE_VERSION_DELETED.name
            || event.operation == "DeleteTask"
            || event.kind == REQUEST_DECISION_VOIDED.name
            || (event.kind == FILE_LINKED.name
                && event
                    .metadata
                    .get("created")
                    .and_then(serde_json::Value::as_bool)
                    != Some(true))
        {
            return Err(reset());
        }
        match record {
            "checkpoint" => {
                self.checkpoints.insert(id);
                self.fields.extend([Field::Summary, Field::Timing]);
            }
            "request" => {
                self.requests.insert(id);
                self.fields.insert(Field::Summary);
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
                self.fields.extend([Field::Summary, Field::Draft]);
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

#[derive(Deserialize, PartialEq, Serialize)]
pub(super) struct Guard {
    from: Option<DateTimeWithTimeZone>,
    fingerprint: String,
    allowed: Vec<bool>,
}

impl Guard {
    pub async fn read(
        read: &OutlineRead<'_>,
        from: Option<DateTimeWithTimeZone>,
    ) -> Result<Self, TaskError> {
        let window = read_tombstone_window(
            read.handle.transaction(),
            read.task.tenant_id,
            from,
            TOMBSTONE_LIMIT,
        )
        .await
        .map_err(anyhow::Error::from)?;
        let fingerprint = match window {
            TombstoneWindow::Count(count) => format!("count:{count}"),
            TombstoneWindow::Ids(mut ids) => {
                ids.sort_unstable();
                let mut hash = Sha256::new();
                for id in ids {
                    hash.update(id.as_bytes());
                }
                hash.finish_hex()
            }
        };
        let space = read.task.space_id.to_string();
        let calls = ["get_file", "get_request", "get_knowledge"].map(|operation| CallContext {
            caller: read.caller,
            operation: CallOperation::Read(operation),
            target: CallTarget::Space(&space),
            space: None,
            person_add: None,
            new_agent: false,
        });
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
        read: &OutlineRead<'_>,
        floor: Option<DateTimeWithTimeZone>,
    ) -> Result<(), TaskError> {
        if floor < self.from || *self != Self::read(read, self.from).await? {
            return Err(reset());
        }
        Ok(())
    }
}

pub(super) fn reset() -> TaskError {
    TaskError::Validation {
        field: "since",
        code: "invalid",
        detail: "Read the outline again.".into(),
    }
}

async fn request_tasks(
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

fn request_id(event: &Event) -> Option<Uuid> {
    let record = event.refs.record.as_ref()?;
    if record.kind == "request" {
        return Some(record.id);
    }
    event.metadata.get("request")?.as_str()?.parse().ok()
}
