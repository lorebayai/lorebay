use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_messages::{Value as MessageValue, message};
use serde_json::{Value, json};
use uuid::Uuid;

use super::spaces::{canceled_keys, canceled_note, join_keys};
use super::{
    Action, EmailPace, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType,
    RenderContext, RenderedText, RowPlace, TypeHandler, UpdateKind, activity_policy,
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
const LEFT: &str = "left";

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
        if *self == Self::Removed {
            let left = event.metadata.get(LEFT).and_then(Value::as_bool) == Some(true);
            fields.insert(LEFT.into(), json!(left));
            let keys = event
                .metadata
                .get(super::moments::CANCELED_TASKS)
                .cloned()
                .unwrap_or_else(|| json!([]));
            fields.insert(super::moments::CANCELED_TASKS.into(), keys);
        }
        Some(Fields(fields))
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        // A person who leaves chose it, so only a removal by someone else is emailed.
        (*self == Self::Removed && has_left(fields)).then(|| activity_policy(UpdateKind::Org))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let tenant_id = fields.uuid(TENANT_ID)?;
        let mut line = self.headline(tenant_id, fields, context);
        if *self == Self::Removed
            && let Some(note) = canceled_note(&canceled_keys(fields), &context.task_names)
        {
            line.push_str(&note);
        }
        let link = match self {
            Self::Added => {
                let org = org_name(tenant_id, context);
                context.namespace_page(tenant_id, format!("Open {org}"))
            }
            Self::Deleted | Self::Removed => context.home_link(),
        };
        Some(RenderedText::sentence(line.into(), Action::button(link)))
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        if *self != Self::Removed {
            return self.render(fields, context);
        }
        let keys = canceled_keys(fields);
        let lines = (!keys.is_empty()).then(|| {
            let count = MessageValue::Count(i64::try_from(keys.len()).unwrap_or(i64::MAX));
            let tasks = MessageValue::Text(join_keys(&keys));
            message!(
                messages,
                "notifications-removed-tasks-canceled",
                count = count,
                tasks = tasks,
            )
            .english()
        });
        // No button: the account it goes to may not be able to sign in.
        Some(RenderedText {
            subject: self
                .headline(fields.uuid(TENANT_ID)?, fields, context)
                .into(),
            preheader: None,
            lines: lines.into_iter().map(Into::into).collect(),
            action: None,
        })
    }
}

impl TenancyNotice {
    /// What happened to the reader, without what it canceled.
    fn headline(self, tenant_id: Uuid, fields: &Fields, context: &RenderContext) -> String {
        let org = org_name(tenant_id, context);
        let actor = fields
            .uuid(ACTOR_PERSON_ID)
            .and_then(|id| context.name(Some(id)));
        let attributed_actor = actor.unwrap_or("someone");
        match self {
            Self::Added => match actor {
                Some(actor) => format!("You were added to {org} by {actor}"),
                None => format!("You were added to {org}"),
            },
            Self::Deleted => format!("{org} was deleted by {attributed_actor}"),
            Self::Removed if has_left(fields) => format!("You left {org}"),
            Self::Removed => format!("You were removed from {org} by {attributed_actor}"),
        }
    }
}

fn has_left(fields: &Fields) -> bool {
    fields.0.get(LEFT).and_then(Value::as_bool) == Some(true)
}

fn org_name(tenant_id: Uuid, context: &RenderContext) -> &str {
    context
        .name(Some(tenant_id))
        .unwrap_or("an org you were in")
}
