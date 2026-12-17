use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use serde_json::json;
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID};
use super::{
    Action, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, moments,
};

const STATE: &str = "state";
const TASK_KEY: &str = "task_key";

pub(super) fn types() -> [NotificationType; 2] {
    [
        NotificationType::builder()
            .key("tasks.finished")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Task))
            .email(EmailRule::Never)
            .extra_policies(vec![finished_policy(UpdateKind::Result)])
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
    ]
}

fn finished_policy(update_kind: UpdateKind) -> EventPolicy {
    EventPolicy::builder()
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(update_kind))
        .email(EmailRule::Never)
        .build()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TaskNotice {
    Canceled,
    Finished,
}

impl TypeHandler for TaskNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let state = match self {
            Self::Finished => match event.states.as_ref()?.after.as_deref() {
                Some(state @ (moments::DONE | moments::FAILED)) => Some(state),
                _ => return None,
            },
            Self::Canceled => None,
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
        if *self == Self::Canceled {
            fields.insert(ACTOR_PERSON_ID.into(), json!(moments::actor_person(event)));
        }
        Some(Fields(fields))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        match self {
            Self::Finished => match fields.text(STATE) {
                Some(moments::DONE) => Some(finished_policy(UpdateKind::Result)),
                Some(moments::FAILED) => Some(finished_policy(UpdateKind::Task)),
                _ => None,
            },
            Self::Canceled => None,
        }
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let task = fields.text(TASK_KEY)?;
        let space = context
            .name(Some(fields.uuid(SPACE_ID)?))
            .unwrap_or("a space you were in");
        let agent = context
            .name(Some(fields.uuid(AGENT_ID)?))
            .unwrap_or("your agent");
        let words = match self {
            Self::Finished => match fields.text(STATE)? {
                moments::DONE => format!("{agent} delivered a result on {task} · {space}"),
                moments::FAILED => format!("{agent}'s {task} failed · {space}"),
                _ => return None,
            },
            Self::Canceled => {
                let actor = context
                    .name(fields.optional_uuid(ACTOR_PERSON_ID)?)
                    .unwrap_or("someone");
                format!("{actor} canceled {agent}'s {task} · {space}")
            }
        };
        let action = Action {
            sentence: format!("Open {task} in Lorebay."),
            link: None,
        };
        Some(RenderedText::sentence(words, Some(action)))
    }
}
