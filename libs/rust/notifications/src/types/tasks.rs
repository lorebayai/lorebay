use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{Event, TaskReviewState};
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID};
use super::{
    Action, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, moments,
};

pub(crate) const TASKS_FINISHED: &str = "tasks.finished";

const OWN_PARTY: &str = "own_party";
const STATE: &str = "state";
const TASK_KEY: &str = "task_key";
const VERDICT: &str = "verdict";
const VERSION: &str = "version";

pub(super) fn types() -> [NotificationType; 3] {
    [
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
            .key("tasks.canceled")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Task))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("task.canceled".into(), vec![1])]))
            .handler(Arc::new(TaskNotice::Canceled))
            .build(),
        NotificationType::builder()
            .key("tasks.verdict")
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TaskNotice {
    Canceled,
    Finished,
    Verdict,
}

impl TypeHandler for TaskNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let state = match self {
            Self::Finished => match event.states.as_ref()?.after.as_deref() {
                Some(state @ (moments::DONE | moments::FAILED)) => Some(state),
                _ => return None,
            },
            Self::Canceled | Self::Verdict => None,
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

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        match self {
            Self::Finished if fields.text(STATE) == Some(moments::DONE) => {
                Some(super::activity_policy(UpdateKind::Result))
            }
            Self::Finished | Self::Canceled | Self::Verdict => None,
        }
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let task = fields.text(TASK_KEY)?;
        let space_id = fields.uuid(SPACE_ID)?;
        let space = context
            .name(Some(space_id))
            .unwrap_or("a space you were in");
        let agent = context
            .name(Some(fields.uuid(AGENT_ID)?))
            .unwrap_or("your agent");
        let named = context.task_names.name(task)?;
        let words = match self {
            Self::Finished => match fields.text(STATE)? {
                moments::DONE => format!("{agent} delivered a result on {named} · {space}"),
                moments::FAILED => format!("{agent}'s {named} failed · {space}"),
                _ => return None,
            },
            Self::Canceled => {
                let actor = context
                    .name(fields.optional_uuid(ACTOR_PERSON_ID)?)
                    .unwrap_or("someone");
                format!("{actor} canceled {agent}'s {named} · {space}")
            }
            Self::Verdict => {
                format!(
                    "{} · {space}",
                    verdict_words(fields, context, agent, named)?
                )
            }
        };
        let action = Action {
            sentence: format!("Open {task} in Lorebay."),
            link: context.space_page(space_id, &format!("/tasks/{task}"), format!("Open {task}")),
        };
        Some(RenderedText::sentence(words, Some(action)))
    }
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
    agent: &str,
    task: &str,
) -> Option<String> {
    let version = fields.0.get(VERSION)?.as_i64().filter(|v| *v >= 1)?;
    let decider = context
        .name(fields.optional_uuid(ACTOR_PERSON_ID)?)
        .unwrap_or("Someone");
    let own_party = fields.0.get(OWN_PARTY).and_then(Value::as_bool) == Some(true);
    Some(
        match TaskReviewState::try_from(fields.text(VERDICT)?).ok()? {
            TaskReviewState::Accepted if own_party => format!(
                "{decider} accepted {agent}'s result v{version} on {task} · {decider}'s own agent's work"
            ),
            TaskReviewState::Accepted => {
                format!("{decider} accepted {agent}'s result v{version} on {task}")
            }
            TaskReviewState::ChangesRequested => {
                format!("{decider} requested changes on {agent}'s result v{version} on {task}")
            }
            TaskReviewState::Declined => {
                format!("{decider} declined {agent}'s result v{version} on {task}")
            }
            TaskReviewState::Unreviewed => return None,
        },
    )
}
