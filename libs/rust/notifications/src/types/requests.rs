use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use lorebay_core::{Event, TargetKind, grapheme_prefix};
use lorebay_messages::{Message, TimeStyle, Value as MessageValue, message};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, BLOCKING, KIND, REQUEST_RECORD, SPACE_ID, TENANT_ID};
use super::{
    Action, Category, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler, moments,
};
use crate::card::{Button, Card, Heading, Square, Who};
use crate::zone::{time_in, waiting_since, zoned_time};
use crate::{RequestFacts, messages};

const REQUEST_ID: &str = "request_id";
const REQUEST_KEY: &str = "request_key";
const TRIGGER: &str = "trigger";
const AT: &str = "at";
/// Why a request passed on, as its event names it.
const CAUSE: &str = "cause";
const DECISION: &str = "decision";
const QUESTION: &str = "question";
const APPROVAL: &str = "approval";
const BLOCKED_GOAL: &str = "blocked_goal";
const ACHIEVEMENT: &str = "achievement";
const OWNERSHIP: &str = "ownership";
const PROPOSAL: &str = "proposal";

/// The key of the type that emails a request waiting on its reader.
pub(crate) const WAITING_KEY: &str = "requests.waiting";
/// The key of the type that emails the reminder of a request still waiting.
pub(crate) const REMINDER_KEY: &str = "requests.reminder";
/// The key of the type that tells the person who asked about a decision on their request.
pub const REQUESTS_ANSWERED_TYPE_KEY: &str = "requests.answered";
/// The key of the Inbox-only notice telling a holder their held answer wasn't sent.
pub(crate) const ANSWER_NOT_SENT_KEY: &str = "requests.answer_not_sent";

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
    /// In the large line over an email's button.
    #[builder(default = 48)]
    pub large: usize,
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

pub(super) fn types() -> [NotificationType; 4] {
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
        NotificationType::builder()
            .key(REQUESTS_ANSWERED_TYPE_KEY)
            .class(NotificationClass::Transactional)
            .update_kind(Some(super::UpdateKind::Answer))
            .email(EmailRule::Always {
                footer: message!(messages, "notifications-always-answers"),
                listed: Some(message!(messages, "notifications-listed-answers")),
                pace: EmailPace::AtOnce,
            })
            .moments(BTreeMap::from([("request.resolved".into(), vec![1])]))
            .handler(Arc::new(Answered))
            .build(),
        NotificationType::builder()
            .key(ANSWER_NOT_SENT_KEY)
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(super::UpdateKind::Answer))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([(
                "request.answer_not_sent".into(),
                vec![1],
            )]))
            .handler(Arc::new(AnswerNotSent))
            .build(),
    ]
}

