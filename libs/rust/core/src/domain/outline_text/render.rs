use std::collections::HashMap;

use chrono::DateTime;
use jiff::tz::TimeZone;
use lorebay_messages::{TimeStyle, agent_time};
use uuid::Uuid;

use super::marked::Marked;
use crate::domain::person_request_list::{ProposalWords, QuestionWords, RequestWords};
use crate::domain::stored::stored_id;
use crate::{PersonRequest, PersonRequestStatus, Suggestion, grapheme_prefix};

pub(in crate::domain) const BOUNDED_NAME_CHARS: usize = 100;
pub(in crate::domain) const BOUNDED_TITLE_CHARS: usize = 200;

#[derive(Clone, Copy)]
pub(in crate::domain) struct AgentForms<'a> {
    pub names: &'a HashMap<Uuid, String>,
    pub viewer: Option<&'a str>,
    pub cut_title: usize,
    pub zone: &'a TimeZone,
    pub time_style: TimeStyle,
}

impl AgentForms<'_> {
    /// The shared form of an agent's name; a person keeps the name its record holds.
    pub fn name<'a>(&'a self, id: Option<&str>, recorded: &'a str) -> &'a str {
        id.and_then(stored_id)
            .and_then(|id| self.names.get(&id))
            .map_or(recorded, String::as_str)
    }

    pub fn is_viewer(&self, id: &str) -> bool {
        self.viewer == Some(id)
    }

    pub fn time(&self, prefix: &str, millis: i64) -> Marked {
        self.time_with(prefix, millis, self.time_style)
    }

    pub fn time_with(&self, prefix: &str, millis: i64, style: TimeStyle) -> Marked {
        let at = DateTime::from_timestamp_millis(millis).unwrap_or_default();
        let clock = agent_time(at, self.zone, style);
        Marked::from(prefix).then(Marked::mark(clock, "", false))
    }
}

pub(in crate::domain) fn format_waiting_request_whole(
    req: &PersonRequest,
    agents: AgentForms<'_>,
) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let author = format_requester(
        req.details.requester_agent_name.as_deref(),
        req.details.requester_agent_id.as_deref(),
        &req.details.requested_by,
        agents,
    );
    let waits_on = truncate_chars(
        req.details
            .waits_on
            .as_ref()
            .map_or("unassigned", |p| p.name.as_str()),
        BOUNDED_NAME_CHARS,
    );
    let head = Marked::from(format!("- {key} · waiting on {waits_on} · asked by "))
        .then(author)
        .then(agents.time(" · ", req.details.created_at));
    let mut lines = Vec::new();
    let mut deadline = Marked::default();
    match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => {
            deadline = push_waiting_question_lines(q, agents, &mut lines);
        }
        Some(RequestWords::Approval(a)) => {
            lines.push(format!("  Approval: {}", a.action));
            lines.extend(
                a.values
                    .iter()
                    .map(|v| format!("  - {}: {}", v.name, v.value)),
            );
            lines.extend(a.meanwhile.as_ref().map(|m| format!("  Meanwhile: {m}")));
        }
        Some(RequestWords::BlockedGoal { needs }) => lines.push(format!("  Needs: {needs}")),
        Some(RequestWords::Ownership { ask, .. }) => lines.push(format!("  {ask}")),
        Some(RequestWords::Achievement(a)) => {
            lines.push(format!("  Confirm achievement: {}", a.wordings()))
        }
        Some(RequestWords::Result(r)) => {
            lines.push(format!("  Result review v{}: {}", r.version, r.headline))
        }
        Some(RequestWords::Proposal(p)) => {
            push_goal_proposal_lines(&req.details.kind, p, &mut lines)
        }
        _ => {}
    }
    lines
        .into_iter()
        .fold(head, |all, line| all.then("\n").then(line))
        .then(deadline)
}

