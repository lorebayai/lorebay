use chrono::{DateTime, DurationRound, TimeDelta, Utc};
use lorebay_core::OfferedGoal;
use lorebay_messages::TimeStyle;

use super::*;

use crate::DecisionFacts;
use crate::card::{Answer, Button, Card, Checks, Goal, Heading, Quote, Square, Who};
use crate::types::{approval_voider, large_words, named_take_back, one_line, worded_operation};
use crate::zone::{same_day, time_in};

const NOT_ME_PARAM: &str = "not-me";

#[derive(Default)]
pub(super) struct RelayContent {
    org: Option<MessageValue>,
    agents: BTreeMap<String, MessageValue>,
    rows: Vec<Recorded>,
}

/// One recorded answer as the copy words it.
struct Recorded {
    at: DateTime<Utc>,
    agent: MessageValue,
    square: Option<Square>,
    /// It answers a question, not approves or decides something else.
    answered: bool,
    /// The large words: the chosen option, the reader's words or what was done.
    answer: Message,
    /// `answer` without its quotation marks, for the subject.
    said: MessageValue,
    /// `answer` as a row of a list holds it, which has no quote under it.
    listed: Message,
    about: MessageValue,
    quote: Option<Quote>,
    not_me: Option<Button>,
    offer: Option<Offer>,
}

/// A goal offer still waiting on the person it asks.
struct Offer {
    name: MessageValue,
    goal: Goal,
}

impl RelayContent {
    pub(super) fn add(
        &mut self,
        facts: &NotificationFacts,
        tenant: Uuid,
        context: &RenderContext,
    ) -> Result<(), Resolution> {
        let decision = facts
            .decision
            .as_deref()
            .ok_or_else(Resolution::unavailable)?;
        let context = RenderContext {
            names: facts.names.clone(),
            ..context.clone()
        };
        let missing = message!(messages, "notifications-your-organization-first");
        self.org = Some(context.name_or(Some(tenant), missing));
        let missing = message!(messages, "notifications-someone-first");
        let agent = context.name_or(decision.agent_id, missing);
        let english = agent.render(&Locale::ENGLISH).unwrap_or_default();
        self.agents.insert(english, agent.clone());
        let square = decision.agent_id.map(|id| {
            let code = facts.vendor_codes.get(&id).map(String::as_str);
            Square::of(&agent, id, code)
        });
        let (large, said) = answer(decision, context.quote.large);
        let (listed, _) = answer(decision, context.quote.text);
        self.rows.push(Recorded {
            at: decision.decided_at.ok_or_else(unrenderable)?,
            agent,
            square,
            answered: is_answer(decision),
            answer: taken_back(large, decision),
            said,
            listed: taken_back(listed, decision),
            about: about(decision),
            quote: quote(decision, &context),
            not_me: not_me(decision, tenant, &context),
            offer: offer(decision, &context),
        });
        Ok(())
    }

    pub(super) fn finish(mut self, context: &RenderContext) -> Result<Content, Resolution> {
        let (Some(agents), Some(org)) = (listed(self.agents), self.org) else {
            return Err(Resolution::Skipped(Reason::NoAccess));
        };
        self.rows.sort_by_key(|row| row.at);
        let card = match <[Recorded; 1]>::try_from(self.rows) {
            Ok([row]) => single(row, org, context),
            Err(rows) => several(rows, agents, org, context)?,
        };
        let subject = card.subject.clone().ok_or_else(unrenderable)?;
        let text = RenderedText {
            subject,
            preheader: None,
            lines: Vec::new(),
            action: None,
        };
        Ok(Content {
            card: Some(card),
            ..Content::from(text)
        })
    }
}

fn single(row: Recorded, org: MessageValue, context: &RenderContext) -> Card {
    let who = message!(
        messages,
        "notifications-card-recorded",
        agent = row.agent.clone()
    );
    let time = time_in(row.at, &context.zone, TimeStyle::DateClock);
    let line = message!(
        messages,
        "notifications-card-recorded-at",
        org = org,
        time = time
    );
    let who = Who::builder()
        .name(who)
        .line(Some(line))
        .square(row.square)
        .build();
    if let Some(offer) = row.offer {
        return offered(offer, who, row.not_me);
    }
    let under = under(row.not_me.is_some());
    let subject = message!(
        messages,
        "notifications-card-recorded-subject",
        agent = row.agent,
        answer = row.said
    );
    let on = if row.answered {
        message!(messages, "notifications-card-answer-on", target = row.about)
    } else {
        message!(
            messages,
            "notifications-card-decision-on",
            target = row.about
        )
    };
    Card::builder()
        .subject(Some(subject))
        .who(who)
        .heading(Heading::Words(row.answer))
        .lines(vec![on])
        .quote(row.quote)
        .button(row.not_me)
        .under(under)
        .build()
}

