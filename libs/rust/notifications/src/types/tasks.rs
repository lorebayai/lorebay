use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{Event, TaskReviewState};
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID};
use super::{
    Action, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, moments, open_label,
};
use crate::messages;

pub(crate) const TASKS_FINISHED: &str = "tasks.finished";

const TASKS_CANCELED: &str = "tasks.canceled";
const TASKS_VERDICT: &str = "tasks.verdict";
const FILES_LINK_REPORTED: &str = "files.link_reported";

const FILE_ID: &str = "file_id";
const FILE_KEY: &str = "file_key";
const OWN_PARTY: &str = "own_party";
const STATE: &str = "state";
const TAKEN_FROM: &str = "taken_from";
const TASK_KEY: &str = "task_key";
const VERDICT: &str = "verdict";
const VERSION: &str = "version";

pub(super) fn types() -> [NotificationType; 5] {
    [
        NotificationType::builder()
            .key(FILES_LINK_REPORTED)
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Task))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("file.reported".into(), vec![1])]))
            .handler(Arc::new(TaskNotice::LinkReported))
            .build(),
        NotificationType::builder()
            .key(TASKS_FINISHED)
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Task))
            .email(EmailRule::Never)
            .extra_policies(vec![super::activity_policy(UpdateKind::Result)])
            .moments(BTreeMap::from([("task.finished".into(), vec![1])]))
            .handler(Arc::new(TaskNotice::Finished))
            .build(),
        NotificationType::builder()
            .key(TASKS_CANCELED)
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Task))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("task.canceled".into(), vec![1])]))
            .handler(Arc::new(TaskNotice::Canceled))
            .build(),
        NotificationType::builder()
            .key("tasks.taken_over")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Task))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("task.claimed".into(), vec![1])]))
            .handler(Arc::new(TaskNotice::TakenOver))
            .build(),
        NotificationType::builder()
            .key(TASKS_VERDICT)
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Result))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([
                ("task.accepted".into(), vec![1]),
                ("task.declined".into(), vec![1]),
                ("task.returned".into(), vec![1]),
            ]))
            .handler(Arc::new(TaskNotice::Verdict))
            .build(),
    ]
}

/// Whether an update says a result was delivered on its task.
pub(crate) fn delivered_result(type_key: &str, fields: &Value) -> bool {
    type_key == TASKS_FINISHED && fields.get(STATE).and_then(Value::as_str) == Some(moments::DONE)
}

/// Whether an update says a task failed.
pub(crate) fn failed_task(type_key: &str, fields: &Value) -> bool {
    type_key == TASKS_FINISHED && fields.get(STATE).and_then(Value::as_str) == Some(moments::FAILED)
}

/// The agent that finished the task, when present in its stored fields.
pub(crate) fn result_agent(fields: &Fields) -> Option<Uuid> {
    fields.uuid(AGENT_ID)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TaskNotice {
    Canceled,
    Finished,
    LinkReported,
    TakenOver,
    Verdict,
}

impl TypeHandler for TaskNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        if *self == Self::LinkReported {
            let record = event.refs.record.as_ref().filter(|r| r.kind == "file")?;
            let file_key = record
                .key
                .as_deref()
                .filter(|key| !key.trim().is_empty())
                .or_else(|| event.metadata.get(FILE_KEY).and_then(Value::as_str))?;
            let fields = BTreeMap::from([
                (SPACE_ID.into(), json!(event.refs.space_id?)),
                (AGENT_ID.into(), json!(moments::agent(event)?)),
                (ACTOR_PERSON_ID.into(), json!(moments::actor_person(event))),
                (FILE_ID.into(), json!(record.id)),
                (FILE_KEY.into(), json!(file_key)),
            ]);
            return Some(Fields(fields));
        }
        let state = match self {
            Self::Finished => match event.states.as_ref()?.after.as_deref() {
                Some(state @ (moments::DONE | moments::FAILED)) => Some(state),
                _ => return None,
            },
            Self::TakenOver => {
                event.metadata.get(TAKEN_FROM)?.as_str()?;
                None
            }
            Self::Canceled | Self::LinkReported | Self::Verdict => None,
        };
        let mut fields = BTreeMap::from([
            (SPACE_ID.into(), json!(event.refs.space_id?)),
            (AGENT_ID.into(), json!(moments::agent(event)?)),
            (
                TASK_KEY.into(),
                json!(moments::record_key(event, moments::TASK_RECORD)?),
            ),
        ]);
        if let Some(state) = state {
            fields.insert(STATE.into(), json!(state));
        }
        if *self == Self::Verdict {
            fields.extend(verdict_fields(event)?);
        }
        if matches!(self, Self::Canceled | Self::Verdict) {
            fields.insert(ACTOR_PERSON_ID.into(), json!(moments::actor_person(event)));
        }
        Some(Fields(fields))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn record_id(&self, event: &Event) -> Option<Uuid> {
        if *self == Self::LinkReported {
            return event
                .refs
                .record
                .as_ref()
                .filter(|record| record.kind == "file")
                .map(|record| record.id);
        }
        event
            .refs
            .record
            .as_ref()
            .filter(|record| record.kind == moments::TASK_RECORD)
            .map(|record| record.id)
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        match self {
            Self::Finished if fields.text(STATE) == Some(moments::DONE) => {
                Some(super::activity_policy(UpdateKind::Result))
            }
            Self::Finished
            | Self::Canceled
            | Self::LinkReported
            | Self::TakenOver
            | Self::Verdict => None,
        }
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        if *self == Self::LinkReported {
            return render_link_reported(fields, context);
        }
        let task = fields.text(TASK_KEY)?;
        let space_id = fields.uuid(SPACE_ID)?;
        let named = context.task_names.name(task)?;
        let words = self.words(fields, context, Some(named))?;
        let key = MessageValue::Text(task.into());
        let label = open_label(key.clone());
        let link = context.space_page(space_id, &format!("/tasks/{task}"), label);
        let action = Action::open_in_lorebay(key, link);
        Some(RenderedText::sentence(words, Some(action)))
    }
}