pub(in crate::domain) fn format_waiting_suggestion_whole(
    suggestion: &Suggestion,
    recipient_agent_id: Option<Uuid>,
    picked_up_at: Option<i64>,
    agents: AgentForms<'_>,
) -> Marked {
    let relay = suggestion
        .relayed_by
        .as_ref()
        .map_or_else(Marked::default, |agent| {
            Marked::from(" (relayed by ")
                .then(mark_agent(&agent.name, Some(&agent.id), agents))
                .then(")")
        });
    let agent_part = recipient_agent_id.map_or_else(Marked::default, |id| {
        let id_str = id.to_string();
        let recorded = agents.names.get(&id).map_or("the agent", String::as_str);
        Marked::from(", waiting for ").then(mark_agent(recorded, Some(&id_str), agents))
    });
    let head = Marked::from(format!(
        "Suggestion {} from {}",
        suggestion.key, suggestion.author.name
    ))
    .then(relay)
    .then(agent_part)
    .then(":");
    let mut lines = vec![Marked::from(format!("  {}", suggestion.words))];
    if let Some(corrects) = &suggestion.corrects {
        lines.push(Marked::from(format!("  Corrects: {corrects}")));
    }
    for anchor in &suggestion.on {
        lines.push(Marked::from(format!("  On: {}", anchor.words)));
    }
    if let Some(at) = picked_up_at {
        lines.push(Marked::from("  Picked up").then(agents.time(" · ", at)));
    }
    if let Some(read_back) = suggestion
        .receipts
        .iter()
        .find(|receipt| receipt.kind == "read_back")
        .and_then(|receipt| receipt.line.as_deref())
    {
        lines.push(Marked::from(format!("  Read back: {read_back}")));
    }
    lines
        .into_iter()
        .fold(head, |all, line| all.then("\n").then(line))
}

pub(in crate::domain) fn format_asked_request_line(
    req: &PersonRequest,
    agents: AgentForms<'_>,
) -> Marked {
    format_asked_request_line_capped(req, agents, None)
}

pub(in crate::domain) fn format_asked_request_line_capped(
    req: &PersonRequest,
    agents: AgentForms<'_>,
    max_summary: Option<usize>,
) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let author = format_requester(
        req.details.requester_agent_name.as_deref(),
        req.details.requester_agent_id.as_deref(),
        &req.details.requested_by,
        agents,
    );
    let summary = asked_request_summary(req, max_summary);
    Marked::from(format!("- {key} · {summary} · asked by "))
        .then(author)
        .then(agents.time(" · ", req.details.created_at))
}

fn asked_request_summary(req: &PersonRequest, max_summary: Option<usize>) -> String {
    let summary = match req.details.words.as_ref() {
        Some(RequestWords::Question(q)) => format!("Question: {}", q.question),
        Some(RequestWords::Approval(a)) => format!("Approval: {}", a.action),
        Some(RequestWords::Result(r)) => format!("Result review v{}: {}", r.version, r.headline),
        Some(RequestWords::BlockedGoal { needs }) => format!("Needs: {needs}"),
        Some(RequestWords::Ownership { ask, .. }) => ask.clone(),
        Some(RequestWords::Proposal(p))
            if p.proposals.iter().any(|item| item.target.kind == "goal") =>
        {
            let label = goal_proposal_label(&req.details.kind);
            let details = p
                .proposals
                .iter()
                .filter(|item| item.target.kind == "goal")
                .flat_map(|item| item.difference.iter().cloned())
                .collect::<Vec<_>>()
                .join("; ");
            if details.is_empty() {
                label.to_owned()
            } else {
                format!("{label}: {details}")
            }
        }
        _ => req.details.kind.clone(),
    };
    match max_summary {
        Some(max) => cap_one_line(&summary, max),
        None => summary,
    }
}

pub(in crate::domain) fn format_outcome_line(
    req: &PersonRequest,
    agents: AgentForms<'_>,
) -> Marked {
    format_outcome_line_capped(req, agents, None)
}

