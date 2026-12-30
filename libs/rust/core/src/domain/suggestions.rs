use std::collections::{BTreeSet, HashMap};
use std::slice::from_ref;

use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DbErr, Set};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::agent_names;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::short_links::{LinkKind, reserve_link_token, short_link};
use super::stored::{require_stored_id, stored_time};
use super::suggestion_anchors::{
    anchor_records, anchor_records_for_tasks, selected_anchors, visible_anchors,
};
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::tasks::{TaskError, TaskTarget};
use crate::entity::{
    space, space_member_suggestion as suggestion, space_member_suggestion_anchor as anchor,
    space_task,
};
use crate::operation::object_refs;
use crate::repository::{
    AgentActivityRepository, MemberSuggestionAnchorRepository, MemberSuggestionRepository,
    SpaceRepository,
};
use crate::{
    AgentIdentity, Caller, CallerError, LibraryState, NewArrival, PersonRef, SUGGESTIONS_SURFACE,
    Write, WriteOperation, messages,
};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct SuggestionAnchorInput {
    /// A record's key or ID; MCP accepts IDs alone.
    pub record: String,
    #[builder(default = None)]
    #[serde(default)]
    pub revision: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct SuggestTaskInput {
    /// At most 2,000 characters, or the server's lower suggestion limit.
    pub words: String,
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub on: Vec<SuggestionAnchorInput>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct SuggestionAnchor {
    pub record: String,
    pub key: Option<String>,
    pub kind: String,
    pub revision: i64,
    pub current_revision: Option<i64>,
    pub words: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct SuggestionReceipt {
    pub kind: String,
    pub at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct Suggestion {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub task_id: String,
    pub author: PersonRef,
    pub relayed_by: Option<AgentIdentity>,
    pub words: String,
    pub on: Vec<SuggestionAnchor>,
    pub receipts: Vec<SuggestionReceipt>,
    pub waiting: Option<String>,
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
pub enum SuggestionError {
    #[error(transparent)]
    Access(#[from] TaskAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Task(#[from] TaskError),
    TooMany {
        limit: u32,
        retry_at: ApiTime,
    },
    Unsupported,
}

impl SuggestionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Task(error) => error.code(),
            Self::TooMany { .. } => "suggestion.too_many",
            Self::Unsupported => "server.feature_unsupported",
        }
    }

    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Task(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::TooMany { limit, retry_at } => message!(
                messages,
                "core-suggestion-too-many",
                limit = Value::Number(i64::from(*limit)),
                at = Value::Text(retry_at.0.to_rfc3339())
            ),
            Self::Unsupported => message!(messages, "core-suggestions-unsupported"),
        }
    }
}

pub async fn suggest_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: SuggestTaskInput,
) -> Result<Suggestion, SuggestionError> {
    if !write
        .state()
        .settings()
        .released
        .contains(SUGGESTIONS_SURFACE)
    {
        return Err(SuggestionError::Unsupported);
    }
    write
        .begin_operation(caller, WriteOperation::SuggestTask, target.into())
        .await??;
    let task = check_task(write.access(), caller, target.check(TaskAction::Suggest)).await?;
    super::request_relays::relay_gate(
        write,
        caller,
        super::request_relays::RelayTarget::Task(&task),
        (false, super::request_relays::RelayAct::SuggestTask),
    )
    .await
    .map_err(super::task_verdicts::task_relay_error)?;
    let (words, removed) =
        suggestion_words(input.words, write.state().settings().core.texts.suggestion)?;
    let records = anchor_records(write.transaction(), &task).await?;
    let anchors = selected_anchors(&records, input.on)?;
    write.charge_suggestion(caller, task.space_id).await?;
    let row = insert_suggestion(write, caller, &task, words).await?;
    save_anchors(write, &row, anchors).await?;
    write.queue_arrival(
        task.tenant_id,
        NewArrival {
            space_id: Some(task.space_id),
            agent_id: task.holder.or(task.agent_id),
            person_id: None,
            kind: "suggestion",
            request_id: None,
            task_id: Some(task.id),
            source_id: Some(row.id),
            actor_person_id: Some(row.author_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at: row.sent_at,
        },
    );
    write.record(
        WriteOperation::SuggestTask,
        &caller.tenant_id,
        vec![object_refs("suggestion", row.id, Some(task.space_id))],
    );
    let mut sent = suggestions_for_task(write.state(), write.transaction(), caller, &task).await?;
    let mut sent = sent
        .pop()
        .ok_or_else(|| DbErr::Type("Missing sent suggestion".into()))?;
    sent.removed = removed;
    Ok(sent)
}

fn suggestion_words(mut words: String, limit: usize) -> Result<(String, Vec<String>), TaskError> {
    let mut sanitizer = crate::TextSanitizer::new();
    sanitizer.clean(&mut words, "suggestion");
    if words.trim().is_empty() || words.chars().count() > limit {
        return Err(TaskError::Validation {
            field: "words",
            code: "invalid",
            detail: message!(
                messages,
                "core-suggestion-words-invalid",
                limit = Value::Number(i64::try_from(limit).unwrap_or(i64::MAX))
            ),
        });
    }
    Ok((words, sanitizer.into_removals()))
}

async fn insert_suggestion(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    words: String,
) -> Result<suggestion::Model, SuggestionError> {
    let tx = write.transaction();
    let at = stored_time(write.now_millis()?)?;
    let number = SpaceRepository::builder()
        .connection(tx)
        .build()
        .take_number(
            &task.space_id.to_string(),
            space::Column::NextSuggestionNumber,
        )
        .await?;
    let token = reserve_link_token(
        tx,
        LinkKind::Suggestion,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    let row = suggestion::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(task.tenant_id),
        space_id: Set(task.space_id),
        number: Set(number),
        link_token: Set(token),
        task_id: Set(task.id),
        author_person_id: Set(require_stored_id(caller.person_id())?),
        relayed_by_agent_id: Set(caller.agent_id()),
        recipient_agent_id: Set(task.holder.or(task.agent_id)),
        words: Set(words),
        created_at: Set(at),
        updated_at: Set(at),
        sent_at: Set(at),
        picked_up_at: Set(None),
    };
    Ok(MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .insert(row)
        .await?)
}

async fn save_anchors(
    write: &Write<'_>,
    row: &suggestion::Model,
    anchors: Vec<super::suggestion_anchors::AnchorRecord>,
) -> Result<(), DbErr> {
    use crate::entity::space_member_suggestion_anchor::ActiveModel;
    let rows = anchors
        .into_iter()
        .enumerate()
        .map(|(position, anchor)| {
            Ok(ActiveModel {
                tenant_id: Set(row.tenant_id),
                space_id: Set(row.space_id),
                suggestion_id: Set(row.id),
                position: Set(
                    i64::try_from(position).map_err(|error| DbErr::Type(error.to_string()))?
                ),
                key_kind: Set(anchor.kind.into()),
                record_id: Set(Some(anchor.id)),
                record_number: Set(None),
                revision: Set(anchor.revision),
                created_at: Set(row.sent_at),
            })
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    MemberSuggestionAnchorRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(rows)
        .await
}

pub(super) async fn suggestions_for_task(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<Vec<Suggestion>, TaskError> {
    let rows = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .for_task(task.tenant_id, task.space_id, task.id)
        .await?;
    hydrate_suggestions(state, tx, caller, from_ref(&task), rows).await
}

pub(super) async fn hydrate_suggestions(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    caller: &Caller,
    tasks: &[&space_task::Model],
    rows: Vec<suggestion::Model>,
) -> Result<Vec<Suggestion>, TaskError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let task_map: HashMap<Uuid, &space_task::Model> =
        tasks.iter().map(|task| (task.id, *task)).collect();
    let tenant_id = rows[0].tenant_id;
    let (anchors, records_by_task) =
        load_suggestion_anchors(tx, tenant_id, &task_map, &rows).await?;
    let (names, agents, last_calls) = load_suggestion_actors(tx, caller, tenant_id, &rows).await?;
    rows.into_iter()
        .filter_map(|row| {
            let task = task_map.get(&row.task_id).copied()?;
            let records = records_by_task
                .get(&row.task_id)
                .map_or(&[][..], Vec::as_slice);
            let on = visible_anchors(
                records,
                anchors
                    .iter()
                    .filter(|anchor| anchor.suggestion_id == row.id),
            );
            let relayed_by = row.relayed_by_agent_id.map(|id| AgentIdentity {
                id: id.to_string(),
                name: agents.get(&id).cloned().unwrap_or_else(|| id.to_string()),
            });
            let waiting = match waiting_words(state, task, &row, &last_calls, &agents) {
                Ok(waiting) => waiting,
                Err(error) => return Some(Err(error)),
            };
            Some(suggestion_record(
                state,
                task,
                row,
                on,
                (&names, relayed_by, waiting),
            ))
        })
        .collect()
}

type LoadedSuggestionActors = (
    HashMap<String, String>,
    HashMap<Uuid, String>,
    HashMap<Uuid, DateTimeWithTimeZone>,
);

async fn load_suggestion_actors(
    tx: &impl ConnectionTrait,
    caller: &Caller,
    tenant_id: Uuid,
    rows: &[suggestion::Model],
) -> Result<LoadedSuggestionActors, DbErr> {
    let authors: Vec<_> = rows
        .iter()
        .map(|row| row.author_person_id.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names = people_names(tx, &caller.tenant_id, &authors).await?;
    let space_ids: Vec<_> = rows
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let agents = agent_names(tx, &space_ids).await?;
    let last_calls = AgentActivityRepository::builder()
        .connection(tx)
        .build()
        .last_calls(
            tenant_id,
            rows.iter()
                .filter_map(|row| row.recipient_agent_id)
                .collect(),
        )
        .await?;
    Ok((names, agents, last_calls))
}

type LoadedSuggestionAnchors = (
    Vec<anchor::Model>,
    HashMap<Uuid, Vec<super::suggestion_anchors::AnchorRecord>>,
);

async fn load_suggestion_anchors(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    task_map: &HashMap<Uuid, &space_task::Model>,
    rows: &[suggestion::Model],
) -> Result<LoadedSuggestionAnchors, DbErr> {
    let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let anchors = MemberSuggestionAnchorRepository::builder()
        .connection(tx)
        .build()
        .for_suggestions(&ids)
        .await?;
    let anchored_ids: BTreeSet<_> = anchors.iter().map(|anchor| anchor.suggestion_id).collect();
    let anchored_tasks: Vec<_> = rows
        .iter()
        .filter(|row| anchored_ids.contains(&row.id))
        .map(|row| row.task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| task_map.get(&id).copied())
        .collect();
    let records_by_task = if anchored_tasks.is_empty() {
        HashMap::new()
    } else {
        anchor_records_for_tasks(tx, tenant_id, &anchored_tasks).await?
    };
    Ok((anchors, records_by_task))
}

fn waiting_words(
    state: &LibraryState,
    task: &space_task::Model,
    row: &suggestion::Model,
    calls: &HashMap<Uuid, DateTimeWithTimeZone>,
    agents: &HashMap<Uuid, String>,
) -> Result<Option<String>, TaskError> {
    if row.picked_up_at.is_some() {
        return Ok(None);
    }
    if !matches!(task.state.as_str(), "working" | "waiting") {
        return Ok(Some(
            message!(
                messages,
                "core-suggestion-ended",
                task = Value::Text(format_key(KeyKind::Task, task.number))
            )
            .english(),
        ));
    }
    let now = stored_time(state.now_millis()?)?.to_utc();
    let age = (now - row.sent_at.to_utc()).num_hours().max(0);
    let fallback;
    let agent = match row.recipient_agent_id.and_then(|id| agents.get(&id)) {
        Some(name) => name.as_str(),
        None => {
            fallback = message!(messages, "core-suggestion-default-agent").english();
            fallback.as_str()
        }
    };
    let last = row.recipient_agent_id.and_then(|id| calls.get(&id));
    Ok(Some(last.map_or_else(
        || {
            message!(
                messages,
                "core-suggestion-waiting-no-call",
                hours = Value::Number(age),
                agent = Value::Text(agent.into())
            )
            .english()
        },
        |last| {
            message!(
                messages,
                "core-suggestion-waiting",
                hours = Value::Number(age),
                agent = Value::Text(agent.into()),
                last = Value::Number((now - last.to_utc()).num_hours().max(0))
            )
            .english()
        },
    )))
}

fn suggestion_record(
    state: &LibraryState,
    task: &space_task::Model,
    row: suggestion::Model,
    on: Vec<SuggestionAnchor>,
    (names, relayed_by, waiting): (
        &HashMap<String, String>,
        Option<AgentIdentity>,
        Option<String>,
    ),
) -> Result<Suggestion, TaskError> {
    let author = PersonRef::builder()
        .id(row.author_person_id)
        .name(
            names
                .get(&row.author_person_id.to_string())
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing suggestion author".into()))?,
        )
        .build();

    let mut receipts = vec![SuggestionReceipt {
        kind: "sent".into(),
        at: ApiTime(row.sent_at.to_utc()),
    }];
    if let Some(at) = row.picked_up_at {
        receipts.push(SuggestionReceipt {
            kind: "picked_up".into(),
            at: ApiTime(at.to_utc()),
        });
    }
    Ok(Suggestion {
        id: row.id.to_string(),
        key: format_key(KeyKind::Suggestion, row.number),
        short_link: short_link(state.settings(), LinkKind::Suggestion, &row.link_token),
        task_id: encode_task_id(task.random_id),
        author,
        relayed_by,
        words: row.words,
        on,
        receipts,
        waiting,
        removed: Vec::new(),
    })
}
