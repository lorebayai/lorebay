use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::Event;
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, BLOCKING, KIND, REQUEST_RECORD, SPACE_ID, TENANT_ID};
use super::{
    Action, Category, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler, moments,
};
use crate::RequestFacts;
use crate::zone::{waiting_since, zoned_time};

const REQUEST_ID: &str = "request_id";
const REQUEST_KEY: &str = "request_key";
const TRIGGER: &str = "trigger";
const AT: &str = "at";
const WORDS_LIMIT: usize = 80;
const BODY_WORDS_LIMIT: usize = 300;
const QUESTION: &str = "question";
const APPROVAL: &str = "approval";
const BLOCKED_GOAL: &str = "blocked_goal";
const PROPOSAL: &str = "proposal";
const RESULT: &str = "result";
const ACHIEVEMENT: &str = "achievement";
const OWNERSHIP: &str = "ownership";

/// The key of the type that emails a request waiting on its reader.
pub(crate) const WAITING_KEY: &str = "requests.waiting";
/// The key of the type that emails the reminder of a request still waiting.
pub(crate) const REMINDER_KEY: &str = "requests.reminder";

// TODO(#447): register request.resolved for the relay copy and the asker's Reply update.
pub(super) fn types() -> [NotificationType; 2] {
    let class = NotificationClass::Activity {
        category: Some(Category::WaitingOnYou),
    };
    [
        NotificationType::builder()
            .key(WAITING_KEY)
            .class(class)
            .email(EmailRule::ByCategory {
                pace: EmailPace::Batched,
            })
            .moments(
                [
                    "request.created",
                    "request.handed_off",
                    "request.reassigned",
                    "request.passed_on",
                ]
                .map(|kind| (kind.into(), vec![1]))
                .into_iter()
                .collect::<BTreeMap<String, Vec<i16>>>(),
            )
            .handler(Arc::new(Waiting))
            .build(),
        NotificationType::builder()
            .key(REMINDER_KEY)
            .class(class)
            .email(EmailRule::ByCategory {
                pace: EmailPace::Reminder,
            })
            .moments(BTreeMap::from([("request.reminder_due".into(), vec![1])]))
            .handler(Arc::new(Reminder))
            .build(),
    ]
}

/// The word a request's kind reads as in a subject, a body and the footer.
pub(crate) fn request_kind_word(kind: Option<&str>) -> &'static str {
    match kind {
        Some(QUESTION) => "question",
        Some(APPROVAL) => "approval",
        Some(PROPOSAL) => "proposal",
        Some(RESULT) => "result",
        Some(ACHIEVEMENT) => "achievement",
        Some(OWNERSHIP) => "ownership",
        Some(BLOCKED_GOAL) => "blocked goal",
        _ => "request",
    }
}

/// Whether a type key belongs to Core's request types, whose emails state what Core reads at send.
pub(crate) fn is_request_type(key: &str) -> bool {
    matches!(key, WAITING_KEY | REMINDER_KEY)
}

/// Whether stored fields belong to Core's waiting type and hold a question, the only kind compared for identity.
pub(crate) fn is_waiting_question(type_key: &str, fields: &Value) -> bool {
    type_key == WAITING_KEY && is_question(fields)
}

/// Whether stored request fields hold a question.
pub(crate) fn is_question(fields: &Value) -> bool {
    fields.get(KIND).and_then(Value::as_str) == Some(QUESTION)
}

/// The kind word of a request type's stored fields.
pub(crate) fn stored_kind_word(fields: &Fields) -> &'static str {
    request_kind_word(fields.text(KIND))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Verb {
    Answer,
    Open,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Trigger {
    Created,
    HandedOff,
    PassedOn,
    Reassigned,
}

impl Trigger {
    const fn key(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::HandedOff => "handed_off",
            Self::PassedOn => "passed_on",
            Self::Reassigned => "reassigned",
        }
    }

    fn parse(key: &str) -> Option<Self> {
        [
            Self::Created,
            Self::HandedOff,
            Self::PassedOn,
            Self::Reassigned,
        ]
        .into_iter()
        .find(|trigger| trigger.key() == key)
    }

    fn of(event: &Event) -> Option<Self> {
        Self::parse(event.kind.strip_prefix("request.")?)
    }
}

struct Waiting;

impl TypeHandler for Waiting {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let kind = event_kind(event)?;
        let blocking = kind == BLOCKED_GOAL
            || event
                .metadata
                .get(BLOCKING)
                .and_then(Value::as_bool)
                .unwrap_or(false);
        if !(matches!(kind, QUESTION | APPROVAL) || blocking) {
            return None;
        }
        let mut fields = request_fields(event, kind)?;
        fields.insert(BLOCKING.into(), json!(blocking));
        fields.insert(TRIGGER.into(), json!(Trigger::of(event)?.key()));
        fields.insert(ACTOR_PERSON_ID.into(), json!(moments::actor_person(event)));
        Some(Fields(fields))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        event
            .metadata
            .get(moments::ASKER_AGENT)
            .and_then(Value::as_str)
            .and_then(|id| id.parse().ok())
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let request = context.request.as_deref()?;
        let view = View::read(fields, context, request)?;
        let trigger = Trigger::parse(fields.text(TRIGGER)?)?;
        let actor = fields.optional_uuid(ACTOR_PERSON_ID)?;
        let actor = context.name(actor).unwrap_or("someone");
        let from = context.name(request.passed_from).unwrap_or("someone");
        let subject = view.waiting_subject(trigger, actor, from);
        Some(view.text(subject, context))
    }
}

struct Reminder;