pub(in crate::domain) fn format_outcome_line_capped(
    req: &PersonRequest,
    agents: AgentForms<'_>,
    max_outcome: Option<usize>,
) -> Marked {
    let key = req.details.key.as_deref().unwrap_or(&req.details.id);
    let time = req
        .decided_at
        .map(|at| agents.time("", at))
        .unwrap_or_default();
    if let Some(res) = &req.details.resolution {
        let decider = match (&res.by, &res.relay) {
            (Some(by), Some(relay)) => Marked::from(format!("{} (relayed by ", by.name))
                .then(mark_agent(&relay.agent.name, Some(&relay.agent.id), agents))
                .then(")"),
            (Some(by), None) => by.name.as_str().into(),
            (None, Some(relay)) => Marked::from("system (relayed by ")
                .then(mark_agent(&relay.agent.name, Some(&relay.agent.id), agents))
                .then(")"),
            (None, None) => "system".into(),
        };
        let outcome = max_outcome.map_or_else(
            || res.outcome.clone(),
            |max| cap_one_line(&res.outcome, max),
        );
        return Marked::from(format!("- {key} resolved by "))
            .then(decider)
            .then(format!(": {outcome} · "))
            .then(time);
    }
    let status = match req.details.status {
        PersonRequestStatus::Withdrawn => "withdrawn",
        PersonRequestStatus::Stale => "stale",
        PersonRequestStatus::Rejected => "declined",
        PersonRequestStatus::Dismissed => "dismissed",
        PersonRequestStatus::Approved => "approved",
        _ => "decided",
    };
    let decider = req.decided_by.as_deref().unwrap_or("system");
    Marked::from(format!("- {key} {status} by {decider} · ")).then(time)
}

pub(in crate::domain) fn cap_one_line(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&line, max)
}

pub(in crate::domain) fn format_requester(
    agent_name: Option<&str>,
    agent_id: Option<&str>,
    person: &str,
    agents: AgentForms<'_>,
) -> Marked {
    match agent_name {
        Some(agent) => mark_agent(agent, agent_id, agents),
        None => person.into(),
    }
}

pub(in crate::domain) fn mark_agent(
    recorded: &str,
    agent_id: Option<&str>,
    agents: AgentForms<'_>,
) -> Marked {
    marked_name(agents.name(agent_id, recorded), agent_id, agents)
}

pub(in crate::domain) fn marked_name(
    name: &str,
    agent_id: Option<&str>,
    agents: AgentForms<'_>,
) -> Marked {
    let name = Marked::from(name);
    match agent_id {
        Some(id) => name.then(Marked::mark("", " (you)", agents.is_viewer(id))),
        None => name,
    }
}

pub(in crate::domain) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    format!("{}…", grapheme_prefix(text, max.saturating_sub(1)))
}

fn push_waiting_question_lines(
    q: &QuestionWords,
    agents: AgentForms<'_>,
    lines: &mut Vec<String>,
) -> Marked {
    lines.push(format!("  Question: {}", q.question));
    lines.extend(q.options.iter().map(|opt| {
        let rec = if opt.recommended {
            " (recommended)"
        } else {
            ""
        };
        format!("  - {}{rec}", opt.label)
    }));
    lines.extend(q.why.as_ref().map(|w| format!("  Why: {w}")));
    lines.extend(q.meanwhile.as_ref().map(|m| format!("  Meanwhile: {m}")));
    q.if_no_answer.as_ref().map_or_else(Marked::default, |f| {
        agents
            .time("\n  If no answer by ", f.by.0.timestamp_millis())
            .then(format!(": {}", f.text))
    })
}

fn push_goal_proposal_lines(kind: &str, words: &ProposalWords, lines: &mut Vec<String>) {
    let label = goal_proposal_label(kind);
    for item in words
        .proposals
        .iter()
        .filter(|item| item.target.kind == "goal")
    {
        lines.push(format!("  {label} ({}):", item.target.key));
        lines.extend(item.rationale.as_ref().map(|r| format!("  Rationale: {r}")));
        lines.extend(item.difference.iter().map(|d| format!("  - {d}")));
    }
}

fn goal_proposal_label(kind: &str) -> &'static str {
    if kind == "goal_proposal" {
        "Proposed goal"
    } else {
        "Proposed change"
    }
}
