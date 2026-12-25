use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lorebay_core::Event;
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, SPACE_ID};
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TaskNames, TypeHandler, UpdateKind, moments,
};

pub(crate) const SPACES_ADDED: &str = "spaces.added";
pub(crate) const SPACES_REMOVED: &str = "spaces.removed";

const CAUSE: &str = "cause";
const GOAL_KEY: &str = "goal_key";
const PERSON_ID: &str = "person_id";
const ROLE: &str = "role";

pub(super) fn types() -> [NotificationType; 4] {
    [
        (SPACES_ADDED, &["member.added"][..], SpaceNotice::Added),
        (
            SPACES_REMOVED,
            &["member.removed"][..],
            SpaceNotice::Removed,
        ),
        // One type may claim a moment, so this one tells a new Viewer too.
        (
            "spaces.joined_through_reach",
            &["member.joined", "member.changed"][..],
            SpaceNotice::Changed,
        ),
        (
            "spaces.goals_received",
            &["goal.owner_changed"][..],
            SpaceNotice::GoalsReceived,
        ),
    ]
    .map(|(key, moments, notice)| {
        NotificationType::builder()
            .key(key)
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Space))
            .email(EmailRule::Never)
            .moments(
                moments
                    .iter()
                    .map(|&moment| (moment.into(), vec![1]))
                    .collect::<BTreeMap<_, _>>(),
            )
            .handler(Arc::new(notice))
            .build()
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SpaceNotice {
    Added,
    Changed,
    GoalsReceived,
    Removed,
}

impl TypeHandler for SpaceNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let made_viewer = event.metadata.get(ROLE).and_then(Value::as_str) == Some("viewer");
        let reach = event.metadata.get("reach") == Some(&Value::Bool(true));
        let cause = event.metadata.get("cause").and_then(Value::as_str);
        // Only a role change or departure passes on goals without a direct handover.
        let passed = matches!(cause, Some("role_changed" | "member_left"));
        match self {
            Self::Changed if !made_viewer && !reach => return None,
            Self::GoalsReceived if !passed => return None,
            _ => {}
        }
        let mut fields = BTreeMap::from([
            (SPACE_ID.into(), json!(event.refs.space_id?)),
            (ACTOR_PERSON_ID.into(), json!(moments::actor_person(event))),
        ]);
        if made_viewer {
            fields.insert(ROLE.into(), json!("viewer"));
        }
        if *self == Self::GoalsReceived {
            fields.insert(CAUSE.into(), json!(cause?));
            fields.insert(PERSON_ID.into(), event.metadata.get("from")?.clone());
            fields.insert(GOAL_KEY.into(), event.metadata.get("key")?.clone());
        }
        if *self == Self::Removed {
            let canceled = value_keys(event.metadata.get(moments::CANCELED_TASKS));
            fields.insert(moments::CANCELED_TASKS.into(), json!(canceled));
        }
        Some(Fields(fields))
    }

    fn recipients(&self, event: &Event) -> Option<BTreeSet<Uuid>> {
        let person = moments::person(event);
        match self {
            // Nobody is told they added themselves.
            Self::Added => {
                (person.is_some() && person == moments::actor_person(event)).then(BTreeSet::new)
            }
            Self::Changed | Self::GoalsReceived => None,
            Self::Removed => Some(person.into_iter().collect()),
        }
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let space_id = fields.uuid(SPACE_ID)?;
        let space = context
            .name(Some(space_id))
            .unwrap_or("a space you were in");
        let actor_id = fields.optional_uuid(ACTOR_PERSON_ID)?;
        let actor = context.name(actor_id);
        match self {
            Self::Added => {
                let words = added_to(&[space], actor);
                let action = Action {
                    sentence: Some(format!("Open {space} in Lorebay.").into()),
                    link: context.space_page(space_id, "", format!("Open {space}")),
                };
                Some(RenderedText::sentence(words.into(), Some(action)))
            }
            Self::Removed => {
                let mut words = format!("You were removed from {space}");
                if actor_id.is_some() {
                    words.push_str(&format!(" by {}", actor.unwrap_or("someone")));
                }
                if let Some(note) = canceled_note(&canceled_keys(fields), &context.task_names) {
                    words.push_str(&note);
                }
                Some(RenderedText::sentence(
                    words.into(),
                    Action::button(context.home_link()),
                ))
            }
            Self::GoalsReceived => render_goals_received(fields, context, (space_id, space)),
            Self::Changed if fields.0.get(ROLE).is_some_and(|role| !role.is_null()) => {
                if fields.text(ROLE) != Some("viewer") {
                    return None;
                }
                let words = match actor {
                    Some(actor) => format!("You were made a Viewer of {space} by {actor}"),
                    None => format!("You were made a Viewer of {space}"),
                };
                let action = Action {
                    sentence: Some(format!("Open {space} in Lorebay.").into()),
                    link: context.space_page(space_id, "", format!("Open {space}")),
                };
                Some(RenderedText::sentence(words.into(), Some(action)))
            }
            Self::Changed => Some(RenderedText::sentence(
                format!(
                    "{} joined {space} as an Owner through reach into every space",
                    actor.unwrap_or("Someone")
                )
                .into(),
                Action::button(context.space_page(space_id, "", format!("Open {space}"))),
            )),
        }
    }
}