/// The card of one goal offer that still waits on the person it asks.
fn offered(offer: Offer, who: Who, not_me: Option<Button>) -> Card {
    let subject = message!(
        messages,
        "notifications-card-offered-subject",
        name = offer.name.clone(),
        goal = MessageValue::Message(offer.goal.name.clone())
    );
    let note = message!(
        messages,
        "notifications-card-offer-note",
        name = offer.name.clone()
    );
    let heading = message!(messages, "notifications-card-offered", name = offer.name);
    let under = under(not_me.is_some());
    Card::builder()
        .subject(Some(subject))
        .who(who)
        .heading(Heading::Words(heading))
        .lines(vec![note])
        .goal(Some(offer.goal))
        .button(not_me)
        .under(under)
        .build()
}

fn several(
    rows: Vec<Recorded>,
    agents: MessageValue,
    org: MessageValue,
    context: &RenderContext,
) -> Result<Card, Resolution> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Err(Resolution::Skipped(Reason::NoAccess));
    };
    let line = recorded_line(org, [first.at, last.at], context);
    let name = message!(
        messages,
        "notifications-card-recorded-several",
        agent = agents.clone()
    );
    let one_agent = rows.iter().all(|row| row.agent == first.agent);
    let who = Who::builder()
        .name(name)
        .line(Some(line))
        .square(one_agent.then(|| first.square.clone()).flatten())
        .build();
    let count = i64::try_from(rows.len()).map_err(|_| unrenderable())?;
    let answered = rows.iter().all(|row| row.answered);
    let (subject, words) = counted(answered, count, agents);
    let under = under(rows.iter().any(|row| row.not_me.is_some()));
    let answers = rows
        .into_iter()
        .map(|row| {
            Answer::builder()
                .answer(row.listed)
                .about(message!(
                    messages,
                    "notifications-card-about",
                    target = row.about
                ))
                .not_me(row.not_me)
                .build()
        })
        .collect::<Vec<_>>();
    Ok(Card::builder()
        .subject(Some(subject))
        .who(who)
        .heading(Heading::Count {
            count: MessageValue::Count(count),
            words,
        })
        .answers(answers)
        .under(under)
        .build())
}

/// The subject and the words beside the number.
fn counted(answered: bool, count: i64, agents: MessageValue) -> (Message, Message) {
    let count = MessageValue::Count(count);
    if answered {
        let words = message!(
            messages,
            "notifications-card-answers",
            count = count.clone()
        );
        let subject = message!(
            messages,
            "notifications-card-answers-subject",
            agent = agents,
            count = count
        );
        return (subject, words);
    }
    let words = message!(
        messages,
        "notifications-card-decisions",
        count = count.clone()
    );
    let subject = message!(
        messages,
        "notifications-card-decisions-subject",
        agent = agents,
        count = count
    );
    (subject, words)
}

fn under(can_undo: bool) -> Vec<Message> {
    if !can_undo {
        return Vec::new();
    }
    vec![
        message!(messages, "notifications-card-undo"),
        message!(messages, "notifications-card-was-you"),
    ]
}

fn is_answer(decision: &DecisionFacts) -> bool {
    matches!(
        decision.decision.as_deref(),
        Some("answer_request" | "answer_goal")
    )
}

/// What was answered or done, own words cut after `limit` characters.
fn answer(decision: &DecisionFacts, limit: usize) -> (Message, MessageValue) {
    if is_answer(decision) {
        if let Some(option) = &decision.option_label {
            let option = MessageValue::Text(option.clone());
            let answer = message!(
                messages,
                "notifications-card-option",
                option = option.clone()
            );
            return (answer, option);
        }
        let words = decision.words.as_deref().map(str::trim);
        if let Some(words) = words.filter(|words| !words.is_empty()) {
            let words = MessageValue::Text(large_words(words, limit));
            let answer = message!(messages, "notifications-card-quoted", words = words.clone());
            return (answer, words);
        }
    }
    let operation = worded_operation(decision).unwrap_or_default().to_owned();
    let done = message!(
        messages,
        "notifications-card-answer",
        operation = MessageValue::Text(operation)
    );
    (done.clone(), MessageValue::Message(done))
}

fn taken_back(answer: Message, decision: &DecisionFacts) -> Message {
    if let Some(by) = approval_voider(decision) {
        return named_take_back(answer, Some(by));
    }
    if !decision.voided {
        return answer;
    }
    message!(
        messages,
        "notifications-card-taken-back",
        text = MessageValue::Message(answer)
    )
}

