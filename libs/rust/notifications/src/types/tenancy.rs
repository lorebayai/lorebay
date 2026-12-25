use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};
use uuid::Uuid;

use super::spaces::{Canceled, canceled_keys, count_of, text_list};
use super::{
    Action, EmailPace, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType,
    RenderContext, RenderedText, RowPlace, TypeHandler, UpdateKind, activity_policy, open_label,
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
        let canceled = Canceled::of(&canceled_keys(fields), &context.task_names);
        let line = self.headline(tenant_id, fields, context, canceled);
        let link = match self {
            Self::Added => {
                let label = open_label(context.org_name(Some(tenant_id)));
                context.namespace_page(tenant_id, label)
            }
            Self::Deleted | Self::Removed => context.home_link(),
        };
        Some(RenderedText::sentence(line, Action::button(link)))
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        if *self != Self::Removed {
            return self.render(fields, context);
        }
        let keys = canceled_keys(fields);
        let lines = (!keys.is_empty()).then(|| {
            message!(
                messages,
                "notifications-removed-tasks-canceled",
                count = count_of(&keys),
                tasks = text_list(&keys),
            )
        });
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
