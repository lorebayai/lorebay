use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use serde_json::{Value, json};
use uuid::Uuid;

use super::spaces::{canceled_keys, canceled_note};
use super::{
    Action, EmailPace, EmailRule, Fields, NotificationClass, NotificationType, RenderContext,
    RenderedText, RowPlace, TypeHandler, UpdateKind,
};

/// Core's tenancy moments; a removal and an org's deletion reach the person's Personal namespace, which outlives them.
pub(super) fn types() -> [NotificationType; 3] {
    [
        ("tenancy.added_to_org", "person.added", TenancyNotice::Added),
        (
            "tenancy.removed_from_org",
            "person.removed",
            TenancyNotice::Removed,
        ),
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
            TenancyNotice::Removed => (
                NotificationClass::Activity { category: None },
                EmailRule::Never,
                RowPlace::PersonalNamespace,
            ),
            TenancyNotice::Deleted => (
                NotificationClass::Transactional,
                EmailRule::Always {
                    phrase: "emails about changes to your access".into(),
                    pace: EmailPace::AtOnce,
                },
                RowPlace::PersonalNamespace,
            ),
        };
        NotificationType::builder()
            .key(key)
            .class(class)
            .update_kind(Some(UpdateKind::Org))
            .email(email)
            .moments(BTreeMap::from([(moment.into(), vec![1])]))
            .row(row)
            .handler(Arc::new(notice))
            .build()
    })
}

const TENANT_ID: &str = "tenant_id";
const ACTOR_PERSON_ID: &str = "actor_person_id";
const LEFT: &str = "left";
const SETUP_LINK: &str = "setup_link";
const ISSUED_BY: &str = "issued_by";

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
            // A setup-link join is the joiner's own write; whoever gave the link added them.
            let joined_by_link = event.metadata.contains_key(SETUP_LINK);
            if joined_by_link {
                actor = event
                    .metadata
                    .get(ISSUED_BY)
                    .and_then(Value::as_str)
                    .and_then(|id| id.parse().ok());
            }
            actor = actor.filter(|person| event.recipients != [*person]);
            // Nobody is told they joined what they created, or what no person added them to.
            if actor.is_none() && !joined_by_link {
                return None;
            }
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

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let tenant_id = fields.0.get(TENANT_ID)?.as_str()?.parse::<Uuid>().ok()?;
        let org = context
            .names
            .get(&tenant_id)
            .map_or("an org you were in", String::as_str);
        let actor = fields
            .0
            .get(ACTOR_PERSON_ID)
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<Uuid>().ok())
            .and_then(|id| context.names.get(&id))
            .map(String::as_str);
        let attributed_actor = actor.unwrap_or("someone");
        let left = fields.0.get(LEFT).and_then(Value::as_bool) == Some(true);
        let words = match self {
            Self::Added => match actor {
                Some(actor) => format!("You were added to {org} by {actor}"),
                None => format!("You were added to {org}"),
            },
            Self::Deleted => format!("{org} was deleted by {attributed_actor}"),
            Self::Removed if left => format!("You left {org}"),
            Self::Removed => format!("You were removed from {org} by {attributed_actor}"),
        };
        let mut line = words;
        if *self == Self::Removed
            && let Some(note) = canceled_note(&canceled_keys(fields))
        {
            line.push_str(&note);
        }
        let link = match self {
            Self::Added => context.namespace_page(tenant_id, format!("Open {org}")),
            Self::Deleted | Self::Removed => context.home_link(),
        };
        Some(RenderedText::sentence(line, Action::button(link)))
    }
}