/// An ID and its current display name.
pub(crate) type Named<'a> = (Uuid, &'a str);

fn render_goals_received(
    fields: &Fields,
    context: &RenderContext,
    (space_id, space): (Uuid, &str),
) -> Option<RenderedText> {
    let person = context
        .name(fields.uuid(PERSON_ID))
        .unwrap_or("A former member");
    let goal = fields.text(GOAL_KEY)?;
    let sentence = if fields.text(CAUSE) == Some("member_left") {
        format!("{person} left {space}: {goal} passed to you")
    } else {
        format!("{person} became a Viewer of {space}: {goal} passed to you")
    };
    Some(RenderedText::sentence(
        sentence.into(),
        Action::button(context.space_page(space_id, "", format!("Open {space}"))),
    ))
}

/// The space a row names and, where the row has one, the person who acted.
pub(crate) fn addition<'a>(
    fields: &Fields,
    context: &'a RenderContext,
) -> Option<(Named<'a>, Option<Named<'a>>)> {
    let space = fields.uuid(SPACE_ID)?;
    let actor = fields.optional_uuid(ACTOR_PERSON_ID).flatten();
    let actor = actor.and_then(|id| Some((id, context.name(Some(id))?)));
    Some(((space, context.name(Some(space))?), actor))
}

/// One sentence for every space the reader was added to.
pub(crate) fn added_to(spaces: &[&str], actor: Option<&str>) -> String {
    let words = format!("You were added to {}", join_keys(spaces));
    match actor {
        Some(actor) => format!("{words} by {actor}"),
        None => words,
    }
}

/// One whole phrase per count, so each can move to a message catalog.
pub(super) fn canceled_note(keys: &[&str], names: &TaskNames) -> Option<String> {
    match (keys, names) {
        ([], _) => None,
        ([key], TaskNames::Keys) => Some(format!(" · your agent's {key} canceled")),
        (keys, TaskNames::Keys) => Some(format!(" · your agents' {} canceled", join_keys(keys))),
        // The reader can no longer open them, so a digest has no title to give.
        ([_], TaskNames::Titles(_)) => Some(" · your agent's task canceled".into()),
        (keys, TaskNames::Titles(_)) => {
            Some(format!(" · {} of your agents' tasks canceled", keys.len()))
        }
    }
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

pub(super) fn join_keys(keys: &[&str]) -> String {
    match keys {
        [] => String::new(),
        [only] => (*only).into(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}
