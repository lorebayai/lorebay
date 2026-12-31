use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};
use uuid::Uuid;

use super::spaces::{Canceled, canceled_keys, count_of, text_list};
use super::{
    Action, EmailPace, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType,
    RenderContext, RenderedText, RowPlace, TaskNames, TypeHandler, UpdateKind, activity_policy,
    moments, open_label,
};
use crate::messages;

pub(crate) const REMOVED_FROM_ORG: &str = "tenancy.removed_from_org";

/// Core's tenancy moments; a removal and an org's deletion reach the person's Personal namespace, which outlives them.
pub(super) fn types() -> [NotificationType; 3] {
    [
        ("tenancy.added_to_org", "person.added", TenancyNotice::Added),
        (REMOVED_FROM_ORG, "person.removed", TenancyNotice::Removed),
        (
            "tenancy.org_deleted",
            "tenant.deleted",
            TenancyNotice::Deleted,
        ),
    ]
    .map(|(key, moment, notice)| {
        let (class, email, row) = match notice {
            TenancyNotice::Added => (
                NotificationClass::Activity { category: None },
                EmailRule::Never,
                RowPlace::EventScope,
            ),
            TenancyNotice::Deleted | TenancyNotice::Removed => (
                NotificationClass::Transactional,
                EmailRule::Always {
                    footer: message!(messages, "notifications-always-access"),
                    listed: Some(message!(messages, "notifications-listed-access")),
                    pace: EmailPace::AtOnce,
                },
                RowPlace::PersonalNamespace,
            ),
        };
        let extra_policies = match notice {
            TenancyNotice::Removed => vec![activity_policy(UpdateKind::Org)],
            TenancyNotice::Added | TenancyNotice::Deleted => Vec::new(),
        };
        NotificationType::builder()
            .key(key)
            .class(class)
            .update_kind(Some(UpdateKind::Org))
            .email(email)
            .extra_policies(extra_policies)
            .moments(BTreeMap::from([(moment.into(), vec![1])]))
            .row(row)
            .handler(Arc::new(notice))
            .build()
    })
}

const TENANT_ID: &str = "tenant_id";
const ACTOR_PERSON_ID: &str = "actor_person_id";
const BY_OPERATOR: &str = "by_operator";
const LEFT: &str = "left";
const OPERATOR_ACT: &str = "operator_act";
const RETURNING: &str = "returning";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TenancyNotice {
    Added,
    Deleted,
    Removed,
}

impl TypeHandler for TenancyNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let mut actor = event.actor.as_ref().map(|actor| actor.person_id);
        if *self == Self::Added {
            // Nobody is told they joined by their own act, or what no person added them to.
            actor = Some(actor.filter(|person| event.recipients != [*person])?);
        }
        let mut fields = BTreeMap::from([
            (TENANT_ID.into(), json!(event.tenant_id?)),
            (ACTOR_PERSON_ID.into(), json!(actor)),
        ]);
        if *self == Self::Added
            && event.metadata.get(RETURNING).and_then(Value::as_bool) == Some(true)
        {
            fields.insert(RETURNING.into(), json!(true));
        }
        if *self == Self::Deleted {
            fields.insert(
                BY_OPERATOR.into(),
                json!(event.metadata.contains_key(OPERATOR_ACT)),
            );
        }
        if *self == Self::Removed {
            let left = event.metadata.get(LEFT).and_then(Value::as_bool) == Some(true);
            fields.insert(LEFT.into(), json!(left));
            let keys = event
                .metadata
                .get(moments::CANCELED_TASKS)
                .cloned()
                .unwrap_or_else(|| json!([]));
            fields.insert(moments::CANCELED_TASKS.into(), keys);
            let spaces = canceled_task_spaces(event.metadata.get(moments::CANCELED_TASK_SPACES));
            if !spaces.is_empty() {
                let value: Vec<_> = spaces
                    .into_iter()
                    .map(|(space_id, key)| json!({"space_id": space_id, "key": key}))
                    .collect();
                fields.insert(moments::CANCELED_TASK_SPACES.into(), json!(value));
            }
        }
        Some(Fields(fields))
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        // A person who leaves chose it, so only a removal by someone else is emailed.
        (*self == Self::Removed && has_left(fields)).then(|| activity_policy(UpdateKind::Org))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let tenant_id = fields.uuid(TENANT_ID)?;
        let canceled = canceled_for(fields, context);
        let line = self.headline(tenant_id, fields, context, canceled);
        let link = match self {
            Self::Added => {
                let label = open_label(context.org_name(Some(tenant_id)));
                context.namespace_page(tenant_id, label)
            }
            Self::Deleted | Self::Removed => context.home_link(),
        };
        if *self == Self::Added && fields.0.get(RETURNING).and_then(Value::as_bool) == Some(true) {
            return Some(RenderedText {
                subject: line.clone(),
                preheader: None,
                lines: vec![
                    line,
                    message!(messages, "notifications-org-rejoined-private-spaces"),
                ],
                action: Action::button(link),
            });
        }
        Some(RenderedText::sentence(line, Action::button(link)))
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        if *self != Self::Removed {
            return self.render(fields, context);
        }
        let lines = canceled_email_line(fields, context);
        // No button: the account it goes to may not be able to sign in.
        Some(RenderedText {
            subject: self.headline(fields.uuid(TENANT_ID)?, fields, context, Canceled::Nothing),
            preheader: None,
            lines: lines.into_iter().collect(),
            action: None,
        })
    }
}

