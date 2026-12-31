use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use lorebay_core::Event;
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, SPACE_ID, TENANT_ID};
use super::{
    Action, EmailPace, EmailRule, EventPolicy, Fields, NotificationClass, NotificationType,
    RenderContext, RenderedText, TaskNames, TypeHandler, UpdateKind, activity_policy, moments,
    open_label,
};
use crate::messages;
use crate::zone::zoned_time;

pub(crate) const SPACES_ADDED: &str = "spaces.added";
pub(crate) const SPACES_ARCHIVED: &str = "spaces.archived";
pub(crate) const SPACES_FORMER_OWNER_RETURNED: &str = "spaces.former_owner_returned";
pub(crate) const SPACES_GOALS_RECEIVED: &str = "spaces.goals_received";
pub(crate) const SPACES_REMOVED: &str = "spaces.removed";
pub(crate) const SPACES_REQUESTS_RECEIVED: &str = "spaces.requests_received";

const AT: &str = "at";
const CAUSE: &str = "cause";
const GOAL_KEY: &str = "goal_key";
const PASSED_REQUESTS: &str = "passed_requests";
const PERSON_ID: &str = "person_id";
const ROLE: &str = "role";

pub(super) fn types() -> [NotificationType; 7] {
    [
        (SPACES_ADDED, &["member.added"][..], SpaceNotice::Added),
        (
            SPACES_ARCHIVED,
            &["space.archived"][..],
            SpaceNotice::Archived,
        ),
        (
            SPACES_FORMER_OWNER_RETURNED,
            &["member.former_owner_returned"][..],
            SpaceNotice::FormerOwnerReturned,
        ),
        (
            SPACES_REMOVED,
            &["member.removed"][..],
            SpaceNotice::Removed,
        ),
        // One type may claim a moment, so this one also handles role changes.
        (
            "spaces.joined_through_reach",
            &["member.joined", "member.changed"][..],
            SpaceNotice::Changed,
        ),
        (
            SPACES_GOALS_RECEIVED,
            &["goal.owner_changed"][..],
            SpaceNotice::GoalsReceived,
        ),
        (
            SPACES_REQUESTS_RECEIVED,
            &["member.left"][..],
            SpaceNotice::RequestsReceived,
        ),
    ]
    .map(build_space_type)
}