impl TypeHandler for Reminder {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let kind = event_kind(event)?;
        let mut fields = request_fields(event, kind)?;
        fields.insert(
            AT.into(),
            json!(
                event
                    .occurred_at
                    .to_rfc3339_opts(SecondsFormat::AutoSi, true)
            ),
        );
        Some(Fields(fields))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let request = context.request.as_deref()?;
        let view = View::read(fields, context, request)?;
        let due = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
        let since = waiting_since(request.waiting_since, due, &context.zone);
        let subject = format!(
            "Still waiting on you since {since}: {}'s {} on {}",
            view.asker,
            view.kind_word,
            view.on()
        );
        Some(view.text(subject, context))
    }
}

fn event_kind(event: &Event) -> Option<&str> {
    event
        .metadata
        .get(KIND)?
        .as_str()
        .filter(|kind| !kind.trim().is_empty())
}

fn request_fields(event: &Event, kind: &str) -> Option<BTreeMap<String, Value>> {
    let record = event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == REQUEST_RECORD)?;
    Some(BTreeMap::from([
        (REQUEST_ID.into(), json!(record.id)),
        (
            REQUEST_KEY.into(),
            json!(moments::record_key(event, REQUEST_RECORD)),
        ),
        (TENANT_ID.into(), json!(event.tenant_id?)),
        (SPACE_ID.into(), json!(event.refs.space_id)),
        (KIND.into(), json!(kind)),
    ]))
}

struct View<'a> {
    request: &'a RequestFacts,
    kind: &'a str,
    kind_word: &'static str,
    asker: &'a str,
    place: String,
    in_space: bool,
    verb: Verb,
}

impl<'a> View<'a> {
    fn read(
        fields: &'a Fields,
        context: &'a RenderContext,
        request: &'a RequestFacts,
    ) -> Option<Self> {
        fields.uuid(REQUEST_ID)?;
        let tenant = fields.uuid(TENANT_ID)?;
        let space = fields.optional_uuid(SPACE_ID)?;
        let kind = fields.text(KIND)?;
        let place = match space {
            Some(space) => context.name(Some(space)).unwrap_or("a space"),
            None => context.name(Some(tenant)).unwrap_or("your org"),
        };
        let verb = if matches!(kind, QUESTION | BLOCKED_GOAL) {
            Verb::Answer
        } else {
            Verb::Open
        };
        Some(Self {
            request,
            kind,
            verb,
            kind_word: request_kind_word(Some(kind)),
            asker: context.name(Some(request.asker_id)).unwrap_or("someone"),
            place: place.to_owned(),
            in_space: space.is_some(),
        })
    }

    fn on(&self) -> String {
        match &self.request.target_title {
            Some(title) => format!("{title} · {}", self.place),
            None => self.place.clone(),
        }
    }

    fn waiting_subject(&self, trigger: Trigger, actor: &str, from: &str) -> String {
        let request = self.request;
        let (asker, word, place) = (self.asker, self.kind_word, &self.place);
        let title = request.target_title.as_deref();
        match trigger {
            Trigger::Created => {
                let words = cut(&request.words);
                match self.kind {
                    QUESTION => format!("{asker} asks you: \"{words}\" · {}", self.on()),
                    APPROVAL => {
                        format!("{asker} asks you to approve: {words} · {}", self.on())
                    }
                    _ => match title {
                        Some(title) => {
                            format!("{asker} asks you to unblock {title}: \"{words}\" · {place}")
                        }
                        None => format!("{asker} asks you to unblock {place}: \"{words}\""),
                    },
                }
            }
            Trigger::HandedOff => {
                format!("{actor} handed you {asker}'s {word} on {}", self.on())
            }
            Trigger::Reassigned => {
                format!("{actor} reassigned you {asker}'s {word} on {}", self.on())
            }
            Trigger::PassedOn => match title {
                Some(title) => {
                    format!("{asker}'s {word} on {title} passed to you from {from} · {place}")
                }
                None => format!("{asker}'s {word} on {place} passed to you from {from}"),
            },
        }
    }

    fn text(&self, subject: String, context: &RenderContext) -> RenderedText {
        let request = self.request;
        let target = match (&request.target_key, self.in_space, &request.target_title) {
            (Some(key), true, Some(title)) => format!("{key} {title}"),
            (_, _, Some(title)) => title.clone(),
            _ => String::new(),
        };
        let header = if target.is_empty() {
            format!("{} · {}", request.provenance, self.place)
        } else {
            format!("{} · {} · {target}", request.provenance, self.place)
        };
        let mut lines = vec![
            header,
            format!(
                "\"{}\"",
                format_email_quote(&request.words, BODY_WORDS_LIMIT)
            ),
        ];
        if self.kind == QUESTION && !request.options.is_empty() {
            lines.push(format!(
                "Options: {}, or an answer in your own words.",
                request.options.join(" · ")
            ));
        }
        if let Some(since) = request.blocking_since {
            lines.push(format!(
                "Blocking since {}",
                zoned_time(since, &context.zone)
            ));
        }
        let label = match self.verb {
            Verb::Answer => "Answer in Lorebay",
            Verb::Open => "Open in Lorebay",
        };
        let sentence = format!("Open the {} in Lorebay.", self.kind_word);
        RenderedText {
            subject: one_line(&subject),
            preheader: None,
            lines,
            action: Some(Action {
                sentence,
                link: Some(Link {
                    label: label.into(),
                    url: request.link.clone(),
                }),
            }),
        }
    }
}

/// A subject is a header, so every whitespace run, line breaks included, becomes one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words on one line, cut after 80 characters.
fn cut(words: &str) -> String {
    format_email_quote(&one_line(words), WORDS_LIMIT)
}

pub(crate) fn format_email_quote(text: &str, limit: usize) -> String {
    if text.chars().count() > limit {
        let kept = text.chars().take(limit).collect::<String>();
        format!("{}…", kept.trim_end())
    } else {
        text.to_owned()
    }
}