impl TenancyNotice {
    /// What happened to the reader; only a removal tells what it canceled.
    fn headline(
        self,
        tenant_id: Uuid,
        fields: &Fields,
        context: &RenderContext,
        canceled: Canceled,
    ) -> Message {
        let org = context.org_name(Some(tenant_id));
        let actor_id = fields.uuid(ACTOR_PERSON_ID);
        let remover = || context.name_or(actor_id, message!(messages, "notifications-someone"));
        match self {
            Self::Added => match context.name_value(actor_id) {
                Some(actor) => message!(
                    messages,
                    "notifications-org-added-by",
                    org = org,
                    actor = actor,
                ),
                None => message!(messages, "notifications-org-added", org = org),
            },
            Self::Deleted if fields.0.get(BY_OPERATOR).and_then(Value::as_bool) == Some(true) => {
                message!(messages, "notifications-org-deleted-operator", org = org)
            }
            Self::Deleted => message!(
                messages,
                "notifications-org-deleted",
                org = org,
                actor = remover(),
            ),
            Self::Removed if has_left(fields) => left(org, canceled),
            Self::Removed => removed(org, remover(), canceled),
        }
    }
}

fn left(org: MessageValue, canceled: Canceled) -> Message {
    match canceled {
        Canceled::Keys { count, tasks } => message!(
            messages,
            "notifications-org-left-canceled",
            count = count,
            tasks = tasks,
            org = org,
        ),
        Canceled::Untitled { count } => message!(
            messages,
            "notifications-org-left-canceled-untitled",
            count = count,
            org = org,
        ),
        Canceled::Nothing => message!(messages, "notifications-org-left", org = org),
    }
}

fn removed(org: MessageValue, actor: MessageValue, canceled: Canceled) -> Message {
    match canceled {
        Canceled::Keys { count, tasks } => message!(
            messages,
            "notifications-org-removed-canceled",
            count = count,
            tasks = tasks,
            org = org,
            actor = actor,
        ),
        Canceled::Untitled { count } => message!(
            messages,
            "notifications-org-removed-canceled-untitled",
            count = count,
            org = org,
            actor = actor,
        ),
        Canceled::Nothing => message!(
            messages,
            "notifications-org-removed",
            org = org,
            actor = actor,
        ),
    }
}

fn has_left(fields: &Fields) -> bool {
    fields.0.get(LEFT).and_then(Value::as_bool) == Some(true)
}

fn canceled_task_spaces(value: Option<&Value>) -> Vec<(Uuid, &str)> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let space_id = item.get("space_id")?.as_str()?.parse().ok()?;
            let key = item.get("key")?.as_str()?.trim();
            (!key.is_empty()).then_some((space_id, key))
        })
        .collect()
}

fn canceled_for(fields: &Fields, context: &RenderContext) -> Canceled {
    let qualified = canceled_task_spaces(fields.0.get(moments::CANCELED_TASK_SPACES));
    if qualified.is_empty() {
        return Canceled::of(&canceled_keys(fields), &context.task_names);
    }
    let count = MessageValue::Count(i64::try_from(qualified.len()).unwrap_or(i64::MAX));
    match context.task_names {
        TaskNames::Keys => Canceled::Keys {
            count,
            tasks: qualified_list(&qualified, context),
        },
        TaskNames::Titles(_) => Canceled::Untitled { count },
    }
}

fn canceled_email_line(fields: &Fields, context: &RenderContext) -> Option<Message> {
    let qualified = canceled_task_spaces(fields.0.get(moments::CANCELED_TASK_SPACES));
    if !qualified.is_empty() {
        let count = MessageValue::Count(i64::try_from(qualified.len()).unwrap_or(i64::MAX));
        return Some(message!(
            messages,
            "notifications-removed-tasks-canceled",
            count = count,
            tasks = qualified_list(&qualified, context),
        ));
    }
    let keys = canceled_keys(fields);
    (!keys.is_empty()).then(|| {
        message!(
            messages,
            "notifications-removed-tasks-canceled",
            count = count_of(&keys),
            tasks = text_list(&keys),
        )
    })
}

fn qualified_list(items: &[(Uuid, &str)], context: &RenderContext) -> MessageValue {
    let entries = items
        .iter()
        .map(|&(space_id, key)| {
            MessageValue::Message(message!(
                messages,
                "notifications-task-in-space",
                task = MessageValue::Text(key.into()),
                space = context.space_name(Some(space_id)),
            ))
        })
        .collect();
    MessageValue::List(entries)
}