fn build_space_type(
    (key, moments, notice): (&'static str, &'static [&'static str], SpaceNotice),
) -> NotificationType {
    let (class, email) = match notice {
        SpaceNotice::Archived => (
            NotificationClass::Transactional,
            EmailRule::Always {
                footer: message!(messages, "notifications-always-access"),
                listed: Some(message!(messages, "notifications-listed-access")),
                pace: EmailPace::AtOnce,
            },
        ),
        _ => (
            NotificationClass::Activity { category: None },
            EmailRule::Never,
        ),
    };
    let extra_policies = match notice {
        SpaceNotice::GoalsReceived | SpaceNotice::Removed => vec![activity_policy(UpdateKind::Org)],
        _ => Vec::new(),
    };
    let update_kind = match notice {
        SpaceNotice::RequestsReceived => Some(UpdateKind::Org),
        _ => Some(UpdateKind::Space),
    };
    NotificationType::builder()
        .key(key)
        .class(class)
        .update_kind(update_kind)
        .email(email)
        .extra_policies(extra_policies)
        .moments(
            moments
                .iter()
                .map(|&moment| (moment.into(), vec![1]))
                .collect::<BTreeMap<_, _>>(),
        )
        .handler(Arc::new(notice))
        .build()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SpaceNotice {
    Added,
    Archived,
    Changed,
    FormerOwnerReturned,
    GoalsReceived,
    Removed,
    RequestsReceived,
}

impl TypeHandler for SpaceNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let role = event
            .metadata
            .get(ROLE)
            .and_then(Value::as_str)
            .filter(|role| matches!(*role, "viewer" | "owner"));
        let reach = event.metadata.get("reach") == Some(&Value::Bool(true));
        let succession = is_owner_succession(event);
        let cause = event.metadata.get("cause").and_then(Value::as_str);
        // Only a role change or departure passes on goals without a direct handover.
        let passed = matches!(
            cause,
            Some("role_changed" | "member_left" | "person_left" | "person_removed")
        );
        match self {
            Self::Changed if role.is_none() && !reach => return None,
            Self::GoalsReceived if !passed => return None,
            _ => {}
        }
        let mut fields = BTreeMap::from([
            (SPACE_ID.into(), json!(event.refs.space_id?)),
            (
                ACTOR_PERSON_ID.into(),
                json!(moments::actor_person(event).filter(|_| !succession)),
            ),
        ]);
        if *self == Self::Archived {
            fields.insert(AT.into(), json!(event.occurred_at));
        } else if let Some(role) = role {
            fields.insert(ROLE.into(), json!(role));
        }
        if *self == Self::FormerOwnerReturned {
            fields.insert(PERSON_ID.into(), json!(moments::person(event)?));
        }
        if *self == Self::GoalsReceived {
            fields.insert(CAUSE.into(), json!(cause?));
            fields.insert(PERSON_ID.into(), event.metadata.get("from")?.clone());
            fields.insert(GOAL_KEY.into(), event.metadata.get("key")?.clone());
            if matches!(cause, Some("person_left" | "person_removed")) {
                fields.insert(TENANT_ID.into(), json!(event.tenant_id?));
            }
        }
        if *self == Self::RequestsReceived {
            insert_departure_request_fields(&mut fields, event, cause, "person_left")?;
        }
        if *self == Self::Removed {
            if cause == Some("person_removed") {
                insert_departure_request_fields(&mut fields, event, cause, "person_removed")?;
            } else {
                let canceled = value_keys(event.metadata.get(moments::CANCELED_TASKS));
                fields.insert(moments::CANCELED_TASKS.into(), json!(canceled));
            }
        }
        Some(Fields(fields))
    }

    fn recipients(&self, event: &Event) -> Option<BTreeSet<Uuid>> {
        let person = moments::person(event);
        match self {
            // An automatic succession can happen on the recipient's own action.
            Self::Added => (!is_owner_succession(event)
                && person.is_some()
                && person == moments::actor_person(event))
            .then(BTreeSet::new),
            Self::Archived | Self::Changed | Self::FormerOwnerReturned | Self::GoalsReceived => {
                None
            }
            Self::RequestsReceived => Some(passed_request_recipients(event)),
            Self::Removed => {
                if event.metadata.get(CAUSE).and_then(Value::as_str) == Some("person_removed") {
                    Some(passed_request_recipients(event))
                } else {
                    Some(person.into_iter().collect())
                }
            }
        }
    }

    fn policy(&self, fields: &Fields) -> Option<EventPolicy> {
        let org_goal = *self == Self::GoalsReceived
            && matches!(fields.text(CAUSE), Some("person_left" | "person_removed"));
        let org_removed_requests =
            *self == Self::Removed && fields.text(CAUSE) == Some("person_removed");
        (org_goal || org_removed_requests).then(|| activity_policy(UpdateKind::Org))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let space_id = fields.uuid(SPACE_ID)?;
        let space = context.space_name(Some(space_id));
        let actor_id = fields.optional_uuid(ACTOR_PERSON_ID)?;
        let actor = context.name_value(actor_id);
        let opening = |space: MessageValue| context.space_page(space_id, "", open_label(space));
        match self {
            Self::Added if fields.text(ROLE) != Some("owner") => {
                let link = opening(space.clone());
                let action = Action::open_in_lorebay(space.clone(), link);
                let words = added_to(vec![space], actor);
                Some(RenderedText::sentence(words, Some(action)))
            }
            Self::Archived => {
                let missing = message!(messages, "notifications-someone-first");
                let link = opening(space.clone()).or_else(|| context.home_link());
                let words = message!(
                    messages,
                    "notifications-space-archived",
                    actor = context.name_or(actor_id, missing),
                    space = space,
                );
                Some(RenderedText::sentence(words, Action::button(link)))
            }
            Self::FormerOwnerReturned => {
                render_former_owner_returned(fields, context, (space_id, space))
            }
            Self::Removed => render_removed(fields, context, (space_id, space), actor_id),
            Self::GoalsReceived => render_goals_received(fields, context, (space_id, space)),
            Self::RequestsReceived => render_requests_received(fields, context, (space_id, space)),
            Self::Added | Self::Changed if fields.text(ROLE).is_some() => {
                let words = changed_role(fields.text(ROLE)?, space.clone(), actor)?;
                let link = opening(space.clone());
                let action = Action::open_in_lorebay(space, link);
                Some(RenderedText::sentence(words, Some(action)))
            }
            Self::Changed => {
                let link = opening(space.clone());
                let missing = message!(messages, "notifications-someone-first");
                let actor = context.name_or(actor_id, missing);
                let words = message!(
                    messages,
                    "notifications-space-joined-by-reach",
                    actor = actor,
                    space = space,
                );
                Some(RenderedText::sentence(words, Action::button(link)))
            }
            Self::Added => None,
        }
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let mut text = self.render(fields, context)?;
        if *self == Self::Archived {
            let at = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
            text.lines = vec![message!(
                messages,
                "notifications-space-archived-at",
                time = zoned_time(at, &context.zone),
            )];
        }
        Some(text)
    }
}

pub(crate) fn is_owner_succession(event: &Event) -> bool {
    event.metadata.get("owner_succession") == Some(&Value::Bool(true))
        && event.metadata.get(ROLE).and_then(Value::as_str) == Some("owner")
}

fn changed_role(role: &str, space: MessageValue, actor: Option<MessageValue>) -> Option<Message> {
    Some(match (role, actor) {
        ("viewer", Some(actor)) => message!(
            messages,
            "notifications-space-viewer-by",
            space = space,
            actor = actor,
        ),
        ("viewer", None) => message!(messages, "notifications-space-viewer", space = space),
        ("owner", Some(actor)) => message!(
            messages,
            "notifications-space-owner-by",
            space = space,
            actor = actor,
        ),
        ("owner", None) => message!(messages, "notifications-space-owner", space = space),
        _ => return None,
    })
}

/// An ID and its current display name.
pub(crate) type Named = (Uuid, MessageValue);

fn render_former_owner_returned(
    fields: &Fields,
    context: &RenderContext,
    (space_id, space): (Uuid, MessageValue),
) -> Option<RenderedText> {
    let missing = message!(messages, "notifications-former-member");
    let person = context.name_or(fields.uuid(PERSON_ID), missing);
    let subject = message!(
        messages,
        "notifications-space-former-owner-returned-subject",
        person = person,
    );
    let detail = message!(
        messages,
        "notifications-space-former-owner-returned-line",
        space = space,
    );
    let link = context.space_page(
        space_id,
        "/members",
        message!(messages, "notifications-open-members"),
    );
    Some(RenderedText {
        subject: subject.clone(),
        preheader: None,
        lines: vec![subject, detail],
        action: Action::button(link),
    })
}

fn render_goals_received(
    fields: &Fields,
    context: &RenderContext,
    (space_id, space): (Uuid, MessageValue),
) -> Option<RenderedText> {
    let missing = message!(messages, "notifications-former-member");
    let person = context.name_or(fields.uuid(PERSON_ID), missing);
    let key = fields.text(GOAL_KEY)?;
    let goal = MessageValue::Text(key.into());
    let link = context.space_page(space_id, &format!("/goals/{key}"), open_label(goal.clone()));
    let sentence = match fields.text(CAUSE) {
        Some("member_left") => message!(
            messages,
            "notifications-goal-passed-left",
            person = person,
            space = space,
            goal = goal,
        ),
        Some("person_left") => message!(
            messages,
            "notifications-goal-passed-org-left",
            person = person,
            org = context.org_name(Some(fields.uuid(TENANT_ID)?)),
            space = space,
            goal = goal,
        ),
        Some("person_removed") => message!(
            messages,
            "notifications-goal-passed-org-removed",
            person = person,
            org = context.org_name(Some(fields.uuid(TENANT_ID)?)),
            space = space,
            goal = goal,
        ),
        _ => message!(
            messages,
            "notifications-goal-passed-viewer",
            person = person,
            space = space,
            goal = goal,
        ),
    };
    Some(RenderedText::sentence(sentence, Action::button(link)))
}

fn render_removed(
    fields: &Fields,
    context: &RenderContext,
    (space_id, space): (Uuid, MessageValue),
    actor_id: Option<Uuid>,
) -> Option<RenderedText> {
    if fields.text(CAUSE) == Some("person_removed") {
        return render_requests_received(fields, context, (space_id, space));
    }
    let actor = actor_id.map(|id| {
        let missing = message!(messages, "notifications-someone");
        context.name_or(Some(id), missing)
    });
    let canceled = Canceled::of(&canceled_keys(fields), &context.task_names);
    let words = removed(space, actor, canceled);
    Some(RenderedText::sentence(
        words,
        Action::button(context.home_link()),
    ))
}

fn passed_request_recipients(event: &Event) -> BTreeSet<Uuid> {
    event
        .metadata
        .get(PASSED_REQUESTS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            item.get("to")
                .and_then(Value::as_str)
                .and_then(|text| Uuid::parse_str(text).ok())
        })
        .collect()
}