pub(crate) fn task_activity(
    type_key: &str,
    fields: &Fields,
    context: &RenderContext,
) -> Option<Message> {
    let notice = match type_key {
        TASKS_FINISHED => TaskNotice::Finished,
        TASKS_CANCELED => TaskNotice::Canceled,
        TASKS_VERDICT => TaskNotice::Verdict,
        _ => return None,
    };
    notice.words(fields, context, None)
}

impl TaskNotice {
    fn words(
        self,
        fields: &Fields,
        context: &RenderContext,
        name: Option<&str>,
    ) -> Option<Message> {
        let space = context.space_name(fields.uuid(SPACE_ID));
        let agent = context.agent_name(fields.uuid(AGENT_ID)?);
        let form = MessageValue::Text(
            if name.is_some() {
                "sentence"
            } else {
                "activity"
            }
            .into(),
        );
        let task = MessageValue::Text(name.unwrap_or_default().into());
        Some(match self {
            Self::Finished => match fields.text(STATE)? {
                moments::DONE => message!(
                    messages,
                    "notifications-task-delivered",
                    agent = agent,
                    task = task,
                    form = form,
                    space = space,
                ),
                moments::FAILED => message!(
                    messages,
                    "notifications-task-failed",
                    agent = agent,
                    task = task,
                    form = form,
                    space = space,
                ),
                _ => return None,
            },
            Self::Canceled => {
                let actor = context.name_or(
                    fields.optional_uuid(ACTOR_PERSON_ID)?,
                    message!(messages, "notifications-someone"),
                );
                message!(
                    messages,
                    "notifications-task-canceled",
                    actor = actor,
                    agent = agent,
                    task = task,
                    form = form,
                    space = space,
                )
            }
            Self::TakenOver => message!(
                messages,
                "notifications-task-taken-over",
                agent = agent,
                task = task,
                form = form,
                space = space,
            ),
            Self::LinkReported => return None,
            Self::Verdict => verdict_words(fields, context, [agent, task, space], form)?,
        })
    }
}

fn render_link_reported(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let space_id = fields.uuid(SPACE_ID)?;
    let agent = context.agent_name(fields.uuid(AGENT_ID)?);
    let space = context.space_name(Some(space_id));
    let actor = context.name_or(
        fields.optional_uuid(ACTOR_PERSON_ID)?,
        message!(messages, "notifications-someone"),
    );
    let file_id = fields.uuid(FILE_ID)?;
    let file_key = fields.text(FILE_KEY)?;
    let label = context
        .name_value(Some(file_id))
        .unwrap_or_else(|| MessageValue::Text(file_key.into()));
    let words = message!(
        messages,
        "notifications-link-cant-open",
        actor = actor,
        agent = agent,
        link = label,
        space = space,
    );
    let key = MessageValue::Text(file_key.into());
    let link = context.space_page(
        space_id,
        &format!("/files/{file_id}"),
        open_label(key.clone()),
    );
    let action = Action::open_in_lorebay(key, link);
    Some(RenderedText::sentence(words, Some(action)))
}

fn verdict_fields(event: &Event) -> Option<[(String, Value); 3]> {
    let after = event.states.as_ref()?.after.as_deref()?;
    let verdict = TaskReviewState::try_from(after).ok()?;
    if verdict == TaskReviewState::Unreviewed {
        return None;
    }
    let version = event.refs.version.filter(|version| *version >= 1)?;
    let own_party = event.metadata.get(OWN_PARTY).and_then(Value::as_bool) == Some(true);
    Some([
        (VERDICT.into(), json!(verdict.as_str())),
        (VERSION.into(), json!(version)),
        (OWN_PARTY.into(), json!(own_party)),
    ])
}

fn verdict_words(
    fields: &Fields,
    context: &RenderContext,
    [agent, task, space]: [MessageValue; 3],
    form: MessageValue,
) -> Option<Message> {
    let version = fields.0.get(VERSION)?.as_i64().filter(|v| *v >= 1)?;
    let version = MessageValue::Count(version);
    let decider = context.name_or(
        fields.optional_uuid(ACTOR_PERSON_ID)?,
        message!(messages, "notifications-someone-first"),
    );
    let own_party = fields.0.get(OWN_PARTY).and_then(Value::as_bool) == Some(true);
    Some(
        match TaskReviewState::try_from(fields.text(VERDICT)?).ok()? {
            TaskReviewState::Accepted if own_party => message!(
                messages,
                "notifications-result-accepted-own",
                decider = decider,
                agent = agent,
                version = version,
                task = task,
                form = form,
                space = space,
            ),
            TaskReviewState::Accepted => message!(
                messages,
                "notifications-result-accepted",
                decider = decider,
                agent = agent,
                version = version,
                task = task,
                form = form,
                space = space,
            ),
            TaskReviewState::ChangesRequested => message!(
                messages,
                "notifications-result-changes-requested",
                decider = decider,
                agent = agent,
                version = version,
                task = task,
                form = form,
                space = space,
            ),
            TaskReviewState::Declined => message!(
                messages,
                "notifications-result-declined",
                decider = decider,
                agent = agent,
                version = version,
                task = task,
                form = form,
                space = space,
            ),
            TaskReviewState::Unreviewed => return None,
        },
    )
}
