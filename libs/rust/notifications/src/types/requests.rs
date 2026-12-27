use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::{Event, TargetKind};
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, BLOCKING, KIND, REQUEST_RECORD, SPACE_ID, TENANT_ID};
use super::{
    Action, Category, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler, moments,
};
use crate::zone::{waiting_since, zoned_time};
use crate::{RequestFacts, messages};

const REQUEST_ID: &str = "request_id";
const REQUEST_KEY: &str = "request_key";
const TRIGGER: &str = "trigger";
const AT: &str = "at";
/// Why a request passed on, as its event names it.
const CAUSE: &str = "cause";
const QUESTION: &str = "question";
const APPROVAL: &str = "approval";
const BLOCKED_GOAL: &str = "blocked_goal";
const ACHIEVEMENT: &str = "achievement";
const PROPOSAL: &str = "proposal";

/// The key of the type that emails a request waiting on its reader.
pub(crate) const WAITING_KEY: &str = "requests.waiting";
/// The key of the type that emails the reminder of a request still waiting.
pub(crate) const REMINDER_KEY: &str = "requests.reminder";

/// How many characters of someone's words an email quotes.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct QuoteLimits {
    /// In a body.
    #[builder(default = 300)]
    pub text: usize,
    /// In a subject or preview line; the Inbox words a request's headline with the same.
    #[builder(default = 80)]
    pub line: usize,
}

impl Default for QuoteLimits {
    fn default() -> Self {
        Self::builder().build()
    }
}

/// Words as an email body quotes them, on one line and cut after `limit` characters; `None` when blank.
pub fn email_quote(words: &str, limit: usize) -> Option<String> {
    let words = one_line(words);
    (!words.is_empty()).then(|| format_email_quote(&words, limit))
}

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

/// The kind in a request type's stored fields, which a message picks its words by.
pub(crate) fn stored_kind(fields: &Fields) -> MessageValue {
    kind_value(fields.text(KIND).unwrap_or_default())
}

fn kind_value(kind: &str) -> MessageValue {
    MessageValue::Text(kind.into())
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
        if !(matches!(kind, QUESTION | APPROVAL)
            || blocking
            || kind == PROPOSAL && event.metadata.get("goal_id").is_some_and(Value::is_string))
        {
            return None;
        }
        let mut fields = request_fields(event, kind)?;
        fields.insert(BLOCKING.into(), json!(blocking));
        fields.insert(TRIGGER.into(), json!(Trigger::of(event)?.key()));
        fields.insert(ACTOR_PERSON_ID.into(), json!(moments::actor_person(event)));
        if let Some(cause) = event.metadata.get(CAUSE) {
            fields.insert(CAUSE.into(), cause.clone());
        }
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
        let (view, headline) = waiting(fields, context)?;
        Some(view.text(headline.subject, headline.holds_words, context))
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let (view, headline) = waiting(fields, context)?;
        let mut text = view.text(headline.heading, headline.holds_words, context);
        // It reads under the provenance line, ahead of the asker's words.
        if let Some(why) = view.why_passed(fields, context) {
            text.lines.insert(1, why);
        }
        Some(text)
    }
}

fn waiting<'a>(fields: &'a Fields, context: &'a RenderContext) -> Option<(View<'a>, Headline)> {
    let request = context.request.as_deref()?;
    let view = View::read(fields, context, request)?;
    let trigger = Trigger::parse(fields.text(TRIGGER)?)?;
    let actor = fields.optional_uuid(ACTOR_PERSON_ID)?;
    let actor = context.name_or(actor, someone());
    let headline = match trigger {
        Trigger::Created => view.asked_headline(),
        Trigger::HandedOff => view.handed_off_headline(actor),
        Trigger::PassedOn => {
            let from = context.name_or(request.passed_from, someone());
            view.passed_on_headline(from)
        }
        Trigger::Reassigned => view.reassigned_headline(actor),
    };
    Some((view, headline))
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
        let (view, headline) = reminder(fields, context)?;
        Some(view.text(headline.subject, headline.holds_words, context))
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let (view, headline) = reminder(fields, context)?;
        Some(view.text(headline.heading, headline.holds_words, context))
    }
}

