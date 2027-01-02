use super::agent_departure::bounded_reason_name;
use std::collections::HashMap;

use chrono::Utc;
use jiff::tz::TimeZone;
use lorebay_http::ApiTime;
use lorebay_messages::{TimeStyle, Value, agent_time, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use uuid::Uuid;

use crate::StoredReason;
use crate::entity::{
    agent_arrival, space_agent_file, space_goal, space_goal_finding, space_goal_plan,
    space_goal_pursuit, space_knowledge_proposal, space_member_suggestion, space_person_request,
    space_request_assignment, space_request_relay, space_task, space_task_verdict,
};
use crate::messages;
use crate::{GoalAgent, LibrarySettings, RequestAudience, ServerWordsInput};

use super::agent_files::file_display_name;
use super::agent_waiting::{generic_request_notice, generic_suggestion_notice, worded_request};
use super::decision_channel::DecisionChannel;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::notification_reads::format_month_day;
use super::person_request_list::person as named_person;
use super::person_requests::is_approved_archive;
use super::request_arrivals::ArrivalItem;
use super::request_ask::{inbox_destination, inbox_with_request};
use super::request_decide::decision_outcome;
use super::request_not_me::decision_noun;
use super::short_links::{LinkKind, request_short_link, short_link};
use super::spaces::space_address;
use super::stored_reason::decode_request_prompt;
use super::{PersonRequestError, PersonRequestListItem, PersonRequestPerson};

/// A finding that changed its check's state, with the check's number.
pub(super) struct FlippedCheck {
    pub finding: space_goal_finding::Model,
    pub number: i64,
    /// The finding's author when an agent recorded it.
    pub agent: Option<GoalAgent>,
}

pub(super) struct ArrivalLookups<'a> {
    pub suggestions: &'a HashMap<Uuid, super::Suggestion>,
    pub suggestion_rows: &'a HashMap<Uuid, space_member_suggestion::Model>,
    pub settings: &'a LibrarySettings,
    pub names: &'a HashMap<String, String>,
    pub space_slugs: &'a HashMap<Uuid, String>,
    pub tasks: &'a HashMap<Uuid, space_task::Model>,
    pub files: &'a HashMap<Uuid, space_agent_file::Model>,
    pub goals: &'a HashMap<Uuid, space_goal::Model>,
    pub plans: &'a HashMap<Uuid, space_goal_plan::Model>,
    pub pursuits: &'a HashMap<Uuid, space_goal_pursuit::Model>,
    pub flips: &'a HashMap<Uuid, FlippedCheck>,
    pub requests: &'a HashMap<Uuid, space_person_request::Model>,
    pub assignments: &'a HashMap<Uuid, space_request_assignment::Model>,
    pub proposals: &'a HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
    pub stale_entries: &'a HashMap<Uuid, String>,
    pub duplicates: &'a HashMap<Uuid, String>,
    pub relays: &'a HashMap<Uuid, space_request_relay::Model>,
    pub verdicts: &'a HashMap<Uuid, space_task_verdict::Model>,
    pub result_headlines: &'a HashMap<Uuid, String>,
    pub agents: &'a HashMap<Uuid, String>,
    /// The planning agents, named as this reader reads them.
    pub plan_agents: &'a HashMap<Uuid, String>,
    pub words_input: &'a ServerWordsInput,
    pub audience: RequestAudience,
    pub concealed: bool,
    pub zone: TimeZone,
}

pub(super) fn format_suggestion(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    if lookups.audience == RequestAudience::SharedChannel {
        return format_shared_suggestion(row, lookups);
    }
    let suggestion = lookups.suggestions.get(&row.source_id?)?;
    let relay = suggestion
        .relayed_by
        .as_ref()
        .map_or_else(String::new, |agent| {
            format!(" (relayed by {} ({}))", agent.name, suggestion.author.name)
        });
    let goal_target = suggestion
        .goal_id
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok())
        .and_then(|id| lookups.goals.get(&id))
        .map_or_else(String::new, |goal| {
            format!(
                " on {} (goal ID: {}; suggestion ID: {})",
                format_key(KeyKind::Goal, goal.number),
                goal.id,
                suggestion.id
            )
        });
    let anchors = suggestion
        .on
        .iter()
        .map(|anchor| anchor.words.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    let words = format!(
        "Suggestion from {}{relay}{goal_target}: {}{}",
        suggestion.author.name,
        suggestion.words,
        if anchors.is_empty() {
            String::new()
        } else {
            format!("\nOn: {anchors}")
        }
    );
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("suggestion")
            .task_id(suggestion.task_id.clone())
            .key(Some(suggestion.key.clone()))
            .short_link(suggestion.short_link.clone())
            .words(Some(words))
            .at(ApiTime(row.created_at.to_utc()))
            .build(),
    )
}

fn format_shared_suggestion(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let s = row
        .source_id
        .and_then(|id| lookups.suggestion_rows.get(&id))?;
    let ended_on_suggestion =
        s.withdrawn_at.is_some() || s.addressed_at.is_some() || s.declined_at.is_some();
    if let Some(task_id) = s.task_id {
        let task = lookups.tasks.get(&task_id)?;
        let key = format_key(KeyKind::Task, task.number);
        let address = task_web_address(lookups, task.space_id, &key);
        let waiting = matches!(task.state.as_str(), "working" | "waiting") && !ended_on_suggestion;
        return Some(
            ArrivalItem::builder()
                .id(row.id.to_string())
                .kind("suggestion")
                .task_id(Some(encode_task_id(task.random_id)))
                .words(Some(generic_suggestion_notice(&address, waiting)))
                .address(Some(address))
                .at(ApiTime(row.created_at.to_utc()))
                .build(),
        );
    }
    let goal = lookups.goals.get(&s.goal_id?)?;
    let key = format_key(KeyKind::Goal, goal.number);
    let address = goal_web_address(lookups, goal.space_id, &key);
    let pursuit_open = s
        .recipient_pursuit_id
        .and_then(|id| lookups.pursuits.get(&id))
        .is_some_and(|p| p.ended_at.is_none());
    let waiting = goal.state == "active" && pursuit_open && !ended_on_suggestion;
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("suggestion")
            .task_id(None)
            .words(Some(generic_suggestion_notice(&address, waiting)))
            .address(Some(address))
            .at(ApiTime(row.created_at.to_utc()))
            .build(),
    )
}