fn insert_departure_request_fields(
    fields: &mut BTreeMap<String, Value>,
    event: &Event,
    cause: Option<&str>,
    expected: &str,
) -> Option<()> {
    if cause != Some(expected) {
        return None;
    }
    let passed = event.metadata.get(PASSED_REQUESTS)?.as_array()?;
    if passed.is_empty() {
        return None;
    }
    fields.insert(CAUSE.into(), json!(expected));
    fields.insert(PERSON_ID.into(), json!(moments::person(event)?));
    fields.insert(PASSED_REQUESTS.into(), Value::Array(passed.clone()));
    fields.insert(TENANT_ID.into(), json!(event.tenant_id?));
    Some(())
}

fn render_requests_received(
    fields: &Fields,
    context: &RenderContext,
    (space_id, space): (Uuid, MessageValue),
) -> Option<RenderedText> {
    let missing = message!(messages, "notifications-former-member");
    let person = context.name_or(fields.uuid(PERSON_ID), missing);
    let recipient = context.recipient_person_id?.to_string();
    let count = fields
        .0
        .get(PASSED_REQUESTS)?
        .as_array()?
        .iter()
        .find(|item| item.get("to").and_then(Value::as_str) == Some(&recipient))?
        .get("count")?
        .as_u64()?;
    let count = MessageValue::Count(i64::try_from(count).unwrap_or(i64::MAX));
    let org = context.org_name(Some(fields.uuid(TENANT_ID)?));
    let link = context.space_page(space_id, "", open_label(space.clone()));
    let sentence = match fields.text(CAUSE) {
        Some("person_left") => message!(
            messages,
            "notifications-requests-passed-org-left",
            person = person,
            org = org,
            count = count,
            space = space,
        ),
        _ => message!(
            messages,
            "notifications-requests-passed-org-removed",
            person = person,
            org = org,
            count = count,
            space = space,
        ),
    };
    Some(RenderedText::sentence(sentence, Action::button(link)))
}