fn reminder<'a>(fields: &'a Fields, context: &'a RenderContext) -> Option<(View<'a>, Headline)> {
    let request = context.request.as_deref()?;
    let view = View::read(fields, context, request)?;
    let due = fields.text(AT)?.parse::<DateTime<Utc>>().ok()?;
    let since = waiting_since(request.waiting_since, due, &context.zone);
    let headline = view.reminder_headline(since);
    Some((view, headline))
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

/// The mail's subject line and the shorter heading over its body, each a whole sentence.
struct Headline {
    subject: Message,
    heading: Message,
    /// Whether both hold the asker's words in full.
    holds_words: bool,
}

struct View<'a> {
    request: &'a RequestFacts,
    kind: &'a str,
    asker: MessageValue,
    place: MessageValue,
    in_space: bool,
    verb: Verb,
    quote: QuoteLimits,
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
            Some(space) => {
                context.name_or(Some(space), message!(messages, "notifications-a-space"))
            }
            None => context.name_or(Some(tenant), message!(messages, "notifications-your-org")),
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
            asker: context.name_or(Some(request.asker_id), someone()),
            place,
            in_space: space.is_some(),
            quote: context.quote,
        })
    }

    fn title(&self) -> Option<MessageValue> {
        let request = self.request;
        if let Some(name) = request
            .target_title
            .as_ref()
            .or(request.target_key.as_ref())
        {
            return Some(MessageValue::Text(name.clone()));
        }
        let fallback = match request.missing_target {
            Some(TargetKind::Task) => message!(messages, "notifications-request-a-task"),
            Some(TargetKind::Goal) => message!(messages, "notifications-request-a-goal"),
            _ => return None,
        };
        Some(MessageValue::Message(fallback))
    }

    fn handed_off_headline(&self, actor: MessageValue) -> Headline {
        let kind = || kind_value(self.kind);
        let subject = match self.title() {
            Some(title) => message!(
                messages,
                "notifications-request-handed-off-target",
                kind = kind(),
                actor = actor.clone(),
                asker = self.asker.clone(),
                title = title,
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-handed-off-place",
                kind = kind(),
                actor = actor.clone(),
                asker = self.asker.clone(),
                place = self.place.clone(),
            ),
        };
        let heading = message!(
            messages,
            "notifications-request-handed-off",
            kind = kind(),
            actor = actor,
            asker = self.asker.clone(),
        );
        Headline::new(subject, heading)
    }

    fn reassigned_headline(&self, actor: MessageValue) -> Headline {
        let kind = || kind_value(self.kind);
        let subject = match self.title() {
            Some(title) => message!(
                messages,
                "notifications-request-reassigned-target",
                kind = kind(),
                actor = actor.clone(),
                asker = self.asker.clone(),
                title = title,
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-reassigned-place",
                kind = kind(),
                actor = actor.clone(),
                asker = self.asker.clone(),
                place = self.place.clone(),
            ),
        };
        let heading = message!(
            messages,
            "notifications-request-reassigned",
            kind = kind(),
            actor = actor,
            asker = self.asker.clone(),
        );
        Headline::new(subject, heading)
    }

    fn passed_on_headline(&self, from: MessageValue) -> Headline {
        let kind = || kind_value(self.kind);
        let subject = match self.title() {
            Some(title) => message!(
                messages,
                "notifications-request-passed-on-target",
                kind = kind(),
                asker = self.asker.clone(),
                title = title,
                from = from.clone(),
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-passed-on-place",
                kind = kind(),
                asker = self.asker.clone(),
                place = self.place.clone(),
                from = from.clone(),
            ),
        };
        let heading = message!(
            messages,
            "notifications-request-passed-on",
            kind = kind(),
            asker = self.asker.clone(),
            from = from,
        );
        Headline::new(subject, heading)
    }

    fn reminder_headline(&self, since: MessageValue) -> Headline {
        let kind = || kind_value(self.kind);
        let subject = match self.title() {
            Some(title) => message!(
                messages,
                "notifications-request-reminder-target",
                kind = kind(),
                since = since.clone(),
                asker = self.asker.clone(),
                title = title,
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-reminder-place",
                kind = kind(),
                since = since.clone(),
                asker = self.asker.clone(),
                place = self.place.clone(),
            ),
        };
        let heading = message!(
            messages,
            "notifications-request-reminder",
            kind = kind(),
            since = since,
            asker = self.asker.clone(),
        );
        Headline::new(subject, heading)
    }

    /// Why a passed-on request is with the reader now.
    fn why_passed(&self, fields: &Fields, context: &RenderContext) -> Option<Message> {
        if Trigger::parse(fields.text(TRIGGER)?)? != Trigger::PassedOn {
            return None;
        }
        let from = context.name_value(self.request.passed_from)?;
        let place = self.place.clone();
        Some(match fields.text(CAUSE)? {
            "role_changed" => message!(
                messages,
                "notifications-request-passed-role",
                from = from,
                place = place,
            ),
            _ => message!(
                messages,
                "notifications-request-passed-left",
                from = from,
                place = place,
            ),
        })
    }

    fn asked_headline(&self) -> Headline {
        let words = cut(&self.request.words, self.quote.line);
        let holds_words = words == one_line(&self.request.words);
        let words = MessageValue::Text(words);
        let (subject, heading) = match (self.kind, self.title()) {
            (QUESTION, title) => self.question(words, title),
            (APPROVAL | PROPOSAL, title) => self.approval(words, title),
            (_, Some(title)) => self.unblock_target(words, title),
            (_, None) => {
                let whole = message!(
                    messages,
                    "notifications-request-unblock-place",
                    asker = self.asker.clone(),
                    place = self.place.clone(),
                    words = words,
                );
                (whole.clone(), whole)
            }
        };
        Headline {
            subject,
            heading,
            holds_words,
        }
    }

    /// The subject and heading of a new question.
    fn question(&self, words: MessageValue, title: Option<MessageValue>) -> (Message, Message) {
        let subject = match title {
            Some(title) => message!(
                messages,
                "notifications-request-question-target",
                asker = self.asker.clone(),
                words = words.clone(),
                title = title,
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-question-place",
                asker = self.asker.clone(),
                words = words.clone(),
                place = self.place.clone(),
            ),
        };
        let heading = message!(
            messages,
            "notifications-request-question",
            asker = self.asker.clone(),
            words = words,
        );
        (subject, heading)
    }

    /// The subject and heading of a new approval request.
    fn approval(&self, words: MessageValue, title: Option<MessageValue>) -> (Message, Message) {
        let title = title.filter(|_| {
            self.kind != PROPOSAL
                || self
                    .request
                    .target_title
                    .as_deref()
                    .is_none_or(|title| one_line(title) != one_line(&self.request.words))
        });
        let subject = match title {
            Some(title) => message!(
                messages,
                "notifications-request-approval-target",
                asker = self.asker.clone(),
                words = words.clone(),
                title = title,
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-approval-place",
                asker = self.asker.clone(),
                words = words.clone(),
                place = self.place.clone(),
            ),
        };
        let heading = message!(
            messages,
            "notifications-request-approval",
            asker = self.asker.clone(),
            words = words,
        );
        (subject, heading)
    }

    /// The subject and heading of a new request that blocks its target.
    fn unblock_target(&self, words: MessageValue, title: MessageValue) -> (Message, Message) {
        let subject = message!(
            messages,
            "notifications-request-unblock-target-place",
            asker = self.asker.clone(),
            title = title.clone(),
            words = words.clone(),
            place = self.place.clone(),
        );
        let heading = message!(
            messages,
            "notifications-request-unblock-target",
            asker = self.asker.clone(),
            title = title,
            words = words,
        );
        (subject, heading)
    }

    /// Who asks, where, and on what.
    fn header(&self) -> Message {
        let request = self.request;
        let provenance = request.provenance.clone();
        let place = self.place.clone();
        let text = |words: &String| MessageValue::Text(words.clone());
        match (
            &request.target_key,
            self.in_space,
            &request.target_title,
            self.title(),
        ) {
            (Some(key), true, Some(title), _) => message!(
                messages,
                "notifications-request-header-keyed",
                provenance = provenance,
                place = place,
                key = text(key),
                title = text(title),
            ),
            (_, _, _, Some(title)) => message!(
                messages,
                "notifications-request-header-target",
                provenance = provenance,
                place = place,
                title = title,
            ),
            _ => message!(
                messages,
                "notifications-request-header",
                provenance = provenance,
                place = place,
            ),
        }
    }

    fn quoted_words(&self) -> Message {
        let words = &self.request.words;
        if self.kind != ACHIEVEMENT {
            let words = MessageValue::Quote(format_email_quote(words, self.quote.text));
            return message!(messages, "notifications-request-words", words = words);
        }
        // The words are the goal's checks, which the asker didn't write.
        let checks = MessageValue::Text(format_email_quote(&one_line(words), self.quote.text));
        message!(
            messages,
            "notifications-request-confirm-words",
            asker = self.asker.clone(),
            checks = checks,
        )
    }

    fn text(&self, subject: Message, holds_words: bool, context: &RenderContext) -> RenderedText {
        let request = self.request;
        let mut lines = vec![self.header()];
        if !holds_words {
            lines.push(self.quoted_words());
        }
        if self.kind == QUESTION {
            lines.extend(options_line(&request.options, request.offer));
        }
        if let Some(since) = request.blocking_since {
            let since = zoned_time(since, &context.zone);
            lines.push(message!(
                messages,
                "notifications-request-blocking",
                since = since
            ));
        }
        let label = match self.verb {
            Verb::Answer => message!(messages, "notifications-request-answer"),
            Verb::Open => message!(messages, "notifications-request-open"),
        };
        RenderedText {
            subject,
            preheader: None,
            lines,
            action: Some(Action {
                sentence: None,
                link: Some(Link {
                    label,
                    url: request.link.clone(),
                }),
            }),
        }
    }
}