pub(super) fn format_handoff(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Result<Option<ArrivalItem>, PersonRequestError> {
    let Some(request_id) = row.request_id else {
        return Ok(None);
    };
    let Some(request) = lookups.requests.get(&request_id) else {
        return Ok(None);
    };
    let Some(assignment) = lookups.assignments.get(&request_id) else {
        return Ok(None);
    };
    if row.source_id.is_some_and(|source| source != assignment.id) {
        return Ok(None);
    }
    let task = row
        .task_id
        .or(request.from_task_id)
        .and_then(|id| lookups.tasks.get(&id));
    let key = request
        .number
        .map(|number| format_key(KeyKind::Request, number));
    let address = request_web_address(lookups, request, key.as_deref());
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let label = request_name(request, &lookups.settings.catalogs);
    let waits_on = person_if_private(shared, assignment.to_person_id, lookups.names)?;
    let from = person_if_private(shared, assignment.from_person_id, lookups.names)?;
    let by = person_if_private(shared, assignment.by_person_id, lookups.names)?;
    let words = if shared {
        let status = crate::PersonRequestStatus::try_from(request.status.as_str())?;
        address.as_deref().map_or_else(
            || {
                if status == crate::PersonRequestStatus::Pending {
                    "A request is waiting".to_owned()
                } else {
                    "A request has ended".to_owned()
                }
            },
            |address| generic_request_notice(address, status),
        )
    } else {
        passing_words(
            label.as_deref().unwrap_or("The request"),
            from.as_ref(),
            waits_on.as_ref(),
            by.as_ref(),
            (&assignment.cause, assignment.reason.as_deref()),
        )
    };
    Ok(Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("handoff")
            .request_id(Some(request.id.to_string()))
            .task_id(task.map(|task| encode_task_id(task.random_id)))
            .key((!shared).then_some(key).flatten())
            .address(address)
            .short_link(private_short_link(lookups, request))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .waits_on(waits_on)
            .build(),
    ))
}