/// The target's title or key; its kind where neither is left.
fn about(decision: &DecisionFacts) -> MessageValue {
    let title = decision
        .target_title
        .clone()
        .or(decision.target_key.clone());
    title.map_or_else(
        || {
            MessageValue::Message(message!(
                messages,
                "notifications-relay-entry-record",
                kind = MessageValue::Text(decision.request_kind.clone())
            ))
        },
        MessageValue::Text,
    )
}

/// The reader's words, unless the large words already say them.
fn quote(decision: &DecisionFacts, context: &RenderContext) -> Option<Quote> {
    let words = decision.words.as_deref()?.trim();
    if words.is_empty() || repeats_decision(words, decision, context.quote.large) {
        return None;
    }
    let words = MessageValue::Text(crate::email_quote(words, context.quote.text)?);
    let source = match &decision.vendor_name {
        Some(tool) => message!(
            messages,
            "notifications-card-you-in",
            tool = MessageValue::Text(tool.clone())
        ),
        None => message!(messages, "notifications-card-you"),
    };
    Some(
        Quote::builder()
            .words(message!(
                messages,
                "notifications-card-quoted",
                words = words
            ))
            .source(source)
            .build(),
    )
}

fn not_me(decision: &DecisionFacts, tenant: Uuid, context: &RenderContext) -> Option<Button> {
    let id = decision
        .decision_id
        .filter(|_| decision.can_not_me && !decision.voided)?;
    let mut url = action_url(context.web_base.as_ref()?, "/inbox")?;
    url.query_pairs_mut()
        .append_pair("namespace", &tenant.to_string())
        .append_pair("view", "relayed")
        .append_pair(NOT_ME_PARAM, &id.to_string());
    Some(
        Button::builder()
            .label(message!(messages, "notifications-card-not-me"))
            .url(url)
            .quiet(true)
            .build(),
    )
}

fn recorded_line(
    org: MessageValue,
    [first, last]: [DateTime<Utc>; 2],
    context: &RenderContext,
) -> Message {
    let from = time_in(first, &context.zone, TimeStyle::DateClock);
    if first.duration_trunc(TimeDelta::minutes(1)) == last.duration_trunc(TimeDelta::minutes(1)) {
        return message!(
            messages,
            "notifications-card-recorded-at",
            org = org,
            time = from
        );
    }
    let last_style = if same_day(first, last, &context.zone) {
        TimeStyle::Clock
    } else {
        TimeStyle::DateClock
    };
    message!(
        messages,
        "notifications-card-recorded-range",
        org = org,
        from = from,
        to = time_in(last, &context.zone, last_style)
    )
}

fn offer(decision: &DecisionFacts, context: &RenderContext) -> Option<Offer> {
    let offered: &OfferedGoal = decision
        .offered_goal
        .as_ref()
        .filter(|_| !decision.voided)?;
    let name = context.name_value(offered.person_id)?;
    let title = MessageValue::Text(decision.target_title.clone()?);
    let checks = (offered.checks_total > 0).then(|| {
        Checks::builder()
            .passed(offered.checks_passed)
            .total(offered.checks_total)
            .build()
    });
    let goal = Goal::builder()
        .name(message!(messages, "notifications-card-goal", title = title))
        .url(offered.link.clone())
        .checks(checks)
        .build();
    Some(Offer { name, goal })
}

fn repeats_decision(words: &str, decision: &DecisionFacts, large: usize) -> bool {
    if let Some(option) = &decision.option_label {
        return option.trim().to_lowercase() == words.to_lowercase();
    }
    if is_answer(decision) {
        // A cut large line leaves the rest of the answer to the quote.
        return large_words(words, large) == one_line(words);
    }
    let (verb, past) = match worded_operation(decision) {
        Some("approve_request" | "approve_knowledge" | "approve_goal") => ("approve", "approved"),
        Some("decline_request" | "decline_knowledge" | "decline_task" | "decline_goal") => {
            ("decline", "declined")
        }
        Some("ack_goal") => ("acknowledge", "acknowledged"),
        Some("dismiss_question") => ("dismiss", "dismissed"),
        Some("offer_goal") => ("offer", "offered"),
        Some("accept_task" | "accept_goal") => ("accept", "accepted"),
        Some("return_task") => ("return", "returned"),
        Some("confirm_goal") => ("confirm", "confirmed"),
        Some("not_yet_goal") => ("not yet", "not yet"),
        _ => return false,
    };
    words.eq_ignore_ascii_case(verb) || words.eq_ignore_ascii_case(past)
}
