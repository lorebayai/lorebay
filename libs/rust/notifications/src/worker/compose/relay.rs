use super::*;

use crate::DecisionFacts;
use crate::types::{approval_voider, named_take_back, tool_beside};
use crate::zone::zoned_time;

#[derive(Default)]
pub(super) struct RelayContent {
    agents: BTreeMap<String, MessageValue>,
    spaces: BTreeMap<String, MessageValue>,
    entries: Vec<RenderedText>,
    show_not_me: bool,
}

impl RelayContent {
    pub(super) fn add(
        &mut self,
        facts: &NotificationFacts,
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
        let agent = context.name_or(
            decision.agent_id,
            message!(messages, "notifications-someone-first"),
        );
        let space = named(
            &facts.names,
            decision.space_id.ok_or_else(Resolution::unavailable)?,
        )?;
        let english = |name: &MessageValue| name.render(&Locale::ENGLISH).unwrap_or_default();
        self.agents.insert(english(&agent), agent.clone());
        self.spaces.insert(english(&space), space.clone());
        let mut entry = entry(decision, &context, agent).ok_or_else(unrenderable)?;
        entry.lines.push(message!(
            messages,
            "notifications-relay-entry-space",
            space = space
        ));
        self.entries.push(entry);
        self.show_not_me |= decision.can_not_me;
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Content, Resolution> {
        let count = self.entries.len();
        if self.spaces.len() == 1 {
            for entry in &mut self.entries {
                entry.lines.pop();
            }
        }
        let (Some(agents), Some(spaces)) = (listed(self.agents), listed(self.spaces)) else {
            return Err(Resolution::Skipped(Reason::NoAccess));
        };
        let subject = message!(
            messages,
            "notifications-relay-subject",
            count = MessageValue::Count(i64::try_from(count).map_err(|_| unrenderable())?),
            agents = agents,
            spaces = spaces
        );
        let text = RenderedText {
            subject,
            preheader: None,
            lines: Vec::new(),
            action: None,
        };
        Ok(Content {
            entries: self.entries,
            show_not_me: self.show_not_me,
            ..Content::from(text)
        })
    }
}

fn entry(
    decision: &DecisionFacts,
    context: &RenderContext,
    agent: MessageValue,
) -> Option<RenderedText> {
    let operation = match (
        decision.decision.as_deref()?,
        decision.request_kind.as_str(),
    ) {
        ("decline_request", "question") => "dismiss_question",
        (operation, _) => operation,
    };
    let subject = entry_subject(decision, context, operation);
    let mut lines = vec![entry_target(decision, context)];
    let tool = tool_beside(decision, &agent);
    lines.push(message!(
        messages,
        "notifications-relay-entry-provenance",
        time = zoned_time(decision.decided_at?, &context.zone),
        agent = agent,
        vendor = MessageValue::Text(tool.unwrap_or_default().to_owned()),
        has_vendor = MessageValue::Text(tool.is_some().to_string())
    ));
    if let Some(words) = decision
        .words
        .as_deref()
        .filter(|words| !words.trim().is_empty())
        && !repeats_decision(words.trim(), decision)
    {
        lines.push(message!(
            messages,
            "notifications-relay-entry-words",
            words = MessageValue::Text(crate::email_quote(words, context.quote.text)?)
        ));
    }
    let action = decision.link.clone().and_then(|url| {
        Action::button(Some(crate::Link {
            label: message!(messages, "notifications-relay-open"),
            url,
        }))
    });
    Some(RenderedText {
        subject,
        preheader: None,
        lines,
        action,
    })
}

fn entry_subject(decision: &DecisionFacts, context: &RenderContext, operation: &str) -> Message {
    if operation == "answer_request"
        && let Some(answer) = decision
            .option_label
            .as_deref()
            .or(decision.words.as_deref())
    {
        return message!(
            messages,
            "notifications-relay-entry-answer",
            answer = MessageValue::Text(
                crate::email_quote(answer, context.quote.text).unwrap_or_default()
            ),
            voided = MessageValue::Text(decision.voided.to_string())
        );
    }
    let by = approval_voider(decision);
    let subject = message!(
        messages,
        "notifications-relay-entry-decision",
        operation = MessageValue::Text(operation.into()),
        voided = MessageValue::Text((decision.voided && by.is_none()).to_string())
    );
    named_take_back(subject, by)
}

fn entry_target(decision: &DecisionFacts, context: &RenderContext) -> Message {
    let target = [
        decision.target_title.as_deref(),
        decision.target_key.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let target = if target.is_empty() {
        MessageValue::Message(message!(
            messages,
            "notifications-relay-entry-record",
            kind = MessageValue::Text(decision.request_kind.clone())
        ))
    } else {
        MessageValue::Text(target)
    };
    message!(
        messages,
        "notifications-relay-entry-target",
        asker = context.name_or(
            decision.asker_id,
            message!(messages, "notifications-someone-first")
        ),
        target = target,
        has_asker = MessageValue::Text(decision.asker_id.is_some().to_string())
    )
}

fn repeats_decision(words: &str, decision: &DecisionFacts) -> bool {
    if let Some(option) = &decision.option_label {
        return option.trim().to_lowercase() == words.to_lowercase();
    }
    if matches!(
        decision.decision.as_deref(),
        Some("answer_request" | "answer_goal")
    ) {
        return true;
    }
    let (verb, past) = match decision.decision.as_deref() {
        Some("approve_request" | "approve_knowledge" | "approve_goal") => ("approve", "approved"),
        Some("decline_request" | "decline_knowledge" | "decline_task" | "decline_goal") => {
            ("decline", "declined")
        }
        Some("ack_goal") => ("acknowledge", "acknowledged"),
        Some("offer_goal") => ("offer", "offered"),
        Some("accept_task" | "accept_goal") => ("accept", "accepted"),
        Some("return_task") => ("return", "returned"),
        Some("confirm_goal") => ("confirm", "confirmed"),
        Some("not_yet_goal") => ("not yet", "not yet"),
        _ => return false,
    };
    words.eq_ignore_ascii_case(verb) || words.eq_ignore_ascii_case(past)
}