/// What words call a request: its key, else a server request's own words in quotation marks.
pub(super) fn request_name(
    request: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<String> {
    if let Some(number) = request.number {
        return Some(format_key(KeyKind::Request, number));
    }
    request.host_kind.as_ref()?;
    let words = decode_request_prompt(request, catalogs)?.text;
    Some(format!("\u{201c}{words}\u{201d}"))
}

/// Why a request was withdrawn; none where its asker withdrew it.
pub(super) fn withdrawal_reason(
    request: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<lorebay_messages::Message> {
    request.cause.as_ref()?;
    StoredReason::request(request).map(|reason| reason.message(catalogs))
}

pub(super) fn format_withdrawal(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let request = lookups.requests.get(&row.request_id?)?;
    let task = request.from_task_id.and_then(|id| lookups.tasks.get(&id));
    let key = request
        .number
        .map(|number| format_key(KeyKind::Request, number));
    let address = request_web_address(lookups, request, key.as_deref());
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        address.as_deref().map_or_else(
            || "A request was withdrawn".to_owned(),
            |address| format!("A request was withdrawn · open in Lorebay: {address}"),
        )
    } else {
        let label = request_name(request, &lookups.settings.catalogs);
        let label = label.as_deref().unwrap_or("The request");
        let reason = withdrawal_reason(request, &lookups.settings.catalogs)
            .map(|reason| reason.english())
            .or_else(|| request.cause.as_ref().map(|cause| cause.replace('_', " ")))?;
        let stop = if reason.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        format!("{label} was withdrawn: {reason}{stop}")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("withdrawal")
            .request_id(Some(request.id.to_string()))
            .task_id(task.map(|task| encode_task_id(task.random_id)))
            .key((!shared).then_some(key).flatten())
            .address(address)
            .short_link(private_short_link(lookups, request))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_taken_back(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let relay = lookups.relays.get(&row.source_id?)?;
    let Some(request_id) = row.request_id else {
        return format_verdict_taken_back(row, lookups, &relay.operation);
    };
    let request = lookups.requests.get(&request_id)?;
    let task = row
        .task_id
        .or(request.from_task_id)
        .and_then(|id| lookups.tasks.get(&id));
    let key = request
        .number
        .map(|number| format_key(KeyKind::Request, number));
    let address = request_web_address(lookups, request, key.as_deref());
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        address.as_deref().map_or_else(
            || "A decision was taken back".to_owned(),
            |address| format!("A decision was taken back · open in Lorebay: {address}"),
        )
    } else {
        let label = request_name(request, &lookups.settings.catalogs);
        let label = label.as_deref().unwrap_or("The request");
        let label = relay_change_label(label, relay);
        let noun = decision_noun(
            (&request.kind, request.reverses_decision),
            Some(&relay.operation),
        )
        .english();
        let actor = person_name(lookups.names, row.actor_person_id);
        match address.as_deref() {
            Some(address) => format!(
                "{label}'s {noun} was taken back by {actor} (Not me) · open in Lorebay: {address}"
            ),
            None => format!("{label}'s {noun} was taken back by {actor} (Not me)."),
        }
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("not_me")
            .request_id(Some(request.id.to_string()))
            .task_id(task.map(|task| encode_task_id(task.random_id)))
            .key((!shared).then_some(key).flatten())
            .address(address)
            .short_link(private_short_link(lookups, request))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

fn person_if_private(
    shared: bool,
    id: Option<Uuid>,
    names: &HashMap<String, String>,
) -> Result<Option<PersonRequestPerson>, PersonRequestError> {
    if shared {
        return Ok(None);
    }
    id.map(|person_id| named_person(names, person_id))
        .transpose()
}

fn private_task_short_link(
    lookups: &ArrivalLookups<'_>,
    task: &space_task::Model,
) -> Option<String> {
    (lookups.audience != RequestAudience::SharedChannel)
        .then(|| short_link(lookups.settings, LinkKind::Task, &task.link_token))
        .flatten()
}

fn private_short_link(
    lookups: &ArrivalLookups<'_>,
    request: &space_person_request::Model,
) -> Option<String> {
    (lookups.audience != RequestAudience::SharedChannel)
        .then(|| request_short_link(lookups.settings, &request.link_token))
        .flatten()
}

pub(super) fn format_answer(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let request = lookups.requests.get(&row.request_id?)?;
    let task = row
        .task_id
        .or(request.from_task_id)
        .and_then(|id| lookups.tasks.get(&id));
    let key = request
        .number
        .map(|number| format_key(KeyKind::Request, number));
    let address = request_web_address(lookups, request, key.as_deref());
    let short_link = if is_approved_archive(request) && address.is_none() {
        None
    } else {
        private_short_link(lookups, request)
    };
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared && request.status == "stale" {
        address.as_deref().map_or_else(
            || "A request has ended".to_owned(),
            |address| generic_request_notice(address, crate::PersonRequestStatus::Stale),
        )
    } else if shared {
        address.as_deref().map_or_else(
            || "A request was decided".to_owned(),
            |address| format!("A request was decided · open in Lorebay: {address}"),
        )
    } else {
        answer_words(row, request, lookups)
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("answer")
            .request_id(Some(request.id.to_string()))
            .task_id(task.map(|task| encode_task_id(task.random_id)))
            .key((!shared).then_some(key).flatten())
            .address(address)
            .short_link(short_link)
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_link_reported(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let file = lookups.files.get(&row.source_id?)?;
    let task = lookups.tasks.get(&row.task_id?)?;
    let file_key = format_key(KeyKind::File, file.number);
    let task_key = format_key(KeyKind::Task, task.number);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let file_segment = if shared || lookups.concealed {
        file.id.to_string()
    } else {
        file_key.clone()
    };
    let address = space_record_web_address(lookups, file.space_id, "files", &file_segment);
    let words = if shared {
        format!("Someone can't open a link · open in Lorebay: {address}")
    } else {
        let actor = person_name(lookups.names, row.actor_person_id);
        let label = file_display_name(file);
        format!("{actor} can't open {file_key} ({label}) on {task_key}.")
    };
    let file_short_link = (!shared)
        .then(|| short_link(lookups.settings, LinkKind::File, &file.link_token))
        .flatten();
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("link_reported")
            .task_id(Some(encode_task_id(task.random_id)))
            .file_id(Some(file.id.to_string()))
            .key((!shared).then_some(file_key))
            .address(Some(address))
            .short_link(file_short_link)
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_cancellation(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        format!("A task was canceled · open in Lorebay: {address}")
    } else {
        // A cancellation Lorebay makes on its own has no person to name.
        let by = row
            .actor_person_id
            .or(task.state_changed_by)
            .map(|id| format!(" by {}", person_name(lookups.names, Some(id))))
            .unwrap_or_default();
        let time = arrival_time(row.created_at, lookups);
        let reason = StoredReason::task(task)
            .map(|reason| reason.message(&lookups.settings.catalogs).english());
        let reason = reason
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("canceled");
        format!("{key} canceled{by} at {time}: {reason}")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("cancellation")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_blocker_removed(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let blocker = lookups.tasks.get(&row.source_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        format!("A task's canceled blocker was removed · open in Lorebay: {address}")
    } else {
        let actor = row
            .actor_person_id
            .and_then(|id| lookups.names.get(&id.to_string()))
            .map_or("Someone", String::as_str);
        let blocker_key = format_key(KeyKind::Task, blocker.number);
        format!("{actor} took {blocker_key} out of what {key} waits for.")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("blocker_removed")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_upstream_canceled(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.source_id?)?;
    let blocker = lookups.tasks.get(&row.task_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let is_parent =
        task.parent_id == Some(blocker.id) && task.holder.is_some() && task.holder == row.agent_id;
    let words = if shared {
        let what = if is_parent {
            "A task's parent was canceled"
        } else {
            "A task needs a new plan"
        };
        format!("{what} · open in Lorebay: {address}")
    } else {
        let blocker_key = format_key(KeyKind::Task, blocker.number);
        if is_parent {
            format!("{blocker_key}, {key}'s parent, was canceled. Finish or cancel {key}.")
        } else {
            format!("{key} needs a new plan: {blocker_key}, which blocks it, was canceled.")
        }
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("upstream_canceled")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_plan_result(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        format!("A planned task finished · open in Lorebay: {address}")
    } else {
        let summary = lookups
            .result_headlines
            .get(&task.id)
            .map(String::as_str)
            .unwrap_or(&task.title);
        let summary = bounded_reason_name(summary, lookups.settings.core.texts.cut_title);
        format!("{key} is done: '{summary}'. Name it in your next round if you use it.")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("plan_result")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_not_in_plan(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let plan = lookups.plans.get(&row.source_id?)?;
    let goal = lookups.goals.get(&plan.goal_id)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        format!("A task was left out of a goal's plan · open in Lorebay: {address}")
    } else {
        let agent = lookups
            .plan_agents
            .get(&plan.agent_id)
            .map_or("an agent", String::as_str);
        let goal_key = format_key(KeyKind::Goal, goal.number);
        format!("{key} was left out of {agent}'s plan for {goal_key}. Finish or cancel {key}.")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("not_in_plan")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

fn format_verdict_taken_back(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
    operation: &str,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let version = row.version?;
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let words = if shared {
        format!("A decision was taken back · open in Lorebay: {address}")
    } else {
        let label = match operation {
            "accept_task" => "acceptance of",
            "return_task" => "request for changes on",
            _ => "decline of",
        };
        let actor = person_name(lookups.names, row.actor_person_id);
        format!("The {label} {key}'s v{version} was taken back by {actor} (Not me).")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("not_me")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

pub(super) fn format_acceptance(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let actor = person_name(lookups.names, row.actor_person_id);
    let words = if shared {
        format!("A task was accepted · open in Lorebay: {address}")
    } else {
        let verdict = super::task_verdicts::format_verdict_words(
            super::TaskReviewState::Accepted,
            row.version?,
            (&actor, &actor),
            false,
            (None, None),
        );
        let time = arrival_time(row.created_at, lookups);
        format!("{key} {verdict} at {time}")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind("acceptance")
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

/// A returned or declined result, with the reviewer's reason.
pub(super) fn format_sent_back(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let task = lookups.tasks.get(&row.task_id?)?;
    let verdict = lookups.verdicts.get(&row.source_id?)?;
    let key = format_key(KeyKind::Task, task.number);
    let address = task_web_address(lookups, task.space_id, &key);
    let shared = lookups.audience == RequestAudience::SharedChannel;
    let (verb, why) = if row.kind == "return" {
        ("returned", return_reason(verdict))
    } else {
        ("declined", decline_reason(verdict, lookups))
    };
    let words = if shared {
        format!("A task was {verb} · open in Lorebay: {address}")
    } else {
        let actor = person_name(lookups.names, row.actor_person_id);
        let version = row.version?;
        let time = arrival_time(row.created_at, lookups);
        format!("{key} {verb} v{version} by {actor} at {time}: {why}")
    };
    Some(
        ArrivalItem::builder()
            .id(row.id.to_string())
            .kind(row.kind.clone())
            .task_id(Some(encode_task_id(task.random_id)))
            .key((!shared).then_some(key))
            .address(Some(address))
            .short_link(private_task_short_link(lookups, task))
            .words(Some(words))
            .at(ApiTime(row.created_at.with_timezone(&Utc)))
            .build(),
    )
}

fn return_reason(verdict: &space_task_verdict::Model) -> String {
    let words = verdict.reason.clone().unwrap_or_default();
    match &verdict.return_tag {
        Some(tag) => format!("{} · {words}", tag.replace('_', " ")),
        None => words,
    }
}

fn decline_reason(verdict: &space_task_verdict::Model, lookups: &ArrivalLookups<'_>) -> String {
    let reason = verdict.decline_reason.as_deref().unwrap_or_default();
    let reason = reason.replace('_', " ");
    match verdict
        .decline_of_task_id
        .and_then(|id| lookups.tasks.get(&id))
    {
        Some(target) => format!("{reason} of {}", format_key(KeyKind::Task, target.number)),
        None => reason,
    }
}

pub(super) fn format_goal_changed(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_changed")
}

pub(super) fn format_goal_reopened(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_reopened")
}

pub(super) fn format_goal_dropped(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_dropped")
}

pub(super) fn format_goal_returned(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_returned")
}

pub(super) fn format_goal_achieved(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_achieved")
}

pub(super) fn format_goal_not_yet(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_not_yet")
}

pub(super) fn format_goal_ready(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    format_goal_notice(row, lookups, "goal_ready")
}

pub(super) fn format_check_flipped(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let FlippedCheck {
        finding,
        number,
        agent,
    } = lookups.flips.get(&row.source_id?)?;
    let goal = lookups.goals.get(&finding.goal_id)?;
    let goal_key = format_key(KeyKind::Goal, goal.number);
    let address = goal_web_address(lookups, goal.space_id, &goal_key);
    let words = if lookups.audience == RequestAudience::SharedChannel {
        format!("A goal's check changed · open in Lorebay: {address}")
    } else {
        let (author, checker) = flip_author(row, lookups, agent.as_ref());
        let change = match finding.state.as_str() {
            "passed" => format!("passed · {checker} checked this"),
            "claimed_pass" => format!("has a claimed pass · {author} says it passes"),
            _ => format!("failed · failure reported by {author}"),
        };
        format!(
            "{} of {goal_key} {change} · {}",
            format_key(KeyKind::Check, *number),
            format_month_day(finding.created_at)
        )
    };
    Some(goal_item(
        row,
        lookups,
        ("check_flipped", None),
        (goal_key, address, words),
    ))
}

/// The name of a finding's author, and the name a `checked this` line gives them.
fn flip_author(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
    agent: Option<&GoalAgent>,
) -> (String, String) {
    agent.map_or_else(
        || {
            let person = person_name(lookups.names, row.actor_person_id);
            (person.clone(), person)
        },
        |agent| (agent.name.clone(), agent.label()),
    )
}

pub(super) fn format_pursuit_released(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Option<ArrivalItem> {
    let pursuit = lookups.pursuits.get(&row.source_id?)?;
    let goal = lookups.goals.get(&pursuit.goal_id)?;
    let goal_key = format_key(KeyKind::Goal, goal.number);
    let address = goal_web_address(lookups, goal.space_id, &goal_key);
    let words = if lookups.audience == RequestAudience::SharedChannel {
        format!("An agent was taken off a goal · open in Lorebay: {address}")
    } else {
        let actor = person_name(lookups.names, row.actor_person_id);
        let reason = StoredReason::pursuit(pursuit)?
            .message(&lookups.settings.catalogs)
            .english();
        format!("{actor} took you off {goal_key}: '{reason}'")
    };
    Some(goal_item(
        row,
        lookups,
        ("pursuit_released", None),
        (goal_key, address, words),
    ))
}

pub(super) fn format_goal_notice(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
    kind: &'static str,
) -> Option<ArrivalItem> {
    let task = match row.task_id {
        Some(id) => Some(lookups.tasks.get(&id)?),
        None => None,
    };
    let goal_id = match task {
        Some(_) => row.source_id?,
        None => {
            let id = row.source_id?;
            lookups
                .pursuits
                .get(&id)
                .map_or(id, |pursuit| pursuit.goal_id)
        }
    };
    let goal = lookups.goals.get(&goal_id)?;
    if kind == "goal_ready"
        && (goal.confirmation_state.as_deref() != Some("waiting")
            || goal.confirmation_claimed != Some(0))
    {
        return None;
    }
    let goal_key = format_key(KeyKind::Goal, goal.number);
    let task_key = task.map(|task| format_key(KeyKind::Task, task.number));
    let address = goal_web_address(lookups, goal.space_id, &goal_key);
    let words = if lookups.audience == RequestAudience::SharedChannel {
        let what = match kind {
            "goal_returned" => "A goal returned to Proposed",
            "goal_achieved" => "A goal was reached",
            "goal_changed" => "A goal changed",
            "goal_reopened" => "A goal was reopened",
            "goal_not_yet" => "A goal isn't reached yet",
            "goal_acknowledged" => "A blocked goal was acknowledged",
            "goal_answered" => "A blocked goal received a reply",
            "goal_ready" => "A goal is ready to confirm",
            _ => "A goal was dropped",
        };
        format!("{what} · open in Lorebay: {address}")
    } else {
        private_goal_notice_words(
            row,
            lookups,
            kind,
            (goal, &goal_key, task_key.as_deref(), &address),
        )?
    };
    let task_id = task.map(|task| encode_task_id(task.random_id));
    Some(goal_item(
        row,
        lookups,
        (kind, task_id),
        (goal_key, address, words),
    ))
}

fn private_goal_notice_words(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
    kind: &'static str,
    (goal, goal_key, task_key, address): (&space_goal::Model, &str, Option<&str>, &str),
) -> Option<String> {
    let actor = person_name(lookups.names, row.actor_person_id);
    let words = match kind {
        "goal_returned" => {
            let with_task = task_key.map_or_else(String::new, |key| format!(" ({key})"));
            format!(
                "{goal_key} returned to Proposed: agents wait until {actor} approves it.{with_task}"
            )
        }
        "goal_achieved" => achieved_words(goal_key, task_key, &actor),
        "goal_changed" => {
            let version = row.version.unwrap_or(goal.terms_version);
            changed_words(goal_key, task_key, &actor, version)
        }
        "goal_reopened" => {
            let version = row.version.unwrap_or(goal.terms_version);
            let ended_pursuer = row
                .source_id
                .and_then(|id| lookups.pursuits.get(&id))
                .is_some_and(|pursuit| pursuit.ended_at.is_some());
            reopened_words((goal_key, task_key), &actor, (version, ended_pursuer))
        }
        "goal_acknowledged" => {
            let request = lookups.requests.get(&row.request_id?)?;
            acknowledged_goal_words(row, request, &actor)?
        }
        "goal_answered" => {
            let request = lookups.requests.get(&row.request_id?)?;
            if request.status == "pending" {
                format!(
                    "{actor} took back the answer on {goal_key}; it is blocked again: {}",
                    request.prompt.as_deref().unwrap_or_default()
                )
            } else {
                format!(
                    "{actor} answered on {goal_key}: {}",
                    request.resolution_text.as_deref()?
                )
            }
        }
        "goal_not_yet" => {
            let reason = match row.request_id {
                Some(id) => lookups.requests.get(&id)?.resolution_text.as_deref()?,
                None => row.not_yet_reason.as_deref()?,
            };
            not_yet_words(goal_key, reason, &actor)
        }
        "goal_ready" => {
            let owner = person_name(lookups.names, Some(goal.owner_person_id));
            let link = short_link(lookups.settings, LinkKind::Goal, &goal.link_token)
                .unwrap_or_else(|| address.to_owned());
            let count = goal.confirmation_checks.as_ref()?.as_array()?.len();
            ready_words(goal_key, count, &owner, &link)
        }
        _ => dropped_words(goal, goal_key, task_key, &actor),
    };
    Some(words)
}

fn acknowledged_goal_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    actor: &str,
) -> Option<String> {
    let key = format!("R-{}", request.number?);
    match request
        .acknowledged_for
        .filter(|_| request.waits_on == row.actor_person_id)
    {
        Some(by) => format!(
            "{actor} has seen {key} and expects to answer by {}.",
            agent_time(by.to_utc(), &TimeZone::UTC, TimeStyle::DateClock)
        ),
        None => format!("{actor} has seen {key}."),
    }
    .into()
}

fn changed_words(goal_key: &str, task_key: Option<&str>, actor: &str, version: i64) -> String {
    let with_task = task_key.map_or_else(String::new, |key| format!(" with {key}"));
    format!(
        "{goal_key} is at terms v{version} now, changed by {actor}. Read {goal_key} before you go on{with_task}."
    )
}

fn reopened_words(
    (goal_key, task_key): (&str, Option<&str>),
    actor: &str,
    (version, ended_pursuer): (i64, bool),
) -> String {
    let with_task = task_key.map_or_else(String::new, |key| format!(" with {key}"));
    let action = if ended_pursuer {
        " and pursue it again"
    } else {
        ""
    };
    format!(
        "{actor} reopened {goal_key} at terms v{version}. Read {goal_key}{action} before you go on{with_task}."
    )
}

fn achieved_words(goal_key: &str, task_key: Option<&str>, actor: &str) -> String {
    let next = task_key.map_or_else(
        || "Stop working on it".to_owned(),
        |task| format!("Finish or cancel {task}"),
    );
    format!("{actor} confirmed {goal_key} reached. {next}; nothing new is filed under {goal_key}.")
}

fn not_yet_words(goal_key: &str, reason: &str, actor: &str) -> String {
    format!(
        "{actor} said not yet on {goal_key}: '{reason}'. Keep working on it and record a finding when it's ready."
    )
}

fn ready_words(goal_key: &str, count: usize, owner: &str, link: &str) -> String {
    let lead = if count == 1 {
        format!("The check of {goal_key} passes independently.")
    } else {
        format!("All {count} checks of {goal_key} pass independently.")
    };
    format!("{lead} {owner} confirms it's reached, or answers Not yet, at {link}.")
}

fn dropped_words(
    goal: &space_goal::Model,
    goal_key: &str,
    task_key: Option<&str>,
    actor: &str,
) -> String {
    let reason = goal
        .drop_reason
        .as_deref()
        .filter(|value| goal.state == "dropped" && !value.is_empty());
    match (reason, task_key) {
        (Some(reason), Some(task)) => format!(
            "{actor} dropped {goal_key}: '{reason}'. Finish or cancel {task}; nothing new is filed under {goal_key}."
        ),
        (Some(reason), None) => format!(
            "{actor} dropped {goal_key}: '{reason}'. Stop working on it; nothing new is filed under {goal_key}."
        ),
        (None, Some(task)) => format!(
            "{actor} dropped {goal_key}; it is open again. Read {goal_key} before you go on with {task}."
        ),
        (None, None) => format!(
            "{actor} dropped {goal_key}; it is open again. Pursue it again before you go on."
        ),
    }
}

fn goal_item(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
    (kind, task_id): (&'static str, Option<String>),
    (goal_key, address, words): (String, String, String),
) -> ArrivalItem {
    let shared = lookups.audience == RequestAudience::SharedChannel;
    ArrivalItem::builder()
        .id(row.id.to_string())
        .kind(kind)
        .task_id(task_id)
        .key((!shared).then_some(goal_key))
        .address(Some(address))
        .words(Some(words))
        .at(ApiTime(row.created_at.with_timezone(&Utc)))
        .build()
}

pub(super) fn format_readable_request(
    row: &agent_arrival::Model,
    projected: PersonRequestListItem,
    words_input: &ServerWordsInput,
    (audience, concealed): (RequestAudience, bool),
) -> ArrivalItem {
    let shared = audience == RequestAudience::SharedChannel;
    let key = (!shared).then(|| projected.key.clone()).flatten();
    let request_kind = (!shared).then(|| projected.kind.clone());
    let title = (!shared).then(|| projected.verb.clone());
    let request_id = projected.id.clone();
    let (waiting, line) = worded_request(projected, words_input, (shared, concealed));
    ArrivalItem::builder()
        .id(row.id.to_string())
        .kind("request")
        .request_id(Some(request_id))
        .key(key)
        .address(Some(waiting.address))
        .words(Some(line))
        .at(ApiTime(row.created_at.with_timezone(&Utc)))
        .request_kind(request_kind)
        .title(title)
        .build()
}

pub(super) fn format_unreadable_request(row: &agent_arrival::Model, count: u64) -> ArrivalItem {
    ArrivalItem::builder()
        .id(row.id.to_string())
        .kind("request")
        .at(ApiTime(row.created_at.with_timezone(&Utc)))
        .count(Some(count))
        .build()
}

pub(super) fn passed_reason_message(
    cause: &str,
) -> Option<(&'static str, lorebay_messages::Message)> {
    Some(match cause {
        "role_changed" => (
            "request_passed.role_changed",
            message!(messages, "request-passed-role-changed"),
        ),
        "goal_accepted" => (
            "request_passed.goal_accepted",
            message!(messages, "request-passed-goal-accepted"),
        ),
        "member_removed" => (
            "request_passed.member_removed",
            message!(messages, "request-passed-member-removed"),
        ),
        "member_left" => (
            "request_passed.member_left",
            message!(messages, "request-passed-member-left"),
        ),
        "person_removed" => (
            "request_passed.person_removed",
            message!(messages, "request-passed-person-removed"),
        ),
        "person_left" => (
            "request_passed.person_left",
            message!(messages, "request-passed-person-left"),
        ),
        _ => return None,
    })
}

pub(super) fn passing_words(
    key: &str,
    from: Option<&PersonRequestPerson>,
    to: Option<&PersonRequestPerson>,
    by: Option<&PersonRequestPerson>,
    (cause, stored_reason): (&str, Option<&str>),
) -> String {
    if let Some(person) = to {
        if cause == "handed_off" {
            let actor = by
                .or(from)
                .map_or("the previous waiter", |person| person.name.as_str());
            let why = stored_reason.unwrap_or(cause);
            return format!("{key} was handed to {} by {actor}: '{why}'.", person.name);
        }
        if cause == "reassigned" {
            let actor = by
                .or(from)
                .map_or("a space lead", |person| person.name.as_str());
            let why = stored_reason.unwrap_or(cause);
            return format!(
                "{key} was reassigned to {} by {actor}: '{why}'.",
                person.name
            );
        }
        if cause == "member_removed"
            && let Some(actor) = by
        {
            let removed = from.map_or("the previous waiter", |person| person.name.as_str());
            return format!(
                "{key} was reassigned to {} by {}: {removed} was removed from the space.",
                person.name, actor.name
            );
        }
    }
    let previous = from.map_or("the previous waiter", |person| person.name.as_str());
    let reason =
        passed_reason_message(cause).map_or_else(|| cause.to_owned(), |(_, msg)| msg.english());
    if let Some(person) = to {
        format!(
            "{key} passed to {} from {previous}: {reason}. It now waits on {}.",
            person.name, person.name
        )
    } else {
        format!(
            "{key} is unassigned after {previous}'s departure: no Owner remains. Its proposals stay open."
        )
    }
}

fn answer_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    lookups: &ArrivalLookups<'_>,
) -> String {
    let name = request_name(request, &lookups.settings.catalogs);
    let label = name.as_deref().unwrap_or("The request");
    match request.kind.as_str() {
        "knowledge" => knowledge_answer_words(row, request, label, lookups),
        "goal_change" => goal_change_answer_words(row, request, label, lookups),
        "goal_proposal" => voided_relay_words(row, request, label, lookups).unwrap_or_else(|| {
            let who = person_name(lookups.names, request.decided_by.or(row.actor_person_id));
            let goal = request
                .goal_id
                .and_then(|id| lookups.goals.get(&id))
                .map(|g| format_key(KeyKind::Goal, g.number))
                .unwrap_or_default();
            if request.resolution_decision.as_deref() == Some("approve_goal") {
                format!("{who} approved {goal}. Ask {who} whether you should work on it.")
            } else {
                match request.resolution_text.as_deref() {
                    Some(reason) => format!("{who} declined {goal}: '{reason}'."),
                    None => format!("{who} declined {goal}."),
                }
            }
        }),
        "question" => voided_relay_words(row, request, label, lookups).unwrap_or_else(|| {
            let decider = person_name(lookups.names, request.decided_by.or(row.actor_person_id));
            let time = arrival_time(request.decided_at.unwrap_or(row.created_at), lookups);
            let channel = channel_words(request, lookups);
            if request.resolution_decision.as_deref() == Some("decline_request") {
                match request.resolution_text.as_deref() {
                    Some(reason) => {
                        format!("{label} dismissed by {decider} {channel} at {time}: '{reason}'")
                    }
                    None => format!("{label} dismissed by {decider} {channel} at {time}"),
                }
            } else {
                let outcome = decision_outcome(request, &lookups.settings.catalogs);
                format!("{label} answered by {decider} {channel} at {time}: '{outcome}'")
            }
        }),
        "approval" => voided_relay_words(row, request, label, lookups)
            .unwrap_or_else(|| approval_answer_words(row, request, label, lookups)),
        "agent_join" => {
            let decider = person_name(lookups.names, request.decided_by.or(row.actor_person_id));
            let time = arrival_time(request.decided_at.unwrap_or(row.created_at), lookups);
            let verb = if request.resolution_decision.as_deref() == Some("ok_agent") {
                "approved"
            } else {
                "declined"
            };
            format!("{label} {verb} by {decider} at {time}")
        }
        _ => format!("{label} answered"),
    }
}

fn stale_knowledge_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    label: &str,
    lookups: &ArrivalLookups<'_>,
) -> Option<String> {
    let list = lookups.proposals.get(&request.id)?;
    let item = row.source_id.and_then(|id| {
        list.iter()
            .find(|proposal| proposal.id == id && proposal.status == "stale")
    })?;
    let decider = person_name(lookups.names, row.actor_person_id.or(request.decided_by));
    let time = arrival_time(item.decided_at.unwrap_or(row.created_at), lookups);
    let entry_ref = lookups.stale_entries.get(&item.knowledge_id).map_or_else(
        || item.knowledge_id.to_string(),
        |key| format!("{key} ({})", item.knowledge_id),
    );
    if list.len() > 1 {
        return Some(format!(
            "Proposal for entry {entry_ref} in {label} ({}) ended by {decider} at {time}: the entry was removed",
            request.id
        ));
    }
    Some(format!(
        "{label} ({}) ended by {decider} at {time}: entry {entry_ref} was removed",
        request.id
    ))
}

fn relayed_knowledge_answer_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    label: &str,
    lookups: &ArrivalLookups<'_>,
) -> Option<String> {
    let relay = row
        .source_id
        .and_then(|id| lookups.relays.get(&id))
        .filter(|relay| {
            relay.tenant_id == request.tenant_id
                && relay.request_id == Some(request.id)
                && matches!(
                    relay.operation.as_str(),
                    "decline_knowledge" | "approve_knowledge"
                )
        })?;
    let decider = person_name(lookups.names, row.actor_person_id.or(Some(relay.person_id)));
    let time = arrival_time(row.created_at, lookups);
    let verb = if relay.operation == "approve_knowledge" {
        "approved"
    } else {
        "declined"
    };
    let label = relay_change_label(label, relay);
    Some(format!("{label} {verb} by {decider} at {time}"))
}

fn knowledge_answer_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    label: &str,
    lookups: &ArrivalLookups<'_>,
) -> String {
    if let Some(words) = stale_knowledge_words(row, request, label, lookups) {
        return words;
    }
    let proposals = lookups
        .proposals
        .get(&request.id)
        .map_or(&[][..], Vec::as_slice);
    let exact = row.source_id.and_then(|id| {
        proposals
            .iter()
            .find(|proposal| proposal.decision_id == Some(id))
    });
    if exact.is_none()
        && let Some(words) = relayed_knowledge_answer_words(row, request, label, lookups)
    {
        return words;
    }
    let named_change = exact.map(|proposal| knowledge_change_label(label, proposal));
    let label = named_change.as_deref().unwrap_or(label);
    let proposal = exact.or_else(|| {
        proposals
            .iter()
            .find(|proposal| proposal.status != "pending")
    });
    let approved = proposal.is_none_or(|item| item.status == "approved");
    let decider_id = proposal
        .and_then(|item| item.decided_by)
        .or(request.decided_by)
        .or(row.actor_person_id);
    let decider = person_name(lookups.names, decider_id);
    let decided_at = proposal
        .and_then(|item| item.decided_at)
        .or(request.decided_at)
        .unwrap_or(row.created_at);
    let time = arrival_time(decided_at, lookups);
    if approved {
        if proposal.is_some_and(|item| item.edited) {
            return format!(
                "{label} approved by {decider} at {time}. {decider} changed its text before approving, so read the entry for what is in force."
            );
        }
        return format!("{label} approved by {decider} at {time}");
    }
    match proposal.and_then(|item| knowledge_decline_reason(item, lookups.duplicates)) {
        Some(reason) => format!("{label} declined by {decider} at {time}: '{reason}'"),
        None => format!("{label} declined by {decider} at {time}"),
    }
}

fn relay_change_label(label: &str, relay: &space_request_relay::Model) -> String {
    relay
        .proposal_id
        .map_or_else(|| label.to_owned(), |id| format!("{label} proposal {id}"))
}

fn knowledge_change_label(label: &str, proposal: &space_knowledge_proposal::Model) -> String {
    let path = proposal
        .new_path
        .as_deref()
        .or(proposal.base_path.as_deref());
    let id = proposal.id;
    match path {
        Some(path) => format!("{label} change to {path} (proposal {id})"),
        None => format!("{label} proposal {id}"),
    }
}

fn knowledge_decline_reason(
    proposal: &space_knowledge_proposal::Model,
    duplicates: &HashMap<Uuid, String>,
) -> Option<String> {
    let code = proposal
        .decline_reason
        .as_deref()
        .and_then(|code| super::DeclineReason::try_from(code).ok());
    let path = proposal
        .decline_duplicate_of
        .and_then(|id| duplicates.get(&id).map(String::as_str));
    let text = proposal.reject_reason.as_deref().filter(|v| !v.is_empty());
    super::person_request_list::format_decline_reason(code, path, text)
}

fn approval_answer_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    label: &str,
    lookups: &ArrivalLookups<'_>,
) -> String {
    if request.status == "stale" {
        let reason = StoredReason::request(request)
            .map(|reason| reason.message(&lookups.settings.catalogs).english())
            .unwrap_or_default();
        return format!("{label} went stale: {reason}.");
    }
    let decided_by = request.decided_by.or(row.actor_person_id);
    let decided_at = request.decided_at.unwrap_or(row.created_at);
    let time = arrival_time(decided_at, lookups);
    let approved = request.resolution_decision.as_deref() == Some("approve_request");
    // A server's own approval has no person or channel to name.
    if approved && decided_by.is_none() {
        return message!(
            messages,
            "request-approved-without-decider",
            request = Value::Text(label.to_owned()),
            time = Value::Text(time),
            words = Value::Text(request.resolution_text.clone().unwrap_or_default())
        )
        .english();
    }
    let decider = person_name(lookups.names, decided_by);
    let channel = channel_words(request, lookups);
    if approved {
        return format!("{label} approved by {decider} {channel} at {time}");
    }
    let reason = request
        .resolution_text
        .as_deref()
        .filter(|value| !value.is_empty());
    match reason {
        Some(reason) => format!("{label} declined by {decider} {channel} at {time}: '{reason}'"),
        None => format!("{label} declined by {decider} {channel} at {time}"),
    }
}

/// Words a decision voided before its delivery from the relay alone, without its outcome.
fn voided_relay_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    label: &str,
    lookups: &ArrivalLookups<'_>,
) -> Option<String> {
    let relay = row
        .source_id
        .filter(|id| request.decision_id != Some(*id))
        .and_then(|id| lookups.relays.get(&id))?;
    let verb = match relay.operation.as_str() {
        "answer_request" => "answered",
        "approve_goal" | "approve_request" => "approved",
        "decline_request" if request.kind == "question" => "dismissed",
        _ => "declined",
    };
    let decider = person_name(lookups.names, row.actor_person_id.or(Some(relay.person_id)));
    let channel = relayed_words(relay, lookups);
    let time = arrival_time(row.created_at, lookups);
    Some(format!("{label} {verb} by {decider} {channel} at {time}"))
}

fn channel_words(request: &space_person_request::Model, lookups: &ArrivalLookups<'_>) -> String {
    request
        .decision_id
        .and_then(|id| lookups.relays.get(&id))
        .map_or_else(
            || DecisionChannel::of_request(request).message().english(),
            |relay| relayed_words(relay, lookups),
        )
}

fn relayed_words(relay: &space_request_relay::Model, lookups: &ArrivalLookups<'_>) -> String {
    let agent = lookups.agents.get(&relay.agent_id);
    DecisionChannel::relayed(relay, agent.map_or("an agent", String::as_str))
        .message()
        .english()
}

fn request_web_address(
    lookups: &ArrivalLookups<'_>,
    request: &space_person_request::Model,
    key: Option<&str>,
) -> Option<String> {
    let words = lookups.words_input;
    let Some(space_id) = request.space_id else {
        let inbox = inbox_destination(&words.host, &words.namespace_id);
        return Some(inbox_with_request(&inbox, request.id));
    };
    let slug = lookups.space_slugs.get(&space_id)?;
    let id = request.id.to_string();
    let key = if lookups.concealed {
        Some(id.as_str())
    } else {
        key
    };
    Some(match key {
        Some(key) => format!(
            "{}/requests/{}",
            space_address(&words.host, &words.namespace, slug),
            key
        ),
        None => inbox_destination(&words.host, &words.namespace_id),
    })
}

fn task_web_address(lookups: &ArrivalLookups<'_>, space_id: Uuid, key: &str) -> String {
    space_record_web_address(lookups, space_id, "tasks", key)
}

fn goal_web_address(lookups: &ArrivalLookups<'_>, space_id: Uuid, key: &str) -> String {
    space_record_web_address(lookups, space_id, "goals", key)
}

fn space_record_web_address(
    lookups: &ArrivalLookups<'_>,
    space_id: Uuid,
    segment: &str,
    key: &str,
) -> String {
    let words = lookups.words_input;
    if let Some(slug) = lookups.space_slugs.get(&space_id) {
        return format!(
            "{}/{segment}/{}",
            space_address(&words.host, &words.namespace, slug),
            key
        );
    }
    inbox_destination(&words.host, &words.namespace_id)
}

fn person_name(names: &HashMap<String, String>, id: Option<Uuid>) -> String {
    id.map_or_else(
        || "a person".to_owned(),
        |id| {
            let name = names.get(&id.to_string()).cloned();
            name.unwrap_or_else(|| "a former member".to_owned())
        },
    )
}

fn arrival_time(at: DateTimeWithTimeZone, lookups: &ArrivalLookups<'_>) -> String {
    agent_time(at.to_utc(), &lookups.zone, TimeStyle::Offset)
}

fn goal_change_answer_words(
    row: &agent_arrival::Model,
    request: &space_person_request::Model,
    label: &str,
    lookups: &ArrivalLookups<'_>,
) -> String {
    if let Some(words) = voided_relay_words(row, request, label, lookups) {
        return words;
    }
    let goal = request.goal_id.and_then(|id| lookups.goals.get(&id));
    if request.status == "stale" {
        let reason = StoredReason::request(request)
            .map(|r| r.message(&lookups.settings.catalogs).english())
            .unwrap_or_default();
        let again = goal
            .filter(|g| g.state == "active")
            .map_or(String::new(), |g| {
                format!(
                    " Read {} and propose the change again.",
                    format_key(KeyKind::Goal, g.number)
                )
            });
        return format!("{label} went stale: {reason}.{again}");
    }
    let who = person_name(lookups.names, request.decided_by.or(row.actor_person_id));
    let channel = channel_words(request, lookups);
    let at = arrival_time(request.decided_at.unwrap_or(row.created_at), lookups);
    if request.resolution_decision.as_deref() == Some("approve_goal") {
        let key = goal
            .map(|g| format_key(KeyKind::Goal, g.number))
            .unwrap_or_default();
        let result = if request
            .values
            .as_ref()
            .is_some_and(|v| v["drop_reason"].is_string())
        {
            format!("{key} is dropped.")
        } else {
            format!("{key} is at terms v{}.", row.version.unwrap_or_default())
        };
        format!("{label} approved by {who} {channel} at {at}. {result}")
    } else {
        let reason = request
            .resolution_text
            .as_deref()
            .filter(|r| !r.is_empty())
            .map_or(String::new(), |r| format!(": '{r}'"));
        format!("{label} declined by {who} {channel} at {at}{reason}")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use chrono::{DateTime, FixedOffset};
    use jiff::tz::TimeZone;
    use sea_orm::prelude::DateTimeWithTimeZone;
    use uuid::Uuid;

    use super::{ArrivalLookups, format_goal_ready};
    use crate::domain::request_arrivals::ArrivalItem;
    use crate::entity::{agent_arrival, space_goal, space_goal_pursuit};
    use crate::{LibrarySettings, RequestAudience, ServerWordsInput};

    fn test_time() -> DateTimeWithTimeZone {
        DateTime::parse_from_rfc3339("2026-12-01T12:00:00Z")
            .unwrap()
            .with_timezone(&FixedOffset::east_opt(0).unwrap())
    }

    fn test_goal(
        (tenant_id, space_id, owner_id): (Uuid, Uuid, Uuid),
        confirmation_state: Option<&str>,
        confirmation_claimed: Option<i32>,
    ) -> space_goal::Model {
        let now = test_time();
        space_goal::Model {
            id: Uuid::from_u128(10),
            tenant_id,
            space_id,
            number: 1,
            link_token: "3vb8yt6c".into(),
            title: "Launch plan".into(),
            state: "active".into(),
            kind: "finite".into(),
            owner_person_id: owner_id,
            terms_version: 1,
            revision: 1,
            next_check_number: 2,
            confirmation_state: confirmation_state.map(str::to_owned),
            confirmation_head: Some("The check passes".into()),
            confirmation_claimed,
            confirmation_checks: None,
            confirmation_version: Some(1),
            confirmation_independent: true,
            confirmation_superseded_request_id: None,
            not_yet_reason: None,
            not_yet_at: None,
            not_yet_by: None,
            not_yet_check_id: None,
            health: None,
            health_rules: None,
            health_due_at: None,
            finished_at: None,
            finished_by_person_id: None,
            drop_reason: None,
            active_since: now,
            passed_from_person_id: None,
            passed_cause: None,
            passed_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn test_pursuit(
        (tenant_id, space_id, goal_id): (Uuid, Uuid, Uuid),
        (agent_id, owner_id): (Uuid, Uuid),
    ) -> space_goal_pursuit::Model {
        let now = test_time();
        space_goal_pursuit::Model {
            id: Uuid::from_u128(20),
            tenant_id,
            space_id,
            goal_id,
            agent_id,
            sponsor_person_id: owner_id,
            started_at: now,
            ended_at: None,
            end_reason: None,
            end_reason_code: None,
            end_reason_values: None,
            goal_mode: None,
            goal_mode_bound_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    fn test_settings() -> LibrarySettings {
        LibrarySettings::builder()
            .public_url("https://lorebay.example.com")
            .web_base("https://lorebay.example.com")
            .mcp_path("/mcp")
            .server_name("lorebay")
            .server_version("0.1.0")
            .authorization_server("https://lorebay.example.com")
            .build()
    }

    fn test_arrival(
        (tenant_id, space_id, owner_id, agent_id): (Uuid, Uuid, Uuid, Uuid),
        pursuit_id: Uuid,
    ) -> agent_arrival::Model {
        agent_arrival::Model {
            id: Uuid::from_u128(30),
            tenant_id,
            seq: 1,
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "goal_ready".into(),
            route: "agent".into(),
            request_id: None,
            task_id: None,
            source_id: Some(pursuit_id),
            actor_person_id: Some(owner_id),
            not_yet_reason: None,
            version: Some(1),
            target_sign_in_id: None,
            target_session_key: None,
            acknowledged: false,
            created_at: test_time(),
        }
    }

    fn test_words(tenant_id: Uuid) -> ServerWordsInput {
        ServerWordsInput::builder()
            .host("https://lorebay.example.com")
            .namespace("team")
            .namespace_id(tenant_id.to_string())
            .build()
    }

    fn format_ready_for_state(
        confirmation_state: Option<&str>,
        confirmation_claimed: Option<i32>,
    ) -> Option<ArrivalItem> {
        let ids = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let (tenant_id, space_id, owner_id, agent_id) = ids;
        let goal = test_goal(
            (tenant_id, space_id, owner_id),
            confirmation_state,
            confirmation_claimed,
        );
        let pursuit = test_pursuit((tenant_id, space_id, goal.id), (agent_id, owner_id));
        let row = test_arrival(ids, pursuit.id);
        let (settings, words_input) = (test_settings(), test_words(tenant_id));
        let space_slugs = HashMap::from([(space_id, "annual-plans".into())]);
        let pursuits = HashMap::from([(pursuit.id, pursuit)]);
        let goals = HashMap::from([(goal.id, goal)]);
        let (names, tasks, files, plans, flips, requests) = Default::default();
        let (assignments, proposals, stale_entries, duplicates, relays, verdicts) =
            Default::default();
        let (headlines, agents, plan_agents) = Default::default();
        let lookups = ArrivalLookups {
            suggestions: &HashMap::new(),
            suggestion_rows: &HashMap::new(),
            settings: &settings,
            names: &names,
            space_slugs: &space_slugs,
            tasks: &tasks,
            files: &files,
            goals: &goals,
            plans: &plans,
            pursuits: &pursuits,
            flips: &flips,
            requests: &requests,
            assignments: &assignments,
            proposals: &proposals,
            stale_entries: &stale_entries,
            duplicates: &duplicates,
            relays: &relays,
            verdicts: &verdicts,
            result_headlines: &headlines,
            agents: &agents,
            plan_agents: &plan_agents,
            words_input: &words_input,
            audience: RequestAudience::SharedChannel,
            concealed: false,
            zone: TimeZone::UTC,
        };
        format_goal_ready(&row, &lookups)
    }

    #[test]
    fn goal_ready_shared_channel_words_and_drops_stale_notices() {
        let item = format_ready_for_state(Some("waiting"), Some(0))
            .expect("waiting independent goal_ready");
        assert_eq!(
            item.words.as_deref(),
            Some(
                "A goal is ready to confirm · open in Lorebay: https://lorebay.example.com/team/annual-plans/goals/G-1"
            )
        );
        for (state, claimed) in [(Some("not_yet"), Some(0)), (Some("waiting"), Some(1))] {
            assert!(
                format_ready_for_state(state, claimed).is_none(),
                "stale goal_ready must drop in shared channel for ({state:?}, {claimed:?})"
            );
        }
    }
}