/// The card of a request or reminder email; `None` for any other type.
pub(super) fn card(type_key: &str, fields: &Fields, context: &RenderContext) -> Option<Card> {
    let (view, _) = match type_key {
        WAITING_KEY => waiting(fields, context)?,
        REMINDER_KEY => reminder(fields, context)?,
        _ => return None,
    };
    view.card(fields, context)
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

/// A request's headline, a whole sentence.
struct Headline {
    subject: Message,
    /// Whether it holds the asker's words in full.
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
    cut_title: Option<usize>,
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
            cut_title: context.cut_title,
        })
    }

    fn title(&self) -> Option<MessageValue> {
        let request = self.request;
        if let Some(name) = request
            .target_title
            .as_ref()
            .or(request.target_key.as_ref())
        {
            return Some(MessageValue::Text(
                self.cut_title
                    .map_or_else(|| name.clone(), |limit| cut(name, limit)),
            ));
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
        Headline::new(subject)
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
        Headline::new(subject)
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
        Headline::new(subject)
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
        Headline::new(subject)
    }

    /// Why a passed-on request is with the reader now.
    fn why_passed(&self, fields: &Fields, context: &RenderContext) -> Option<Message> {
        if Trigger::parse(fields.text(TRIGGER)?)? != Trigger::PassedOn {
            return None;
        }
        let from = context.name_value(self.request.passed_from)?;
        let place = self.place.clone();
        Some(match fields.text(CAUSE)? {
            "goal_accepted" => message!(
                messages,
                "notifications-request-passed-goal-owner",
                from = from
            ),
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
        let holds_words = self.kind != OWNERSHIP && words == one_line(&self.request.words);
        let words = if self.request.words.is_empty() {
            MessageValue::Message(message!(
                messages,
                "notifications-request-a-knowledge-change"
            ))
        } else {
            MessageValue::Text(words)
        };
        let subject = match (self.kind, self.title()) {
            (QUESTION, title) => self.question(words, title),
            (APPROVAL | PROPOSAL, title) => self.approval(words, title),
            (OWNERSHIP, title) => self.ownership(title),
            (_, Some(title)) => self.unblock_target(words, title),
            (_, None) => message!(
                messages,
                "notifications-request-unblock-place",
                asker = self.asker.clone(),
                place = self.place.clone(),
                words = words,
            ),
        };
        Headline {
            subject,
            holds_words,
        }
    }

    fn question(&self, words: MessageValue, title: Option<MessageValue>) -> Message {
        match title {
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
                words = words,
                place = self.place.clone(),
            ),
        }
    }

    fn approval(&self, words: MessageValue, title: Option<MessageValue>) -> Message {
        let title = title.filter(|_| {
            self.kind != PROPOSAL
                || self
                    .request
                    .target_title
                    .as_deref()
                    .is_none_or(|title| one_line(title) != one_line(&self.request.words))
        });
        match title {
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
                words = words,
                place = self.place.clone(),
            ),
        }
    }

    fn ownership(&self, title: Option<MessageValue>) -> Message {
        match title {
            Some(title) => message!(
                messages,
                "notifications-request-ownership-target-place",
                asker = self.asker.clone(),
                title = title,
                place = self.place.clone(),
            ),
            None => message!(
                messages,
                "notifications-request-ownership-place",
                asker = self.asker.clone(),
                place = self.place.clone(),
            ),
        }
    }

    /// A new request that blocks its target.
    fn unblock_target(&self, words: MessageValue, title: MessageValue) -> Message {
        message!(
            messages,
            "notifications-request-unblock-target-place",
            asker = self.asker.clone(),
            title = title,
            words = words,
            place = self.place.clone(),
        )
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
        if self.kind == OWNERSHIP {
            let words = MessageValue::Text(format_email_quote(&one_line(words), self.quote.text));
            return message!(
                messages,
                "notifications-request-ownership-words",
                words = words
            );
        }
        if self.request.join {
            let words = MessageValue::Text(format_email_quote(words, self.quote.text));
            return message!(messages, "notifications-request-unquoted", words = words);
        }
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

    fn button_label(&self) -> Message {
        match self.verb {
            Verb::Answer => message!(messages, "notifications-request-answer"),
            Verb::Open => message!(messages, "notifications-request-open"),
        }
    }

    /// A new question or approval takes a subject without the Inbox line's target and place.
    fn card_subject(&self, trigger: Option<Trigger>) -> Option<Message> {
        let blank = self.request.words.is_empty();
        if trigger != Some(Trigger::Created) || self.request.join || blank {
            return None;
        }
        let asker = self.asker.clone();
        let words = MessageValue::Quote(cut(&self.request.words, self.quote.line));
        match self.kind {
            APPROVAL => Some(message!(
                messages,
                "notifications-card-approval-subject",
                asker = asker,
                words = words,
            )),
            QUESTION => Some(message!(
                messages,
                "notifications-card-request-subject",
                asker = asker,
                words = words,
            )),
            _ => None,
        }
    }

    fn card(&self, fields: &Fields, context: &RenderContext) -> Option<Card> {
        let request = self.request;
        let trigger = fields.text(TRIGGER).and_then(Trigger::parse);
        let button = Button::builder()
            .label(self.button_label())
            .url(request.link.clone())
            .build();
        Some(
            Card::builder()
                .subject(self.card_subject(trigger))
                .who(self.card_who(fields.uuid(TENANT_ID)?, context))
                .heading(Heading::Words(self.large_line()))
                .button(Some(button))
                .under(self.under_button(fields, context))
                .build(),
        )
    }

    fn card_who(&self, tenant: Uuid, context: &RenderContext) -> Who {
        let asker = self.asker.clone();
        let name = match self.kind {
            ACHIEVEMENT => message!(messages, "notifications-card-asks-confirm", asker = asker),
            APPROVAL | PROPOSAL => {
                message!(messages, "notifications-card-asks-approval", asker = asker)
            }
            _ => message!(messages, "notifications-card-asks", asker = asker),
        };
        let org = context.name_or(
            Some(tenant),
            message!(messages, "notifications-your-organization-first"),
        );
        let line = if self.in_space {
            let space = self.place.clone();
            message!(
                messages,
                "notifications-card-place",
                space = space,
                org = org
            )
        } else {
            message!(messages, "notifications-card-org", org = org)
        };
        let request = self.request;
        let id = request.asker_agent_id.unwrap_or(request.asker_id);
        let square = Square::of(
            request.asker_agent_name.as_ref().unwrap_or(&self.asker),
            id,
            context.vendor_codes.get(&id).map(String::as_str),
        );
        Who::builder()
            .name(name)
            .line(Some(line))
            .square(Some(square))
            .build()
    }

    /// The asker's words, or the question an ownership offer asks.
    fn large_line(&self) -> Message {
        if self.kind == OWNERSHIP {
            let title = self.title().unwrap_or_else(|| {
                MessageValue::Message(message!(messages, "notifications-request-a-goal"))
            });
            return message!(messages, "notifications-card-own", title = title);
        }
        if self.request.words.is_empty() {
            return message!(messages, "notifications-request-blank");
        }
        let words = large_words(&self.request.words, self.quote.large);
        // Core writes a join's words and a goal's checks, so neither is quoted as the asker's.
        if self.request.join || self.kind == ACHIEVEMENT {
            let words = MessageValue::Text(words);
            return message!(messages, "notifications-request-unquoted", words = words);
        }
        let words = MessageValue::Quote(words);
        message!(messages, "notifications-request-words", words = words)
    }

    /// Since when it waits, the answers to choose from, and why it is the reader's now.
    fn under_button(&self, fields: &Fields, context: &RenderContext) -> Vec<Message> {
        let request = self.request;
        let asker = self.asker.clone();
        let mut lines = vec![match request.blocking_since {
            Some(at) => message!(
                messages,
                "notifications-card-blocked",
                asker = asker,
                since = time_in(at, &context.zone, TimeStyle::DateClock),
            ),
            None => message!(
                messages,
                "notifications-card-waited",
                asker = asker,
                since = time_in(request.waiting_since, &context.zone, TimeStyle::DateClock),
            ),
        }];
        if self.kind == QUESTION {
            lines.extend(options_line(&request.options, request.offer));
        }
        lines.extend(match fields.text(TRIGGER).and_then(Trigger::parse) {
            Some(Trigger::HandedOff | Trigger::Reassigned) => fields
                .optional_uuid(ACTOR_PERSON_ID)
                .flatten()
                .map(|actor| {
                    let actor = context.name_or(Some(actor), someone());
                    message!(messages, "notifications-card-passed-by", actor = actor)
                }),
            _ => self.why_passed(fields, context),
        });
        lines
    }

    fn text(&self, subject: Message, holds_words: bool, context: &RenderContext) -> RenderedText {
        let request = self.request;
        let mut lines = vec![self.header()];
        if !holds_words && !request.words.is_empty() {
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
        let label = self.button_label();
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
    fn new(subject: Message) -> Self {
        Self {
            subject,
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
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words on one line, cut after `limit` characters at the end of a word.
pub(crate) fn large_words(words: &str, limit: usize) -> String {
    let words = one_line(words);
    let kept = grapheme_prefix(&words, limit);
    if kept.len() == words.len() {
        return words;
    }
    let whole = if words[kept.len()..].starts_with(' ') {
        kept
    } else {
        kept.rsplit_once(' ').map_or(kept, |(head, _)| head)
    };
    format!("{}…", whole.trim_end())
}

/// The words on one line, cut after `limit` characters.
pub(super) fn cut(words: &str, limit: usize) -> String {
    format_email_quote(&one_line(words), limit)
}

pub(crate) fn format_email_quote(text: &str, limit: usize) -> String {
    let kept = grapheme_prefix(text, limit);
    if kept.len() < text.len() {
        format!("{}…", kept.trim_end())
    } else {
        text.to_owned()
    }
}

struct Answered;

impl TypeHandler for Answered {
    fn fields(&self, event: &Event) -> Option<Fields> {
        if event.operation == "WithdrawRequest"
            || event.states.as_ref()?.after.as_deref() != Some("resolved")
        {
            return None;
        }
        let kind = event_kind(event)?;
        if !matches!(kind, QUESTION | APPROVAL) {
            return None;
        }
        let _: Uuid = event.metadata.get(DECISION)?.as_str()?.parse().ok()?;
        let _: Uuid = event
            .metadata
            .get(moments::REQUEST_ASKER)?
            .as_str()?
            .parse()
            .ok()?;
        let mut fields = request_fields(event, kind)?;
        fields.insert(ACTOR_PERSON_ID.into(), json!(moments::actor_person(event)));
        Some(Fields(fields))
    }

    fn recipients(&self, event: &Event) -> Option<BTreeSet<Uuid>> {
        let asker = event
            .metadata
            .get(moments::REQUEST_ASKER)
            .and_then(Value::as_str)
            .and_then(|id| id.parse().ok());
        Some(asker.into_iter().collect())
    }

    fn agent(&self, _event: &Event) -> Option<Uuid> {
        None
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        AnswerView::read(fields, context).map(|view| view.render(context))
    }

    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        AnswerView::read(fields, context).map(|view| view.email_text(context))
    }
}

struct AnswerView<'a> {
    kind: &'static str,
    decider: MessageValue,
    place: MessageValue,
    target: Option<MessageValue>,
    target_key: Option<&'a str>,
    target_title: Option<&'a str>,
    raw_words: Option<&'a str>,
    link: Option<Link>,
}

impl<'a> AnswerView<'a> {
    fn read(fields: &Fields, context: &'a RenderContext) -> Option<Self> {
        fields.uuid(REQUEST_ID)?;
        let tenant = fields.uuid(TENANT_ID)?;
        let space = fields.optional_uuid(SPACE_ID)?;
        fields.optional_uuid(ACTOR_PERSON_ID)?;
        let _kind = fields.text(KIND)?;
        let decision = context.decision.as_deref()?;
        let kind = answer_kind(&decision.request_kind, decision.decision.as_deref())?;
        let decider = context.name_or(
            decision.decider_id,
            message!(messages, "notifications-someone-first"),
        );
        let place = match space.or(decision.space_id) {
            Some(id) => context.name_or(Some(id), message!(messages, "notifications-a-space")),
            None => context.name_or(Some(tenant), message!(messages, "notifications-your-org")),
        };
        let raw_words = (kind != "approved")
            .then_some(decision.words.as_deref())
            .flatten()
            .filter(|words| !words.trim().is_empty());
        let target_key = decision.target_key.as_deref();
        let target_title = decision.target_title.as_deref();
        let target = target_key
            .map(str::to_owned)
            .or_else(|| {
                target_title.map(|title| {
                    context
                        .cut_title
                        .map_or_else(|| title.to_owned(), |limit| cut(title, limit))
                })
            })
            .map(MessageValue::Text);
        let link = decision.link.clone().map(|url| Link {
            label: message!(messages, "notifications-request-open"),
            url,
        });
        Some(Self {
            kind,
            decider,
            place,
            target,
            target_key,
            target_title,
            raw_words,
            link,
        })
    }

    fn render(&self, context: &RenderContext) -> RenderedText {
        let subject_words = self
            .raw_words
            .map(|words| MessageValue::Text(cut(words, context.quote.line)));
        let inbox_words = self
            .raw_words
            .map(|words| MessageValue::Text(cut(words, context.quote.text)));
        let subject = self.subject_message(subject_words);
        let line = self.subject_message(inbox_words);
        RenderedText {
            subject,
            preheader: None,
            lines: vec![line],
            action: Action::button(self.link.clone()),
        }
    }

    fn email_text(&self, context: &RenderContext) -> RenderedText {
        let short_words = self.raw_words.and_then(|words| {
            let short = cut(words, context.quote.line);
            (short == one_line(words)).then(|| MessageValue::Text(short))
        });
        let truncated = short_words.is_none();
        let heading = self.heading_message(short_words);
        let mut lines = vec![self.context_line()];
        if truncated && let Some(words) = self.raw_words {
            let quote = MessageValue::Quote(format_email_quote(words, context.quote.text));
            lines.push(message!(
                messages,
                "notifications-request-words",
                words = quote
            ));
        }
        RenderedText {
            subject: heading,
            preheader: None,
            lines,
            action: Action::button(self.link.clone()),
        }
    }

    fn subject_message(&self, words: Option<MessageValue>) -> Message {
        let (kind, decider, place) = (
            kind_value(self.kind),
            self.decider.clone(),
            self.place.clone(),
        );
        match (&self.target, words) {
            (Some(target), Some(words)) => message!(
                messages,
                "notifications-answer-subject-target-words",
                kind = kind,
                decider = decider,
                target = target.clone(),
                words = words,
                place = place,
            ),
            (Some(target), None) => message!(
                messages,
                "notifications-answer-subject-target",
                kind = kind,
                decider = decider,
                target = target.clone(),
                place = place,
            ),
            (None, Some(words)) => message!(
                messages,
                "notifications-answer-subject-words",
                kind = kind,
                decider = decider,
                words = words,
                place = place,
            ),
            (None, None) => message!(
                messages,
                "notifications-answer-subject",
                kind = kind,
                decider = decider,
                place = place,
            ),
        }
    }

    fn heading_message(&self, words: Option<MessageValue>) -> Message {
        let (kind, decider) = (kind_value(self.kind), self.decider.clone());
        match (&self.target, words) {
            (Some(target), Some(words)) => message!(
                messages,
                "notifications-answer-heading-target-words",
                kind = kind,
                decider = decider,
                target = target.clone(),
                words = words,
            ),
            (Some(target), None) => message!(
                messages,
                "notifications-answer-heading-target",
                kind = kind,
                decider = decider,
                target = target.clone(),
            ),
            (None, Some(words)) => message!(
                messages,
                "notifications-answer-heading-words",
                kind = kind,
                decider = decider,
                words = words,
            ),
            (None, None) => message!(
                messages,
                "notifications-answer-heading",
                kind = kind,
                decider = decider,
            ),
        }
    }

    fn context_line(&self) -> Message {
        let place = self.place.clone();
        let text = |words: &str| MessageValue::Text(words.to_owned());
        match (self.target_key, self.target_title) {
            (Some(key), Some(title)) => message!(
                messages,
                "notifications-answer-context-keyed",
                place = place,
                key = text(key),
                title = text(title),
            ),
            (Some(title), None) | (None, Some(title)) => message!(
                messages,
                "notifications-answer-context-target",
                place = place,
                title = text(title),
            ),
            (None, None) => message!(messages, "notifications-answer-context", place = place),
        }
    }
}

fn answer_kind(request_kind: &str, decision: Option<&str>) -> Option<&'static str> {
    match (request_kind, decision) {
        (QUESTION, Some("answer_request")) => Some("answered"),
        (QUESTION, Some("decline_request")) => Some("dismissed"),
        (APPROVAL, Some("approve_request")) => Some("approved"),
        (APPROVAL, Some("decline_request")) => Some("declined"),
        _ => None,
    }
}

struct AnswerNotSent;

impl TypeHandler for AnswerNotSent {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let record = event
            .refs
            .record
            .as_ref()
            .filter(|record| record.kind == REQUEST_RECORD)?;
        let key = moments::record_key(event, REQUEST_RECORD)?;
        let reason = event.metadata.get(moments::REASON)?.as_str()?;
        Some(Fields(BTreeMap::from([
            (REQUEST_ID.into(), json!(record.id)),
            (REQUEST_KEY.into(), json!(key)),
            (TENANT_ID.into(), json!(event.tenant_id?)),
            (SPACE_ID.into(), json!(event.refs.space_id)),
            (moments::REASON.into(), json!(reason)),
        ])))
    }

    fn agent(&self, _event: &Event) -> Option<Uuid> {
        None
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let request = MessageValue::Text(fields.text(REQUEST_KEY)?.to_owned());
        let reason = MessageValue::Text(fields.text(moments::REASON)?.to_owned());
        let words = message!(
            messages,
            "notifications-answer-not-sent",
            request = request,
            reason = reason,
        );
        let mut lines = vec![words.clone()];
        if let Some(space) = fields.optional_uuid(SPACE_ID)? {
            lines.push(message!(
                messages,
                "notifications-relayed-place",
                place = context.space_name(Some(space)),
            ));
        }
        Some(RenderedText {
            subject: words,
            preheader: None,
            lines,
            action: None,
        })
    }
}