/// The space a row names and, where the row has one, the person who acted.
pub(crate) fn addition(fields: &Fields, context: &RenderContext) -> Option<(Named, Option<Named>)> {
    if fields.text(ROLE) == Some("owner") {
        return None;
    }
    let space = fields.uuid(SPACE_ID)?;
    let actor = fields.optional_uuid(ACTOR_PERSON_ID).flatten();
    let actor = actor.and_then(|id| Some((id, context.name_value(Some(id))?)));
    Some(((space, context.name_value(Some(space))?), actor))
}

/// One sentence for every space the reader was added to.
pub(crate) fn added_to(spaces: Vec<MessageValue>, actor: Option<MessageValue>) -> Message {
    let spaces = MessageValue::List(spaces);
    match actor {
        Some(actor) => message!(
            messages,
            "notifications-space-added-by",
            spaces = spaces,
            actor = actor,
        ),
        None => message!(messages, "notifications-space-added", spaces = spaces),
    }
}

/// The reader's agents' tasks a removal canceled, as its notice can tell them.
pub(super) enum Canceled {
    Keys {
        count: MessageValue,
        tasks: MessageValue,
    },
    Nothing,
    /// The reader can no longer open them, so a digest has no title to give.
    Untitled {
        count: MessageValue,
    },
}

impl Canceled {
    pub(super) fn of(keys: &[&str], names: &TaskNames) -> Self {
        if keys.is_empty() {
            return Self::Nothing;
        }
        let count = count_of(keys);
        match names {
            TaskNames::Keys => Self::Keys {
                count,
                tasks: text_list(keys),
            },
            TaskNames::Titles(_) => Self::Untitled { count },
        }
    }
}

fn removed(space: MessageValue, actor: Option<MessageValue>, canceled: Canceled) -> Message {
    match (actor, canceled) {
        (Some(actor), Canceled::Keys { count, tasks }) => message!(
            messages,
            "notifications-space-removed-by-canceled",
            count = count,
            tasks = tasks,
            space = space,
            actor = actor,
        ),
        (Some(actor), Canceled::Untitled { count }) => message!(
            messages,
            "notifications-space-removed-by-canceled-untitled",
            count = count,
            space = space,
            actor = actor,
        ),
        (Some(actor), Canceled::Nothing) => message!(
            messages,
            "notifications-space-removed-by",
            space = space,
            actor = actor,
        ),
        (None, Canceled::Keys { count, tasks }) => message!(
            messages,
            "notifications-space-removed-canceled",
            count = count,
            tasks = tasks,
            space = space,
        ),
        (None, Canceled::Untitled { count }) => message!(
            messages,
            "notifications-space-removed-canceled-untitled",
            count = count,
            space = space,
        ),
        (None, Canceled::Nothing) => {
            message!(messages, "notifications-space-removed", space = space)
        }
    }
}

/// How many there are, for a message's plural.
pub(super) fn count_of(keys: &[&str]) -> MessageValue {
    MessageValue::Count(i64::try_from(keys.len()).unwrap_or(i64::MAX))
}

/// Keys as one value, listed as the reader's language lists them.
pub(super) fn text_list(keys: &[&str]) -> MessageValue {
    let keys = keys.iter().map(|&key| MessageValue::Text(key.into()));
    MessageValue::List(keys.collect())
}

pub(super) fn canceled_keys(fields: &Fields) -> Vec<&str> {
    key_list(fields, moments::CANCELED_TASKS)
}

pub(super) fn key_list<'a>(fields: &'a Fields, key: &str) -> Vec<&'a str> {
    value_keys(fields.0.get(key))
}

pub(super) fn value_keys(value: Option<&Value>) -> Vec<&str> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|key| !key.trim().is_empty())
        .collect()
}