impl Headline {
    /// A headline that leaves the asker's words to the body.
    fn new(subject: Message, heading: Message) -> Self {
        Self {
            subject,
            heading,
            holds_words: false,
        }
    }
}

/// The options a question offers, as one line; `None` where it offers none.
fn options_line(options: &[String], offer: bool) -> Option<Message> {
    let options = options
        .iter()
        .map(|option| MessageValue::Text(option.clone()))
        .reduce(|list, next| {
            MessageValue::Message(message!(
                messages,
                "notifications-request-option-next",
                list = list,
                next = next,
            ))
        })?;
    if offer {
        Some(message!(
            messages,
            "notifications-offer-options",
            options = options
        ))
    } else {
        Some(message!(
            messages,
            "notifications-request-options",
            options = options
        ))
    }
}

fn someone() -> Message {
    message!(messages, "notifications-someone")
}

/// A subject is a header, so every whitespace run, line breaks included, becomes one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words on one line, cut after `limit` characters.
fn cut(words: &str, limit: usize) -> String {
    format_email_quote(&one_line(words), limit)
}

pub(crate) fn format_email_quote(text: &str, limit: usize) -> String {
    if text.chars().count() > limit {
        let kept = text.chars().take(limit).collect::<String>();
        format!("{}…", kept.trim_end())
    } else {
        text.to_owned()
    }
}
