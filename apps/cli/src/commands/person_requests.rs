use std::time::Duration;

use chrono::{DateTime, Utc};
use clap::ValueEnum;
use lorebay_types::sha256_hex;
use reqwest::Method;
use serde_json::{Value, json};
use tokio::signal::ctrl_c;
use tokio::sync::oneshot;
use tokio::time::sleep;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::addressing::{Space, is_knowledge_key, resolve_sign_in};
use crate::args::{
    ContentOptions, DeclineReason, GoalEditOptions, KnowledgeApprovalChanges, KnowledgeChanges,
    OutputMode, Page, PersonRequestCommand, PersonRequestStatus,
};
use crate::constants::{
    AGENT_NOT_WAITING, CLI_CANCELLED, CLI_DECISION_REFUSED, CLI_USAGE, CODE, DESTINATION,
    NAMESPACES, OUTCOME_WAITING, REQUEST_ALREADY_DECIDED, REQUEST_ALREADY_STALE,
    REQUEST_ALREADY_WITHDRAWN, REQUEST_GROUP, USAGE_EXIT,
};
use crate::credentials::{
    ReviewedProposal, Session, StateAccess, Store, WriteTarget, WriteTargetKind,
};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, on_bases, poll_interval};
use crate::login::launch_browser;
use crate::output::{
    self, AfterOutput, Field, Fields, GoalProposalReviewDelivery, Outcome, ProposalReviewDelivery,
    Render,
};
use crate::writes::WriteKey;

use super::goals;
use super::knowledge::entry_named;
use super::not_me;
use super::records::{self, RecordKind};
use super::request_words::{change_field, words_fields};
use super::tasks::multiline_indent;
use super::{
    Listing, api_path, content, display_field, display_time, display_value, format_age, list_page,
    namespaces, next_page, page_outcome, person_name, read_page,
};

// The server's words for this channel are a place, so they follow the name with no separator.
const STEP_UP_CHANNEL: &str = "on the step-up page";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Revisions {
    blocks: Vec<Fields>,
}

impl Render for Revisions {
    fn human(&self) -> String {
        self.blocks
            .iter()
            .map(Render::human)
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

pub(super) async fn run(
    command: PersonRequestCommand,
    store: &Store,
    mode: OutputMode,
    matches: &clap::ArgMatches,
) -> Result<Outcome> {
    match command {
        PersonRequestCommand::Accept {
            space,
            person_request,
            quote,
        } => accept_asked(store, space.as_deref(), &person_request, quote).await,
        PersonRequestCommand::Answer {
            space,
            person_request,
            answer: text,
            option,
        } => answer(store, (space, person_request), (text, option)).await,
        PersonRequestCommand::Approve {
            edit,
            space,
            person_request,
            no_wait,
            version,
            hash,
            changes,
        } => {
            approve(
                store,
                (space, person_request),
                (version.as_deref(), hash.as_deref()),
                (no_wait, mode, changes),
                (&edit, subcommand_matches(matches)?),
            )
            .await
        }
        PersonRequestCommand::Decline {
            space,
            person_request,
            reason,
            duplicate_of,
            text,
        } => {
            let input = decline_input(reason, duplicate_of, text);
            decline(store, (space.as_deref(), &person_request), input, mode).await
        }
        PersonRequestCommand::List {
            relayed: true,
            space,
            agent,
            page,
            ..
        } => relayed(store, space.as_deref(), agent, page).await,
        PersonRequestCommand::List {
            space: Some(space),
            status,
            keyword,
            page,
            ..
        } => list(store, &space, page, (status, keyword)).await,
        PersonRequestCommand::List { page, .. } => waiting_on_you(store, page, mode).await,
        other => run_rest(other, store, mode, matches).await,
    }
}

async fn acknowledge(
    store: &Store,
    (space, reference): (Option<String>, String),
    (by, quote): (String, Option<String>),
) -> Result<Outcome> {
    let (space, goal, id) = asked_goal(
        store,
        space.as_deref(),
        &reference,
        ("blocked_goal", "acknowledge"),
    )
    .await?;
    goals::acknowledge((&space, &goal), (Some(&id), &by, quote.as_deref())).await
}

async fn run_rest(
    command: PersonRequestCommand,
    store: &Store,
    mode: OutputMode,
    matches: &clap::ArgMatches,
) -> Result<Outcome> {
    match command {
        PersonRequestCommand::Ack {
            space,
            person_request,
            by,
            quote,
        } => acknowledge(store, (space, person_request), (by, quote)).await,
        PersonRequestCommand::NotMe {
            space,
            person_request,
            decision,
            yes,
        } => not_me::request(store, (space, person_request), decision, (yes, mode)).await,
        PersonRequestCommand::Revisions {
            space,
            person_request,
            proposal_id,
            page,
        } => revisions(store, (space, person_request), &proposal_id, page).await,
        PersonRequestCommand::Show {
            space,
            person_request,
        } => show_request(store, space.as_deref(), &person_request).await,
        PersonRequestCommand::Withdraw {
            space,
            person_request,
        } => withdraw(store, space.as_deref(), &person_request).await,
        other => run_goal_answer(other, store, mode, matches).await,
    }
}

async fn run_goal_answer(
    command: PersonRequestCommand,
    store: &Store,
    mode: OutputMode,
    matches: &clap::ArgMatches,
) -> Result<Outcome> {
    match command {
        PersonRequestCommand::Confirm {
            space,
            person_request,
            yes,
            quote,
            no_wait,
        } => {
            confirm_asked(
                store,
                (space.as_deref(), &person_request),
                (yes, quote.as_deref(), mode),
                no_wait,
            )
            .await
        }
        PersonRequestCommand::NotYet {
            space,
            person_request,
            reason,
            check,
            quote,
            revision,
        } => {
            answer_not_yet(
                store,
                (space.as_deref(), &person_request),
                (&reason, check.as_deref(), quote.as_deref(), revision),
            )
            .await
        }
        other => run_proposal_write(other, store, matches).await,
    }
}

async fn run_proposal_write(
    command: PersonRequestCommand,
    store: &Store,
    matches: &clap::ArgMatches,
) -> Result<Outcome> {
    match command {
        PersonRequestCommand::Change {
            space,
            entry,
            changes,
            version,
            rationale,
        } => change(store, (space, entry), version, (changes, rationale)).await,
        PersonRequestCommand::Create {
            space,
            path,
            name,
            summary,
            content: source,
            rationale,
        } => {
            create(
                store,
                space.as_deref(),
                (path, name),
                (summary, rationale),
                source,
            )
            .await
        }
        PersonRequestCommand::Delete {
            space,
            entry,
            version,
            rationale,
        } => delete(store, (space, entry), version, rationale).await,
        PersonRequestCommand::Revise {
            edit,
            space,
            person_request,
            proposal_id,
            changes,
            rationale,
        } => {
            revise(
                store,
                (space, person_request),
                proposal_id.as_deref(),
                (changes, rationale),
                (&edit, subcommand_matches(matches)?),
            )
            .await
        }
        _ => Err(Failure::Usage("Unexpected request subcommand.".into())),
    }
}

fn subcommand_matches(matches: &clap::ArgMatches) -> Result<&clap::ArgMatches> {
    matches
        .subcommand_matches("request")
        .and_then(|m| m.subcommand())
        .map(|(_, m)| m)
        .ok_or_else(invalid_response)
}

/// Where a request is served: in its space, or by ID in the signed-in namespace.
pub(super) enum RequestPlace {
    Namespace(Session),
    Space(Space),
}

impl RequestPlace {
    async fn named(store: &Store, supplied: Option<&str>, item: &str) -> Result<(Self, String)> {
        if supplied.is_none() && Uuid::parse_str(item).is_ok() {
            let session = resolve_sign_in(store, REQUEST_GROUP).await?;
            return Ok((Self::Namespace(session), item.to_owned()));
        }
        let (space, key) = Space::item(store, supplied, item, REQUEST_GROUP).await?;
        Ok((Self::Space(space), key))
    }

    pub(super) fn session(&self) -> &Session {
        match self {
            Self::Namespace(session) => session,
            Self::Space(space) => &space.session,
        }
    }

    fn path(&self, tail: &[&str]) -> Result<String> {
        match self {
            Self::Namespace(session) => {
                let mut segments = vec![NAMESPACES, &session.sign_in.namespace, PERSON_REQUESTS];
                segments.extend_from_slice(tail);
                api_path(&segments)
            }
            Self::Space(space) => {
                let mut segments = vec![PERSON_REQUESTS];
                segments.extend_from_slice(tail);
                space.path(&segments)
            }
        }
    }

    pub(super) async fn read(&self, key: &str) -> Result<Value> {
        Http::for_session(self.session())?
            .authorized(self.session(), Method::GET, &self.path(&[key])?, None)
            .await
    }
}

/// Places a request to decide. One named by ID alone is read first: a proposal is decided in its space.
pub(super) async fn placed(
    store: &Store,
    supplied: Option<&str>,
    item: &str,
) -> Result<(RequestPlace, String, Option<Value>)> {
    let (place, key) = RequestPlace::named(store, supplied, item).await?;
    if matches!(place, RequestPlace::Space(_)) {
        return Ok((place, key, None));
    }
    let current = place.read(&key).await?;
    let space = &current["space"];
    let place = match (space["slug"].as_str(), space["id"].as_str()) {
        (Some(slug), Some(id)) => RequestPlace::Space(
            Space::builder()
                .session(place.session().clone())
                .slug(slug)
                .id(id.to_owned())
                .build(),
        ),
        _ => place,
    };
    Ok((place, key, Some(current)))
}

/// The goal an Achievement request asks about, with its space and the request's ID.
async fn accept_asked(
    store: &Store,
    space: Option<&str>,
    person_request: &str,
    quote: Option<String>,
) -> Result<Outcome> {
    let (space, goal, id) =
        asked_goal(store, space, person_request, ("ownership", "accept")).await?;
    goals::block_action(
        (&space, &goal),
        "accept",
        json!({"request":id,"quote":quote}),
    )
    .await
}

async fn decline(
    store: &Store,
    (space, person_request): (Option<&str>, &str),
    mut input: Value,
    mode: OutputMode,
) -> Result<Outcome> {
    let named = records::named(store, space, person_request, RecordKind::Request).await?;
    let store = &named.store;
    let (place, key, current) = placed(store, named.space.as_deref(), &named.item).await?;
    let current = match current {
        Some(current) => current,
        None => place.read(&key).await?,
    };
    if let Some(outcome) = decline_goal_request(&place, &current, &input, mode).await? {
        return Ok(outcome);
    }
    if WriteKey::saved_target(store, &place.session().sign_in)
        .await?
        .is_none()
        && let Some(preview) = verify_proposal_read(
            place.session(),
            &current,
            &key,
            (None, None),
            ("decline", mode),
        )
        .await?
    {
        return Ok(preview);
    }
    if let (RequestPlace::Space(space), Some(duplicate_of)) =
        (&place, input["duplicate_of"].as_str().map(str::to_owned))
    {
        let resolved =
            records::same_space_item(space, &duplicate_of, RecordKind::Entry, "--duplicate-of")
                .await?;
        input["duplicate_of"] = json!(resolved);
    }
    decide_request(store, (&place, &key), "decline", input, Some(current)).await
}

async fn decline_goal_request(
    place: &RequestPlace,
    current: &Value,
    input: &Value,
    mode: OutputMode,
) -> Result<Option<Outcome>> {
    if current["target"]["kind"] != "goal" {
        return Ok(None);
    }
    let reason = input["text"].as_str().or_else(|| input["reason"].as_str());
    match current["kind"].as_str() {
        Some("ownership") => {
            let goal = current["target"]["id"]
                .as_str()
                .ok_or_else(invalid_response)?;
            let RequestPlace::Space(space) = place else {
                return Err(invalid_response());
            };
            goals::block_action(
                (space, goal),
                "decline",
                json!({"request": current["id"], "reason": reason.unwrap_or_default()}),
            )
            .await
            .map(Some)
        }
        Some("proposal") => {
            let goal = current["target"]["id"]
                .as_str()
                .ok_or_else(|| Failure::local(CLI_USAGE, "The request names no goal."))?;
            let RequestPlace::Space(space) = place else {
                return Err(Failure::local(CLI_USAGE, "The goal has no space."));
            };
            let reason = reason
                .filter(|text| !text.trim().is_empty())
                .ok_or_else(|| Failure::local(CLI_USAGE, "Give a decline reason with --text."))?;
            goals::decide_proposal(
                (space, goal),
                (current["id"].as_str(), None),
                (
                    "decline",
                    current["target"]["version"].as_i64(),
                    Some(reason),
                    None,
                ),
                (None, (mode, false)),
            )
            .await
            .map(Some)
        }
        _ => Ok(None),
    }
}

async fn confirm_asked(
    store: &Store,
    (space, person_request): (Option<&str>, &str),
    (yes, quote, mode): (bool, Option<&str>, OutputMode),
    no_wait: bool,
) -> Result<Outcome> {
    let (space, goal, id) =
        asked_goal(store, space, person_request, ("achievement", "confirm")).await?;
    goals::confirm((&space, &goal), Some(&id), (yes, quote, mode, no_wait)).await
}

async fn answer_not_yet(
    store: &Store,
    (space, person_request): (Option<&str>, &str),
    (reason, check, quote, revision): (&str, Option<&str>, Option<&str>, Option<i64>),
) -> Result<Outcome> {
    let named = records::named(store, space, person_request, RecordKind::Request).await?;
    let (place, key, current) = placed(&named.store, named.space.as_deref(), &named.item).await?;
    if let Some(target) =
        WriteKey::saved_target(&place.session().store, &place.session().sign_in).await?
        && target.path.is_some()
    {
        return goals::not_yet_saved(place.session(), target, (reason, check, quote)).await;
    }
    let (space, goal, id) =
        asked_goal_from((place, &key, current), ("achievement", "confirm")).await?;
    goals::not_yet((&space, &goal), Some(&id), (reason, check, quote, revision)).await
}

async fn asked_goal(
    store: &Store,
    supplied: Option<&str>,
    reference: &str,
    asked: (&str, &str),
) -> Result<(Space, String, String)> {
    let named = records::named(store, supplied, reference, RecordKind::Request).await?;
    let store = &named.store;
    let (place, key, current) = placed(store, named.space.as_deref(), &named.item).await?;
    asked_goal_from((place, &key, current), asked).await
}

async fn asked_goal_from(
    (place, key, current): (RequestPlace, &str, Option<Value>),
    (kind, verb): (&str, &str),
) -> Result<(Space, String, String)> {
    let current = match current {
        Some(current) => current,
        None => place.read(key).await?,
    };
    let goal = current["target"]["id"]
        .as_str()
        .filter(|_| current["target"]["kind"] == "goal" && current["kind"] == kind);
    let (RequestPlace::Space(space), Some(goal), Some(id)) = (place, goal, current["id"].as_str())
    else {
        return Err(Failure::local(
            CLI_USAGE,
            format!("{key} doesn't ask you to {verb} a goal."),
        ));
    };
    Ok((space, goal.to_owned(), id.to_owned()))
}

pub(super) async fn show(space: &Space, person_request: &str) -> Result<Outcome> {
    let place = RequestPlace::Space(space.clone());
    let current = place.read(person_request).await?;
    Ok(reviewed_outcome(place.session(), current))
}

pub(super) async fn request(
    session: &Session,
    (method, path): (Method, String),
    body: Option<&Value>,
    digest: Option<&str>,
) -> Result<Outcome> {
    let response = Http::for_session(session)?
        .authorized_input(session, (method, &path), body, digest)
        .await?;
    Ok(request_outcome(response))
}

pub(super) fn request_outcome(response: Value) -> Outcome {
    let body = response
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|requests| requests.first())
        .unwrap_or(&response);
    if let Some(say) = output::notice_say(body) {
        return Outcome::sentence(response.clone(), say);
    }
    // The server says why a Rule change can't be approved when it serves no step-up page.
    let unapprovable = body["say"].is_string();
    let mut values = [
        ("Key", "key"),
        ("Status", "status"),
        ("Waits on", "waits_on"),
        ("Requested by", "requested_by"),
        ("Source task", "from_task_key"),
        ("Created at", "created_at"),
    ]
    .into_iter()
    .filter(|(_, field)| *field != "waits_on" || body["status"] == "pending")
    .map(|(label, field)| {
        let value = match field {
            "key" => request_label(body).unwrap_or_default().to_owned(),
            _ => person_request_field(body, field),
        };
        Field::SingleLine(label, value)
    })
    .collect::<Vec<_>>();
    let words = space_field(body).into_iter().chain(words_fields(body));
    values.splice(1..1, words);
    values.extend(decision_fields(body));
    if body["proposals"][0].is_null() {
        values.push(Field::SingleLine(
            "Decisions",
            decision_line(body, unapprovable),
        ));
    }
    values.extend(assignment_fields(body));
    values.extend(answer_fields(body).chain(taken_back_fields(body)));
    for proposal in body["proposals"].as_array().into_iter().flatten() {
        values.extend(proposal_fields(&body["words"], proposal, unapprovable));
    }
    if let Some(say) = body.get("say") {
        values.push(Field::SingleLine("Note", display_value(say)));
    }
    if let Some(note) = body["words"]["note"].as_str() {
        values.push(Field::SingleLine("Note", note.to_owned()));
    }
    for (label, field) in [
        ("Was outdated", "was_outdated"),
        ("Approval version", APPROVAL_VERSION),
    ] {
        if let Some(value) = body.get(field) {
            values.push(Field::SingleLine(label, display_value(value)));
        }
    }
    Outcome::new(response, Fields::builder().values(values).build())
}

fn decision_fields(record: &Value) -> impl Iterator<Item = Field> {
    let status = record["status"].as_str();
    let (actor, time) = match status {
        Some("withdrawn") => (
            record["decided_by"].as_str().map(|_| "Withdrawn by"),
            "Withdrawn at",
        ),
        Some("stale") => (None, "Closed at"),
        _ => (Some("Decided by"), "Decided at"),
    };
    let reason = match status {
        Some("withdrawn" | "stale") if special_status(record).is_none() => record["reason"]
            .as_str()
            .filter(|reason| !reason.trim().is_empty()),
        _ => None,
    };
    [
        actor.map(|label| Field::SingleLine(label, person_request_field(record, "decided_by"))),
        Some(Field::SingleLine(
            time,
            person_request_field(record, "decided_at"),
        )),
        reason.map(|reason| Field::Multiline("Reason", multiline_indent(reason))),
    ]
    .into_iter()
    .flatten()
}

fn answer_fields(request: &Value) -> impl Iterator<Item = Field> {
    let resolution = &request["resolution"];
    let answered = matches!(
        resolution["decision"].as_str(),
        Some("answer_request" | "answer_goal")
    );
    [
        ("Answer", &resolution["outcome"]),
        ("Channel", &resolution["channel"]),
        ("Quoted words", &resolution["relay"]["quote"]),
    ]
    .into_iter()
    .filter_map(move |(label, value)| {
        let text = value.as_str().filter(|_| answered)?;
        Some(Field::Multiline(label, multiline_indent(text)))
    })
}

fn taken_back_fields(request: &Value) -> impl Iterator<Item = Field> {
    let decisions = request["taken_back_decisions"].as_array();
    decisions.into_iter().flatten().map(|decision| {
        let outcome = display_value(&decision["outcome"]);
        let by = &decision["voided_by"];
        let name = person_name(&by["name"], by["former"] == true);
        let line = one_line(format!("{outcome} · taken back by {name} (Not me)"));
        Field::SingleLine("Taken back", line)
    })
}

// Words such as "Archive this space" leave the space to this line.
fn space_field(request: &Value) -> Option<Field> {
    let target = &request["target"];
    let title = target["title"].as_str()?;
    (target["kind"] == "space").then(|| Field::SingleLine("Space", title.to_owned()))
}

pub(super) fn outdated_guidance(failure: Failure) -> Failure {
    if failure.body()[CODE] != "knowledge.proposal_out_of_date" {
        return failure;
    }
    failure.context(
        "Read the parent request and current entry. The original submitter can revise the proposal with --proposal-id and reconciled changes. Review the revision before approving it."
    )
}

const APPROVAL_VERSION: &str = "approval_version";
const PERSON_REQUESTS: &str = "requests";
const WAITING_VERBS: [&str; 4] = ["answer", "approve", "review", "decide"];

pub(super) async fn show_request(
    store: &Store,
    supplied: Option<&str>,
    person_request: &str,
) -> Result<Outcome> {
    let named = records::named(store, supplied, person_request, RecordKind::Request).await?;
    let store = &named.store;
    let (place, key) = RequestPlace::named(store, named.space.as_deref(), &named.item).await?;
    let current = place.read(&key).await?;
    Ok(reviewed_outcome(place.session(), current))
}

fn single_proposal(request: &Value) -> Option<&Value> {
    let [proposal] = request["proposals"].as_array()?.as_slice() else {
        return None;
    };
    Some(proposal)
}

fn proposal_review(request: &Value) -> Option<(Uuid, ReviewedProposal)> {
    let proposal = single_proposal(request)?;
    Some((
        Uuid::parse_str(request["id"].as_str()?).ok()?,
        ReviewedProposal::builder()
            .id(Uuid::parse_str(proposal["id"].as_str()?).ok()?)
            .revision(proposal["revision"].as_i64()?)
            .hash(proposal["hash"].as_str()?)
            .build(),
    ))
}

pub(super) fn goal_proposal_review(request: &Value) -> Option<(Uuid, i64)> {
    if request["kind"] != "proposal" || request["target"]["kind"] != "goal" {
        return None;
    }
    Some((
        Uuid::parse_str(request["id"].as_str()?).ok()?,
        request["target"]["version"].as_i64()?,
    ))
}

fn goal_approval_mark(request: Uuid, version: i64) -> String {
    const APPROVAL_MARK_HEX_DIGITS: usize = 24;
    sha256_hex(&format!("{request}:{version}"))
        .chars()
        .take(APPROVAL_MARK_HEX_DIGITS)
        .collect()
}

pub(super) fn remember_goal_after_output(
    mut outcome: Outcome,
    session: &Session,
    request: Uuid,
    version: i64,
) -> Outcome {
    outcome.ending = Some(AfterOutput::RememberGoalProposal(Box::new(
        GoalProposalReviewDelivery::builder()
            .session(session.clone())
            .request(request)
            .version(version)
            .build(),
    )));
    outcome
}

fn reviewed_outcome(session: &Session, mut current: Value) -> Outcome {
    if let Some((request, version)) = goal_proposal_review(&current) {
        if current["decisions"]
            .as_array()
            .is_some_and(|decisions| decisions.iter().any(|d| d["operation"] == "approve_goal"))
        {
            current[APPROVAL_VERSION] = json!(goal_approval_mark(request, version));
        }
        return remember_goal_after_output(request_outcome(current), session, request, version);
    }
    let Some((request, proposal)) = proposal_review(&current) else {
        return request_outcome(current);
    };
    if single_proposal(&current).is_some_and(|proposal| can_approve(&current, proposal)) {
        current[APPROVAL_VERSION] = json!(proposal.mark(request));
    }
    let mut outcome = request_outcome(current);
    outcome.ending = Some(AfterOutput::RememberProposal(Box::new(
        ProposalReviewDelivery::builder()
            .session(session.clone())
            .request(request)
            .proposal(proposal)
            .build(),
    )));
    outcome
}

async fn withdraw(store: &Store, space: Option<&str>, person_request: &str) -> Result<Outcome> {
    let named = records::named(store, space, person_request, RecordKind::Request).await?;
    let store = &named.store;
    let (place, key) = RequestPlace::named(store, named.space.as_deref(), &named.item).await?;
    let call = (Method::POST, place.path(&[&key, "withdraw"])?);
    request(place.session(), call, Some(&json!({})), None).await
}

async fn change(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    version: i64,
    (changes, rationale): (KnowledgeChanges, Option<String>),
) -> Result<Outcome> {
    let (space, key, _) = entry_named(store, supplied.as_deref(), &entry, REQUEST_GROUP).await?;
    let mut body = target("change", &key, version);
    let (fields, digest) = content::knowledge_fields(changes)?;
    for (field, value) in fields {
        body[field] = value;
    }
    if let Some(rationale) = rationale {
        body["rationale"] = json!(rationale);
    }
    submit(&space, &body, digest.as_deref()).await
}

async fn delete(
    store: &Store,
    (supplied, entry): (Option<String>, String),
    version: i64,
    rationale: Option<String>,
) -> Result<Outcome> {
    let (space, key, _) = entry_named(store, supplied.as_deref(), &entry, REQUEST_GROUP).await?;
    let mut body = target("delete", &key, version);
    if let Some(rationale) = rationale {
        body["rationale"] = json!(rationale);
    }
    submit(&space, &body, None).await
}

async fn revise(
    store: &Store,
    (supplied, person_request): (Option<String>, String),
    proposal_id: Option<&str>,
    (changes, rationale): (KnowledgeChanges, Option<String>),
    (edit, matches): (&GoalEditOptions, &clap::ArgMatches),
) -> Result<Outcome> {
    let named = records::named(
        store,
        supplied.as_deref(),
        &person_request,
        RecordKind::Request,
    )
    .await?;
    let store = &named.store;
    let (space, key) =
        Space::item(store, named.space.as_deref(), &named.item, REQUEST_GROUP).await?;
    let (mut fields, digest) = content::knowledge_fields(changes)?;
    if let Some(proposal_id) = proposal_id {
        fields.insert("proposal_id".into(), json!(proposal_id));
    }
    if let Some(mut edit) = goals::edit_body(&space, edit, matches).await? {
        goals::mark_proposal(&mut edit);
        fields.extend(edit.as_object().ok_or_else(invalid_response)?.clone());
    }
    if let Some(rationale) = rationale {
        fields.insert("rationale".into(), json!(rationale));
    }
    request(
        &space.session,
        (
            Method::POST,
            space.path(&[PERSON_REQUESTS, &key, "revisions"])?,
        ),
        Some(&Value::Object(fields)),
        digest.as_deref(),
    )
    .await
}

async fn revisions(
    store: &Store,
    (supplied, person_request): (Option<String>, String),
    proposal_id: &str,
    page: Page,
) -> Result<Outcome> {
    let named = records::named(
        store,
        supplied.as_deref(),
        &person_request,
        RecordKind::Request,
    )
    .await?;
    let store = &named.store;
    let (space, key) =
        Space::item(store, named.space.as_deref(), &named.item, REQUEST_GROUP).await?;
    let listing = Listing::builder()
        .path(space.path(&[PERSON_REQUESTS, &key, "revisions"])?)
        .command(format!(
            "request revisions {} --space {} --proposal-id {}",
            output::shell_word(&key),
            space.argument(),
            output::shell_word(proposal_id)
        ))
        .query(vec![("proposal_id", proposal_id.to_owned())])
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let body = read_page(&space.session, &page, &listing).await?;
    let items = body["items"].as_array().ok_or_else(invalid_response)?;
    let blocks = items.iter().map(revision_fields).collect::<Vec<_>>();
    let human = Revisions::builder().blocks(blocks).build();
    let mut outcome = Outcome::list(items.clone(), human);
    outcome.delivery = output::extract_delivery(&body);
    outcome.notice = output::extract_notice(&body);
    outcome.next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| next_page(&listing.command, cursor));
    Ok(outcome)
}

fn revision_fields(revision: &Value) -> Fields {
    let current = if revision["current"] == true {
        " (current)"
    } else {
        ""
    };
    let heading = format!("{}{current}", display_value(&revision["revision"]));
    let mut fields = vec![
        Field::SingleLine("Revision", heading),
        Field::SingleLine("Author", display_value(&revision["author"]["name"])),
    ];
    if !revision["agent"].is_null() {
        let agent = display_value(&revision["agent"]["name"]);
        fields.push(Field::SingleLine("Agent", agent));
    }
    fields.extend(
        [
            ("At", "at"),
            ("Remove", "remove"),
            ("Proposed rule", "rule"),
            ("Proposed path", "path"),
            ("Proposed name", "name"),
            ("Clear name", "clear_name"),
            ("Proposed summary", "summary"),
            ("Base version", "base_version"),
            ("Base path", "base_path"),
            ("Base name", "base_name"),
            ("Rationale", "rationale"),
        ]
        .into_iter()
        .filter(|(_, field)| !revision[*field].is_null())
        .map(|(label, field)| {
            let value = if field == "at" {
                display_time(&revision[field])
            } else {
                display_field(revision, field)
            };
            Field::SingleLine(label, value)
        }),
    );
    if !revision["content"].is_null() {
        let content = display_field(revision, "content");
        fields.push(Field::Multiline("Content", content));
    }
    Fields::builder().values(fields).build()
}

async fn create(
    store: &Store,
    supplied: Option<&str>,
    (path, name): (String, Option<String>),
    (summary, rationale): (String, Option<String>),
    source: ContentOptions,
) -> Result<Outcome> {
    let space = Space::required(store, supplied, REQUEST_GROUP).await?;
    let (text, digest) = content::read(source)?;
    let mut body = json!({
        "action": "create", "path":path, "name": name, "summary": summary,
        "content": text,
    });
    if let Some(rationale) = rationale {
        body["rationale"] = json!(rationale);
    }
    submit(&space, &body, digest.as_deref()).await
}

async fn list(
    store: &Store,
    supplied: &str,
    page: Page,
    (status, keyword): (Option<PersonRequestStatus>, Option<String>),
) -> Result<Outcome> {
    let space = Space::resolve(store, supplied, REQUEST_GROUP).await?;
    let query: Vec<_> = [
        ("status", status.map(|status| status.as_str().to_owned())),
        ("keyword", keyword),
    ]
    .into_iter()
    .filter_map(|(field, value)| value.map(|value| (field, value)))
    .collect();
    let mut command = format!("request list --space {}", space.argument());
    for (name, value) in &query {
        command.push_str(&format!(" --{name} {}", output::shell_word(value)));
    }
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[PERSON_REQUESTS])?)
            .command(command)
            .query(query)
            .columns(vec!["Key", "Status", "Waits on", "Ask", "Proposals"])
            .fields(vec!["key", "status", "waits_on", "ask", "proposals"])
            .display_field(person_request_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

async fn waiting_on_you(store: &Store, page: Page, mode: OutputMode) -> Result<Outcome> {
    let session = resolve_sign_in(store, REQUEST_GROUP).await?;
    let namespace = &session.sign_in.namespace;
    let listing = Listing::builder()
        .path(api_path(&[NAMESPACES, namespace, PERSON_REQUESTS])?)
        .command(format!(
            "request list --namespace {}",
            output::shell_word(&session.sign_in.slug)
        ))
        .columns(vec!["Key", "Space", "To do", "Ask", "Blocking", "Asked by"])
        .fields(vec!["key", "space", "verb", "ask", "blocking", "asker"])
        .display_field(waiting_field as fn(&Value, &str) -> String)
        .build();
    let body = read_page(&session, &page, &listing).await?;
    let head = &body["head"];
    let mut outcome = page_outcome(&listing, &body)?;
    if matches!(mode, OutputMode::Json) {
        if let Value::Array(items) = &mut outcome.body {
            items.push(json!({"head": head}));
        }
        return Ok(outcome);
    }
    let namespace = namespaces::read(&session).await?;
    let name = namespace["name"].as_str().ok_or_else(invalid_response)?;
    let total = head["total"].as_u64().ok_or_else(invalid_response)?;
    if total == 0 {
        let sentence = format!("Nothing is waiting on you in {name}.");
        return Ok(Outcome::sentence(outcome.body, sentence));
    }
    let oldest = wait_age(&body["server_time"], &head["oldest_asked_at"])?;
    let blocking = format!("{} blocking · oldest {oldest}", head["blocking"]);
    Ok(outcome
        .with_human_header(blocking)
        .with_human_header(verb_counts(head, total, name)))
}

async fn relayed(
    store: &Store,
    space: Option<&str>,
    agent: Option<String>,
    page: Page,
) -> Result<Outcome> {
    let (session, space_filter) = match space {
        Some(reference) => {
            let space = Space::resolve(store, reference, REQUEST_GROUP).await?;
            let reference = space.reference().to_owned();
            (space.session, Some(reference))
        }
        None => (resolve_sign_in(store, REQUEST_GROUP).await?, None),
    };
    let mut query = vec![("view", "relayed".to_owned())];
    query.extend(space_filter.iter().cloned().map(|value| ("space", value)));
    let narrowed_agent = agent.is_some();
    query.extend(agent.map(|value| ("agent", value)));
    let listing = Listing::builder()
        .path(api_path(&[
            NAMESPACES,
            &session.sign_in.namespace,
            PERSON_REQUESTS,
        ])?)
        .command("request list --relayed")
        .query(query)
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let body = read_page(&session, &page, &listing).await?;
    let namespace = namespaces::read(&session).await?;
    let name = namespace["name"].as_str().ok_or_else(invalid_response)?;
    let total = body["total"].as_u64().ok_or_else(invalid_response)?;
    let head = match total {
        0 => format!("Nothing was recorded in your name in {name}."),
        1 => format!("1 decision was recorded in your name in {name}"),
        _ => format!("{total} decisions were recorded in your name in {name}"),
    };
    let mut items = body["items"]
        .as_array()
        .ok_or_else(invalid_response)?
        .clone();
    let mut lines: Vec<_> = items.iter().map(relayed_line).collect();
    let next = body["next_cursor"]
        .as_str()
        .zip(items.first())
        .map(|(cursor, first)| {
            relayed_next_page(
                &session.sign_in.slug,
                first,
                cursor,
                (space_filter.as_deref(), narrowed_agent),
            )
        });
    if next.is_some() {
        lines.push(super::shown_of_total(None, items.len(), total));
    }
    items.push(json!({"head": {"total": total, "namespace": name, "text": head}}));
    lines.insert(0, head);
    let mut outcome = Outcome::list(items, output::PlainText(lines.join("\n")));
    outcome.next = next;
    outcome.delivery = output::extract_delivery(&body);
    outcome.notice = output::extract_notice(&body);
    Ok(outcome)
}

fn relayed_next_page(
    ns: &str,
    first: &Value,
    cursor: &str,
    (space, agent): (Option<&str>, bool),
) -> String {
    let mut args = vec![
        "request list --relayed --namespace".into(),
        output::shell_word(ns),
    ];
    if let Some(space) = space {
        args.extend([
            "--space".into(),
            output::shell_word(first["space"]["id"].as_str().unwrap_or(space)),
        ]);
    }
    if agent {
        args.extend([
            "--agent".into(),
            output::shell_word(&display_value(&first["relay"]["agent"]["id"])),
        ]);
    }
    next_page(&args.join(" "), cursor)
}

fn relayed_line(item: &Value) -> String {
    if let Some(say) = item["say"].as_str() {
        return say.to_owned();
    }
    let space = display_value(&item["space"]["name"]);
    let ask = match (
        item["asker"]["name"].as_str(),
        item["request_kind"].as_str(),
    ) {
        (Some(asker), Some(kind)) if !asker.is_empty() => {
            format!("{asker}'s {} in {space}", kind.replace('_', " "))
        }
        _ => space,
    };
    let quote = item["relay"]["quote"]
        .as_str()
        .filter(|quote| !quote.is_empty());
    let option = item["relay"]["mapped_option"]["label"].as_str();
    let outcome = item["outcome"]
        .as_str()
        .filter(|outcome| Some(*outcome) != quote && Some(*outcome) != option)
        .unwrap_or(match item["operation"].as_str() {
            Some("answer_request" | "answer_goal") => "Answered",
            _ => "",
        });
    let [key, title] = ["key", "title"].map(|field| display_field(&item["target"], field));
    let target = format!("{key} {title}");
    let mut parts = vec![
        display_value(&item["request"]["key"]),
        ask,
        target.trim().into(),
        outcome.to_owned(),
    ];
    if let Some(quote) = quote {
        parts.push(format!(
            "{} said “{quote}”",
            display_value(&item["relay"]["sponsor"]["name"])
        ));
    }
    if let Some(option) = option.filter(|option| Some(*option) != quote) {
        parts.push(format!(
            "{} read it as “{option}”",
            display_value(&item["relay"]["agent"]["name"])
        ));
    }
    parts.extend([
        display_field(item, "channel"),
        display_time(&item["decided_at"]),
    ]);
    if let Some(name) = item["not_me"]["voided_by"]["name"].as_str() {
        parts.push(format!("taken back by {name} (Not me)"));
    }
    parts.push(display_field(item, "not_me_command"));
    parts.retain(|part| !part.is_empty());
    parts.join(" · ")
}

fn verb_counts(head: &Value, total: u64, name: &str) -> String {
    let counts: Vec<_> = WAITING_VERBS
        .into_iter()
        .filter_map(|verb| {
            let count = head["by_verb"][verb].as_u64().filter(|count| *count > 0)?;
            Some(format!("{count} to {verb}"))
        })
        .collect();
    let waits = if total == 1 {
        "request waits"
    } else {
        "requests wait"
    };
    format!("{total} {waits} on you in {name}: {}", counts.join(" · "))
}

fn wait_age(now: &Value, asked_at: &Value) -> Result<String> {
    let time = |value: &Value| {
        value
            .as_str()
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .ok_or_else(invalid_response)
    };
    Ok(format_age(time(now)? - time(asked_at)?))
}

fn waiting_field(request: &Value, field: &str) -> String {
    match field {
        "asker" => display_value(&request["asker"]["name"]),
        "ask" => one_line(ask_text(request)),
        "blocking" if request["blocking"] == true => "yes".to_owned(),
        "blocking" => "no".to_owned(),
        "key" => request_label(request).unwrap_or_default().to_owned(),
        "space" => display_value(&request["space"]["slug"]),
        _ => display_field(request, field),
    }
}

fn person_request_field(request: &Value, field: &str) -> String {
    if field == "status"
        && let Some(status) = special_status(request)
    {
        return status;
    }
    match field {
        "outdated" if request["outdated"] == true => format!(
            "Needs redoing · the entry changed since (written for version {})",
            display_value(&request["base_version"])
        ),
        "waits_on" if request["status"] != "pending" => "Nobody".to_owned(),
        "waits_on" if request["waits_on"].is_null() => "Unassigned".to_owned(),
        "waits_on" => person_name(
            &request["waits_on"]["name"],
            request["waits_on"]["former"] == true,
        ),
        // Core records an agent's revision under its sponsor too.
        "revised_by" if request["reviser_agent_name"].is_string() => {
            display_value(&request["reviser_agent_name"])
        }
        "requested_by" => {
            // An agent's ask names its sponsor here.
            let asker = &request["asker"];
            let left = asker["former"] == true || asker["sponsor"]["former"] == true;
            person_name(&request[field], left)
        }
        "decided_by" => person_name(
            &request[field],
            request["resolution"]["by"]["former"] == true || request["decided_by_former"] == true,
        ),
        "ask" => one_line(ask_text(request)),
        "target" => format!(
            "{} {}",
            display_value(&request["target"]["key"]),
            display_value(&request["target"]["path"])
        ),
        "proposals" => listed_proposals(request)
            .map(proposal_summary)
            .collect::<Vec<_>>()
            .join(" · "),
        "rationale" => proposal_rationale(request),
        field if field.ends_with("_at") => display_time(&request[field]),
        field => display_field(request, field),
    }
}

fn special_status(request: &Value) -> Option<String> {
    if request["status"] == "withdrawn"
        && request["cause"] == "task_ended"
        && let Some(key) = request["task"]["key"].as_str()
    {
        return Some(format!("withdrawn: {key} ended"));
    }
    if request["status"] == "stale" {
        if request["target"]["kind"] == "goal" {
            return Some(
                match request["reason"].as_str().filter(|text| !text.is_empty()) {
                    Some(reason) => format!("stale: {reason}"),
                    None => "stale".into(),
                },
            );
        }
        if request.get("action").is_some() || request["kind"] == "proposal" {
            return Some("Entry was removed".into());
        }
    }
    None
}

fn ask_text(request: &Value) -> String {
    let words = &request["words"];
    let proposals = listed_proposals(request)
        .map(|proposal| {
            if proposal["erased"].is_object() {
                return erased_proposal(proposal);
            }
            format!(
                "{} {}",
                display_value(&proposal["action"]),
                display_value(&proposal["proposed_title"])
            )
        })
        .collect::<Vec<_>>();
    if !proposals.is_empty() {
        return proposals.join(", ");
    }
    [
        &words["question"],
        &words["action"],
        &words["headline"],
        &request["target"]["title"],
    ]
    .into_iter()
    .find_map(Value::as_str)
    .unwrap_or_default()
    .to_owned()
}

// A closed request has no change left, so its row keeps them all to say what it asked.
fn listed_proposals(request: &Value) -> impl Iterator<Item = &Value> {
    let proposals = request["proposals"].as_array().into_iter().flatten();
    let left = |proposal: &&Value| proposal["status"] == "pending";
    let any_left = proposals.clone().any(|proposal| left(&proposal));
    proposals.filter(move |proposal| !any_left || left(proposal))
}

fn decision_line(record: &Value, unapprovable: bool) -> String {
    record["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|decision| visible_decision(record, decision, unapprovable))
        .map(decision_label)
        .collect::<Vec<_>>()
        .join(", ")
}

fn visible_decision(record: &Value, decision: &Value, unapprovable: bool) -> bool {
    decision["operation"] != "approve_knowledge"
        || (record["outdated"] != true && !(unapprovable && decision["requires_step_up"] == true))
}

fn can_approve(request: &Value, proposal: &Value) -> bool {
    proposal["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|decision| {
            decision["operation"] == "approve_knowledge"
                && visible_decision(proposal, decision, request["say"].is_string())
        })
}

fn one_line(text: String) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

fn decision_label(decision: &Value) -> String {
    let label = decision["label"]
        .as_str()
        .or_else(|| decision["operation"].as_str())
        .unwrap_or_default();
    if decision["requires_step_up"] == true {
        let limit = decision["channel_limit"].as_str().unwrap_or("step_up_page");
        format!("{label} (requires step-up · {limit})")
    } else {
        label.to_owned()
    }
}

fn proposal_summary(proposal: &Value) -> String {
    let outdated = if proposal["outdated"] == true {
        " (needs redoing)"
    } else {
        ""
    };
    one_line(format!(
        "{} {} {} revision {} {} {}{outdated} {}",
        display_value(&proposal["id"]),
        display_value(&proposal["target"]["key"]),
        display_value(&proposal["target"]["path"]),
        display_value(&proposal["revision"]),
        display_value(&proposal["status"]),
        display_value(&proposal["action"]),
        display_value(&proposal["new_summary"])
    ))
}

fn proposal_rationale(proposal: &Value) -> String {
    proposal["rationale"]
        .as_str()
        .map(|rationale| {
            format!(
                "\"{rationale}\" — {}",
                display_value(&proposal["requester_agent_name"])
            )
        })
        .unwrap_or_default()
}

fn hand_off_person(person: &Value) -> String {
    if person.is_null() {
        "Unassigned".to_owned()
    } else {
        person_name(&person["name"], person["former"] == true)
    }
}

fn assignment_fields(request: &Value) -> Vec<Field> {
    let items = request["hand_offs"]
        .as_array()
        .filter(|list| !list.is_empty())
        .or_else(|| request["assignments"].as_array());
    items
        .into_iter()
        .flatten()
        .map(|entry| {
            let from = hand_off_person(&entry["from"]);
            let to = hand_off_person(&entry["to"]);
            let reason = if entry["reason"].is_string() {
                display_value(&entry["reason"])
            } else {
                display_value(&entry["cause"])
            };
            Field::SingleLine(
                "Assignment",
                format!("{from} -> {to}: {reason} at {}", display_time(&entry["at"])),
            )
        })
        .collect()
}

async fn submit(space: &Space, body: &Value, digest: Option<&str>) -> Result<Outcome> {
    request(
        &space.session,
        (Method::POST, space.path(&["knowledge", "propose"])?),
        Some(&json!({"proposals": [body]})),
        digest,
    )
    .await
}

fn target(action: &str, entry: &str, version: i64) -> Value {
    let field = if is_knowledge_key(entry) {
        "target_key"
    } else {
        "target_path"
    };
    json!({"action": action, (field): entry, "version":version})
}

pub(super) async fn hand_off_browser_approval(
    session: &Session,
    waiting_body: Value,
    no_wait: bool,
) -> Result<Outcome> {
    let key = waiting_body["key"].as_str().ok_or_else(invalid_response)?;
    let agent = waiting_body["agent"]
        .as_str()
        .ok_or_else(invalid_response)?;
    let space = waiting_body["space"]
        .as_str()
        .ok_or_else(invalid_response)?;
    let destination = waiting_body[DESTINATION]
        .as_str()
        .ok_or_else(invalid_response)?;
    let line = format!(
        "{key} lets {agent} work in {space}; a lead confirms in the browser. Open: {destination}"
    );
    wait_in_browser(session, waiting_body, (line, Watched::Join), no_wait).await
}

/// Sends the person to the step-up page a change's approval waits for.
pub(super) async fn hand_off_step_up(
    session: &Session,
    waiting_body: Value,
    proposal: Uuid,
    (no_wait, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let line = waiting_body["detail"]
        .as_str()
        .ok_or_else(invalid_response)?
        .to_owned();
    let watched = Watched::Proposal(proposal);
    let removed = waiting_body.get("removed").cloned();
    if matches!(mode, OutputMode::Human) {
        output::write_removed_hints(&waiting_body)?;
    }
    let mut outcome = wait_in_browser(session, waiting_body, (line, watched), no_wait).await?;
    if matches!(mode, OutputMode::Json)
        && let Some(removed) = removed
    {
        outcome.body["removed"] = removed;
    }
    Ok(outcome)
}

pub(super) async fn hand_off_goal_step_up(
    session: &Session,
    body: Value,
    no_wait: bool,
) -> Result<Outcome> {
    let line = body["detail"]
        .as_str()
        .ok_or_else(invalid_response)?
        .to_owned();
    wait_in_browser(session, body, (line, Watched::Goal), no_wait).await
}

async fn wait_in_browser(
    session: &Session,
    waiting_body: Value,
    (line, watched): (String, Watched),
    no_wait: bool,
) -> Result<Outcome> {
    let destination = waiting_body[DESTINATION]
        .as_str()
        .ok_or_else(invalid_response)?
        .to_owned();
    on_bases(&session.sign_in.bases, &destination)?;
    let request_id = waiting_body["request_id"]
        .as_str()
        .ok_or_else(invalid_response)?;
    let path = api_path(&[
        "namespaces",
        &session.sign_in.namespace,
        PERSON_REQUESTS,
        request_id,
    ])?;
    output::hint(&line)?;
    if no_wait {
        return Ok(Outcome::sentence(waiting_body, String::new()));
    }
    poll_browser_approval(session, waiting_body, destination, (&path, watched)).await
}

/// What a browser hand-off waits for.
#[derive(Clone, Copy, Debug)]
enum Watched {
    Goal,
    Join,
    /// One change: its request stays open while another change in it is pending.
    Proposal(Uuid),
    Request,
}

const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(1);

enum ApprovalPoll {
    Done(Box<Outcome>),
    NoBrowser,
    Pending(Option<Duration>),
}

async fn poll_browser_approval(
    session: &Session,
    waiting_body: Value,
    destination: String,
    target: (&str, Watched),
) -> Result<Outcome> {
    let http = Http::for_session(session)?;
    let mut browser = Some(launch_browser(destination));
    let mut interval = poll_interval(&waiting_body, DEFAULT_POLL_INTERVAL);
    loop {
        match next_approval_poll(&http, session, target, interval, &mut browser).await? {
            ApprovalPoll::Pending(next_interval) => {
                if let Some(next_interval) = next_interval {
                    interval = next_interval;
                }
            }
            ApprovalPoll::NoBrowser => return Ok(Outcome::sentence(waiting_body, String::new())),
            ApprovalPoll::Done(outcome) => return Ok(*outcome),
        }
    }
}

async fn next_approval_poll(
    http: &Http,
    session: &Session,
    target: (&str, Watched),
    interval: Duration,
    browser: &mut Option<oneshot::Receiver<bool>>,
) -> Result<ApprovalPoll> {
    let poll = poll_approval_status(http, session, target, interval);
    tokio::pin!(poll);
    match browser {
        Some(receiver) => tokio::select! {
            _ = ctrl_c() => Err(Failure::local(CLI_CANCELLED, "Approval cancelled.")),
            opened = receiver => {
                *browser = None;
                if opened == Ok(true) {
                    Ok(ApprovalPoll::Pending(None))
                } else {
                    Ok(ApprovalPoll::NoBrowser)
                }
            }
            result = &mut poll => result,
        },
        None => tokio::select! {
            _ = ctrl_c() => Err(Failure::local(CLI_CANCELLED, "Approval cancelled.")),
            result = &mut poll => result,
        },
    }
}

async fn poll_approval_status(
    http: &Http,
    session: &Session,
    (path, watched): (&str, Watched),
    interval: Duration,
) -> Result<ApprovalPoll> {
    sleep(interval).await;
    let body = http.authorized(session, Method::GET, path, None).await?;
    let next_interval = poll_interval(&body, DEFAULT_POLL_INTERVAL);
    let result = match watched {
        Watched::Join => join_poll(body),
        Watched::Goal => goal_poll(body),
        Watched::Proposal(proposal) => change_poll(body, proposal),
        Watched::Request => request_poll(body),
    }?;
    Ok(match result {
        ApprovalPoll::Pending(_) => ApprovalPoll::Pending(Some(next_interval)),
        other => other,
    })
}

fn request_poll(body: Value) -> Result<ApprovalPoll> {
    match body["status"].as_str() {
        Some("pending") => Ok(ApprovalPoll::Pending(None)),
        Some("resolved") => {
            let text = receipt_line(&body, "approve");
            Ok(ApprovalPoll::Done(Box::new(Outcome::sentence(body, text))))
        }
        Some("stale") => Err(Failure::local(
            REQUEST_ALREADY_STALE,
            "This request is already stale.",
        )),
        Some("withdrawn") => Err(withdrawn_while_waiting()),
        _ => Err(invalid_response()),
    }
}

fn goal_poll(body: Value) -> Result<ApprovalPoll> {
    match body["status"].as_str() {
        Some("pending") => Ok(ApprovalPoll::Pending(None)),
        Some("resolved") => {
            let text = receipt_line(&body, "confirm");
            Ok(ApprovalPoll::Done(Box::new(Outcome::sentence(body, text))))
        }
        Some("stale") => Err(Failure::local(
            REQUEST_ALREADY_STALE,
            "This request is already stale.",
        )),
        Some("withdrawn") => Err(withdrawn_while_waiting()),
        _ => Err(invalid_response()),
    }
}

fn join_poll(body: Value) -> Result<ApprovalPoll> {
    match body["status"].as_str() {
        Some("pending") => Ok(ApprovalPoll::Pending(None)),
        Some("resolved") => {
            let text = receipt_line(&body, "approve");
            Ok(ApprovalPoll::Done(Box::new(Outcome::sentence(body, text))))
        }
        Some("withdrawn") => Err(withdrawn_while_waiting()),
        _ => Err(Failure::local(
            AGENT_NOT_WAITING,
            "This agent is no longer waiting for an OK.",
        )),
    }
}

fn change_poll(body: Value, proposal: Uuid) -> Result<ApprovalPoll> {
    let id = proposal.to_string();
    let change = body["proposals"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|change| change["id"] == id.as_str())
        .ok_or_else(invalid_response)?;
    match (change["status"].as_str(), body["status"].as_str()) {
        (Some("approved" | "dismissed" | "rejected"), _) => {
            let text = change_receipt(&body, change);
            Ok(ApprovalPoll::Done(Box::new(Outcome::sentence(body, text))))
        }
        (Some("withdrawn"), _) | (_, Some("withdrawn")) => Err(withdrawn_while_waiting()),
        (Some("stale"), _) | (_, Some("stale")) => Err(Failure::local(
            REQUEST_ALREADY_STALE,
            "This request is already stale.",
        )),
        (Some("pending"), _) => Ok(ApprovalPoll::Pending(None)),
        _ => Err(invalid_response()),
    }
}

fn withdrawn_while_waiting() -> Failure {
    Failure::local(
        REQUEST_ALREADY_WITHDRAWN,
        "This request was already withdrawn.",
    )
}

async fn approve(
    store: &Store,
    (supplied, key): (Option<String>, String),
    review: (Option<&str>, Option<&str>),
    (no_wait, mode, changes): (bool, OutputMode, KnowledgeApprovalChanges),
    (edit, matches): (&GoalEditOptions, &clap::ArgMatches),
) -> Result<Outcome> {
    let named = records::named(store, supplied.as_deref(), &key, RecordKind::Request).await?;
    let store = &named.store;
    let (place, key, current) = placed(store, named.space.as_deref(), &named.item).await?;
    let current = match current {
        Some(current) => current,
        None => place.read(&key).await?,
    };
    if edit != &GoalEditOptions::default()
        && !(current["target"]["kind"] == "goal" && current["kind"] == "proposal")
    {
        return Err(Failure::Usage(
            "Goal edit flags apply only to goal proposals.".into(),
        ));
    }
    if changes.has_edits() {
        return approve_with_edits((&place, &key), current, review, changes, (no_wait, mode)).await;
    }
    if current["target"]["kind"] == "goal" && current["kind"] == "proposal" {
        let goal = current["target"]["id"]
            .as_str()
            .ok_or_else(|| Failure::local(CLI_USAGE, "The request names no goal."))?;
        let RequestPlace::Space(space) = place else {
            return Err(Failure::local(CLI_USAGE, "The goal has no space."));
        };
        if review.1.is_some() {
            return Err(Failure::Usage(
                "--hash applies to a single Knowledge proposal.".into(),
            ));
        }
        return goals::decide_proposal(
            (&space, goal),
            (current["id"].as_str(), review.0),
            ("approve", current["target"]["version"].as_i64(), None, None),
            (
                goals::edit_body(&space, edit, matches).await?,
                (mode, no_wait),
            ),
        )
        .await;
    }
    if let Some(preview) =
        verify_proposal_read(place.session(), &current, &key, review, ("approve", mode)).await?
    {
        return Ok(preview);
    }
    if is_agent_join(&current) {
        return approve_agent_join(place.session(), current, no_wait).await;
    }
    let step_up_page_only = is_step_up_page_only(&current);
    let (target, body) =
        send_decision(store, (&place, &key), "approve", json!({}), Some(current)).await?;
    approval_outcome(
        place.session(),
        target,
        body,
        (no_wait, mode, step_up_page_only),
    )
    .await
}

fn is_step_up_page_only(current: &Value) -> bool {
    current["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|decision| {
            decision["operation"] == "approve_request"
                && decision["channel_limit"] == "step_up_page"
        })
}

async fn approve_with_edits(
    (place, key): (&RequestPlace, &str),
    current: Value,
    review: (Option<&str>, Option<&str>),
    changes: KnowledgeApprovalChanges,
    wait: (bool, OutputMode),
) -> Result<Outcome> {
    let session = place.session();
    let store = &session.store;
    let (request, proposal) = editable_review(&current, review)?;
    let possible_retry = WriteKey::saved_target(store, &session.sign_in)
        .await?
        .is_some();
    if !possible_retry
        && let Some(preview) =
            verify_proposal_read(session, &current, key, review, ("approve", wait.1)).await?
    {
        return Ok(preview);
    }
    let (input, file_digest) = content::approval_edit(changes)?;
    // A read after a lost reply sees the new revision. Identify the write by its original command
    // and file contents, scoped to the resolved request and proposal IDs.
    let digest = format!(
        "{request}:{}:{}",
        proposal.id,
        file_digest.unwrap_or_default()
    );
    let saved = WriteKey::saved_with_target(store, &session.sign_in, Some(&digest)).await?;
    let (write, target) = match saved {
        Some(bound) => bound,
        None => {
            if possible_retry
                && let Some(preview) =
                    verify_proposal_read(session, &current, key, review, ("approve", wait.1))
                        .await?
            {
                return Ok(preview);
            }
            let target = decision_target(&current, "approve")?;
            let write = WriteKey::begin(store, &session.sign_in, Some(&digest)).await?;
            let target = write.bind_target(store, target).await?;
            (write, target)
        }
    };
    let result = post_decision(place, &target, "approve", &input, &write).await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    let body = decision_result(place, key, result).await?;
    approval_outcome(session, target, body, (wait.0, wait.1, false)).await
}

fn editable_review(
    current: &Value,
    (version, hash): (Option<&str>, Option<&str>),
) -> Result<(Uuid, ReviewedProposal)> {
    if current["kind"] != "proposal"
        || !single_proposal(current)
            .is_some_and(|child| matches!(child["action"].as_str(), Some("create" | "change")))
    {
        return Err(Failure::Usage(
            "Edits apply to a single Knowledge creation or change proposal.".into(),
        ));
    }
    if version.is_none() && hash.is_none() {
        return Err(Failure::Usage(
            "Approving with edits requires --version or --hash from the proposal you reviewed."
                .into(),
        ));
    }
    proposal_review(current).ok_or_else(invalid_response)
}

async fn approval_outcome(
    session: &Session,
    target: WriteTarget,
    body: Value,
    (no_wait, mode, step_up_page_only): (bool, OutputMode, bool),
) -> Result<Outcome> {
    if let Some(receipt) = Outcome::recovered_decision(&body) {
        return Ok(receipt);
    }
    // A plain Approval waits with a destination too, and must open nothing.
    if matches!(target.kind, WriteTargetKind::Proposal) && body[DESTINATION].is_string() {
        return hand_off_step_up(session, body, target.id, (no_wait, mode)).await;
    }
    if step_up_page_only && body["outcome"] == "waiting" && body[DESTINATION].is_string() {
        let line = body["detail"]
            .as_str()
            .ok_or_else(invalid_response)?
            .to_owned();
        return wait_in_browser(session, body, (line, Watched::Request), no_wait).await;
    }
    let text = receipt_line(&body, "approve");
    Ok(Outcome::sentence(body, text))
}

pub(super) async fn verify_proposal_read(
    session: &Session,
    current: &Value,
    key: &str,
    (version, hash): (Option<&str>, Option<&str>),
    (action, mode): (&str, OutputMode),
) -> Result<Option<Outcome>> {
    if goal_proposal_review(current).is_some() {
        return verify_goal_proposal_read(session, current, version, (action, mode)).await;
    }
    let Some(child) = single_proposal(current) else {
        if version.is_some() || hash.is_some() {
            return Err(Failure::Usage(
                "--version and --hash apply to a single Knowledge proposal.".into(),
            ));
        }
        return Ok(None);
    };
    if action == "decline"
        && (session.store.agent.is_some()
            || current["status"] != "pending"
            || child["status"] != "pending")
    {
        return Ok(None);
    }
    let (request, proposal) = proposal_review(current).ok_or_else(invalid_response)?;
    let seen = session
        .store
        .with_state(session.sign_in.id, StateAccess::ReadOnly, |state| {
            Ok((
                false,
                state.and_then(|state| state.reviewed_proposals.get(&request).cloned()),
            ))
        })?;
    let mark = proposal.mark(request);
    let seen_here = seen.as_ref() == Some(&proposal);
    if match (version, hash) {
        (Some(version), _) => version == mark,
        (_, Some(hash)) => hash == proposal.hash && (seen_here || Uuid::parse_str(key).is_ok()),
        _ => seen_here,
    } {
        return Ok(None);
    }
    if action == "approve" && !can_approve(current, child) {
        return unavailable_proposal_approval(current, child).map(Some);
    }
    let detail = if hash == Some(proposal.hash.as_str()) && !seen_here {
        "Review this request first, or use its ID or --version with request approve."
    } else if version.is_some() || hash.is_some() || seen.is_some() {
        "This proposal changed since you read it. Review the current proposal, then run approve again."
    } else {
        "Review this proposal, then run approve again."
    }
    .replace("run approve again", &format!("run {action} again"));
    let mut preview = current.clone();
    preview[APPROVAL_VERSION] = json!(mark);
    if matches!(mode, OutputMode::Human) {
        output::success(mode, request_outcome(preview.clone()))?;
    }
    output::failure(
        mode,
        &Failure::local(CLI_USAGE, &detail).local_with_preview(preview),
    )?;
    // The refusal has reached the caller, so a save failure can't replace it.
    let _ = session.remember_proposal(request, proposal).await;
    Ok(Some(Outcome::streamed_with_code(USAGE_EXIT)))
}

async fn verify_goal_proposal_read(
    session: &Session,
    current: &Value,
    mark: Option<&str>,
    (action, mode): (&str, OutputMode),
) -> Result<Option<Outcome>> {
    if session.store.agent.is_some() || current["status"] != "pending" {
        return Ok(None);
    }
    let (request, version) = goal_proposal_review(current).ok_or_else(invalid_response)?;
    let seen = session
        .store
        .with_state(session.sign_in.id, StateAccess::ReadOnly, |state| {
            Ok((
                false,
                state.and_then(|s| s.reviewed_goal_proposals.get(&request).copied()),
            ))
        })?;
    if mark.map_or(seen == Some(version), |mark| {
        mark == goal_approval_mark(request, version)
    }) {
        return Ok(None);
    }
    let detail = if mark.is_some() || seen.is_some() {
        format!(
            "This proposal changed since you read it. Review the current proposal, then run {action} again."
        )
    } else {
        format!("Review this proposal, then run {action} again.")
    };
    let mut preview = current.clone();
    if current["decisions"]
        .as_array()
        .is_some_and(|decisions| decisions.iter().any(|d| d["operation"] == "approve_goal"))
    {
        preview[APPROVAL_VERSION] = json!(goal_approval_mark(request, version));
    }
    if matches!(mode, OutputMode::Human) {
        output::success(mode, request_outcome(preview.clone()))?;
    }
    output::failure(
        mode,
        &Failure::local(CLI_USAGE, &detail).local_with_preview(preview),
    )?;
    let _ = session.remember_goal_proposal(request, version).await;
    Ok(Some(Outcome::streamed_with_code(USAGE_EXIT)))
}

fn unavailable_proposal_approval(current: &Value, child: &Value) -> Result<Outcome> {
    if child["outdated"] == true {
        return Err(outdated_guidance(Failure::local(
            "knowledge.proposal_out_of_date",
            "The entry changed since this proposal was written.",
        )));
    }
    let (code, detail) = match child["status"].as_str() {
        Some("withdrawn") => (REQUEST_ALREADY_WITHDRAWN, "This request was withdrawn."),
        Some("stale") => (
            "knowledge.proposal_stale",
            "This proposal is already stale.",
        ),
        Some("pending") => {
            if let Some(detail) = current["say"].as_str() {
                return Ok(Outcome::sentence(
                    json!({
                        "outcome": OUTCOME_WAITING,
                        "request_id": current["id"],
                        "waiting_on": current["waits_on"]["name"],
                        "detail": detail,
                    }),
                    detail,
                ));
            }
            (
                "access.role_not_allowed",
                "You can't approve this Knowledge proposal.",
            )
        }
        _ => (REQUEST_ALREADY_DECIDED, "This proposal is already decided."),
    };
    Err(Failure::local(code, detail))
}

fn is_agent_join(current: &Value) -> bool {
    current["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|decision| decision["operation"] == "ok_agent")
        || current["agent_join"].is_object()
        || matches!(
            current["resolution"]["decision"].as_str(),
            Some("ok_agent" | "decline_agent")
        )
}

async fn approve_agent_join(session: &Session, current: Value, no_wait: bool) -> Result<Outcome> {
    let request_id = current["id"]
        .as_str()
        .ok_or_else(invalid_response)?
        .to_owned();
    if current["status"] != "pending" {
        return closed_agent_join_outcome(current);
    }
    let (agent, space_id) = agent_join_target(&current)?;
    let response = super::agents::post_ok(session, agent, Some(space_id)).await?;
    if response["outcome"].as_str() == Some(OUTCOME_WAITING)
        && response["request_id"].as_str() == Some(request_id.as_str())
    {
        return hand_off_browser_approval(session, response, no_wait).await;
    }
    let path = api_path(&[
        "namespaces",
        &session.sign_in.namespace,
        PERSON_REQUESTS,
        &request_id,
    ])?;
    let latest = Http::for_session(session)?
        .authorized(session, Method::GET, &path, None)
        .await?;
    if latest["status"] != "pending" {
        return closed_agent_join_outcome(latest);
    }
    Err(Failure::local(
        AGENT_NOT_WAITING,
        "This agent is no longer waiting for an OK.",
    ))
}

fn closed_agent_join_outcome(current: Value) -> Result<Outcome> {
    let label = request_label(&current).unwrap_or("the request");
    match current["status"].as_str() {
        Some("withdrawn") => {
            let detail = match current["cause"].as_str() {
                Some(cause) => format!(
                    "Nothing was recorded. {label} was withdrawn: {}.",
                    cause.replace('_', " ")
                ),
                None => format!("Nothing was recorded. {label} was already withdrawn."),
            };
            Err(Failure::local(REQUEST_ALREADY_WITHDRAWN, detail))
        }
        Some("stale") => Err(Failure::local(
            REQUEST_ALREADY_STALE,
            format!("Nothing was recorded. {label} is already stale."),
        )),
        Some("resolved") => {
            if current["resolution"]["decision"].as_str() == Some("ok_agent")
                || (current["resolution"].is_null()
                    && current["agent_join"]["state"].as_str() == Some("active"))
            {
                let text = receipt_line(&current, "approve");
                Ok(Outcome::sentence(current, text))
            } else {
                Err(Failure::local(
                    REQUEST_ALREADY_DECIDED,
                    already_decided_detail(&current),
                ))
            }
        }
        _ => Err(Failure::local(
            AGENT_NOT_WAITING,
            "This agent is no longer waiting for an OK.",
        )),
    }
}

fn already_decided_detail(current: &Value) -> String {
    let label = request_label(current).unwrap_or("the request");
    let resolution = &current["resolution"];
    let verb = match resolution["decision"].as_str() {
        Some("ok_agent" | "approve_request") => "approved",
        Some("answer_request") => "answered",
        _ => "declined",
    };
    if let (Some(by), Some(channel), Some(at), Some(outcome)) = (
        resolution["by"]["name"].as_str(),
        resolution["channel"].as_str(),
        resolution["resolved_at"].as_str().and_then(utc_clock),
        resolution["outcome"].as_str(),
    ) {
        format!(
            "Nothing new was recorded. {label} was already {verb} by {by} {channel} at {at}: '{outcome}'."
        )
    } else {
        format!("Nothing new was recorded. {label} was already {verb}.")
    }
}

fn agent_join_target(current: &Value) -> Result<(&str, &str)> {
    if let Some((agent, space)) = current["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|decision| {
            let agent = decision["bound"]["agent"].as_str()?;
            let space = decision["bound"]["space"].as_str()?;
            Some((agent, space))
        })
    {
        return Ok((agent, space));
    }
    let agent = current["agent_join"]["agent_id"]
        .as_str()
        .ok_or_else(invalid_response)?;
    let space = current["agent_join"]["space_id"]
        .as_str()
        .ok_or_else(invalid_response)?;
    Ok((agent, space))
}

fn decline_input(
    reason: Option<String>,
    duplicate_of: Option<String>,
    text: Option<String>,
) -> Value {
    let mut body = json!({});
    for (field, value) in [
        ("reason", reason),
        ("duplicate_of", duplicate_of),
        ("text", text),
    ] {
        if let Some(value) = value {
            body[field] = json!(value);
        }
    }
    body
}

async fn decide_request(
    store: &Store,
    (place, key): (&RequestPlace, &str),
    action: &str,
    input: Value,
    prefetched: Option<Value>,
) -> Result<Outcome> {
    let (_, body) = send_decision(store, (place, key), action, input, prefetched).await?;
    if let Some(receipt) = Outcome::recovered_decision(&body) {
        return Ok(receipt);
    }
    let text = receipt_line(&body, action);
    Ok(Outcome::sentence(body, text))
}

async fn send_decision(
    store: &Store,
    (place, key): (&RequestPlace, &str),
    action: &str,
    input: Value,
    prefetched: Option<Value>,
) -> Result<(WriteTarget, Value)> {
    let digest = prefetched
        .as_ref()
        .filter(|_| action == "approve")
        .and_then(proposal_review)
        .map(|(request, proposal)| proposal.fingerprint(request));
    let write = WriteKey::begin(store, &place.session().sign_in, digest.as_deref()).await?;
    let result = async {
        let target = match write.target(store).await? {
            Some(target) => target,
            None => {
                let current = match prefetched {
                    Some(current) => current,
                    None => place.read(key).await?,
                };
                write
                    .bind_target(store, decision_target(&current, action)?)
                    .await?
            }
        };
        let answer = post_decision(place, &target, action, &input, &write).await?;
        Ok::<_, Failure>((target, answer))
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    decision_result(place, key, result).await
}

async fn decision_result<T>(place: &RequestPlace, key: &str, result: Result<T>) -> Result<T> {
    match result.map_err(outdated_guidance) {
        Err(error) if error.body()["code"] == CLI_DECISION_REFUSED => {
            let Ok(current) = place.read(key).await else {
                return Err(error);
            };
            Err(error.context(&format!(
                "{} is {}.",
                request_label(&current).unwrap_or(key),
                person_request_field(&current, "status")
            )))
        }
        result => result,
    }
}

async fn post_decision(
    place: &RequestPlace,
    target: &WriteTarget,
    action: &str,
    input: &Value,
    write: &WriteKey,
) -> Result<Value> {
    let (path, body) = decision_call(place, target, action, input)?;
    Http::for_session(place.session())?
        .keyed_decision(place.session(), &path, &body, write)
        .await
}

fn decision_target(current: &Value, action: &str) -> Result<WriteTarget> {
    if action != "answer"
        && current["kind"] == "proposal"
        && let Some(proposals) = current["proposals"].as_array()
        && let [proposal] = proposals.as_slice()
    {
        let id = proposal["id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(invalid_response)?;
        let hash = proposal["hash"]
            .as_str()
            .filter(|hash| !hash.is_empty())
            .ok_or_else(invalid_response)?;
        return Ok(WriteTarget::builder()
            .id(id)
            .hash(Some(hash.to_owned()))
            .kind(WriteTargetKind::Proposal)
            .build());
    }
    let id = current["id"]
        .as_str()
        .or_else(|| current["address"].as_str()?.rsplit(['/', '=']).next())
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    let operation = format!("{action}_request");
    let version = current["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|decision| decision["operation"] == operation)
        .and_then(|decision| decision["bound"]["version"].as_i64())
        .filter(|version| *version > 0);
    let hold = &current["hold"];
    let held = (hold["kind"] == "pick" && hold["state"] == "held")
        .then(|| hold["id"].as_str().map(str::to_owned))
        .flatten();
    Ok(WriteTarget::builder()
        .id(id)
        .version(version)
        .held(held)
        .build())
}

async fn answer(
    store: &Store,
    (supplied, key): (Option<String>, String),
    (text, option): (Option<String>, Option<String>),
) -> Result<Outcome> {
    let named = records::named(store, supplied.as_deref(), &key, RecordKind::Request).await?;
    let store = &named.store;
    let (place, key, current) = placed(store, named.space.as_deref(), &named.item).await?;
    let current = match current {
        Some(current) => current,
        None => place.read(&key).await?,
    };
    if current["kind"] == "blocked_goal" && current["target"]["kind"] == "goal" {
        let RequestPlace::Space(space) = &place else {
            return Err(invalid_response());
        };
        let goal = current["target"]["id"]
            .as_str()
            .ok_or_else(invalid_response)?;
        let answer = text
            .as_deref()
            .ok_or_else(|| Failure::local(CLI_USAGE, "Give the answer with --text."))?;
        return goals::block_action(
            (space, goal),
            "answer",
            json!({"request":current["id"],"answer":answer}),
        )
        .await;
    }
    let input = match text {
        Some(text) => json!({"text":text}),
        None => json!({"option":option}),
    };
    decide_request(store, (&place, &key), "answer", input, Some(current)).await
}

fn decision_call(
    place: &RequestPlace,
    target: &WriteTarget,
    action: &str,
    input: &Value,
) -> Result<(String, Value)> {
    let id = target.id.to_string();
    let mut body = input.clone();
    let path = match target.kind {
        WriteTargetKind::Proposal => {
            body["hash"] = json!(target.hash);
            if action == "decline"
                && let Some(reason) = body.get("reason").and_then(Value::as_str)
            {
                DeclineReason::from_str(reason, false).map_err(Failure::Usage)?;
            }
            let RequestPlace::Space(space) = place else {
                return Err(invalid_response());
            };
            space.path(&["knowledge", "proposals", &id, action])?
        }
        WriteTargetKind::Default => {
            if action == "decline"
                && (body.get("duplicate_of").is_some() || body.get("text").is_some())
            {
                return Err(Failure::Usage(
                    "--duplicate-of and --text apply to Knowledge proposals.".into(),
                ));
            }
            if let Some(version) = target.version {
                body["version"] = json!(version);
            }
            if let Some(held) = &target.held {
                body["held"] = json!(held);
            }
            place.path(&[&id, action])?
        }
        WriteTargetKind::TaskVerdict => return Err(invalid_response()),
    };
    Ok((path, body))
}

/// A request's key, or its short link when it has none: either one names it to a command.
fn request_label(request: &Value) -> Option<&str> {
    request["key"]
        .as_str()
        .or_else(|| request["short_link"].as_str())
}

pub(super) fn goal_approval_subject(request: &Value) -> String {
    let key = display_value(&request["target"]["key"]);
    let kind = if !request["words"]["proposals"][0]["base_version"].is_number() {
        "new goal"
    } else if request["words"]["proposals"][0]["goal"].is_object()
        || (request["status"] == "resolved" && request["resolution"]["drops_goal"] != true)
    {
        "change of"
    } else {
        "drop of"
    };
    format!("{kind} {key}")
}

fn knowledge_approval_subject(proposal: &Value) -> String {
    format!(
        "Knowledge {} revision {}",
        display_value(&proposal["target"]["key"]),
        display_value(&proposal["revision"])
    )
}

fn approval_receipt_subject(body: &Value) -> Option<String> {
    if let Some((_, version)) = goal_proposal_review(body) {
        return Some(format!(
            "{} at version {version}",
            goal_approval_subject(body)
        ));
    }
    single_proposal(body).map(knowledge_approval_subject)
}

fn receipt_verb(body: &Value, action: &str) -> &'static str {
    match body["resolution"]["decision"].as_str() {
        Some("approve_goal" | "ok_agent") => "approved",
        Some("confirm_goal") => "confirmed",
        Some("not_yet_goal") => "answered not yet",
        Some("decline_goal")
            if body["asker"]["kind"] == "person"
                || body["resolution"]["outcome"] == "Dismissed" =>
        {
            "dismissed"
        }
        Some("decline_agent" | "decline_goal") => "declined",
        Some("decline_request") if body["kind"] == "question" => "dismissed",
        Some("decline_request") => "declined",
        _ => match action {
            "answer" => "answered",
            "approve" => "approved",
            _ => "declined",
        },
    }
}

fn receipt_line(body: &Value, action: &str) -> String {
    if let Some(say) = output::notice_say(body) {
        return say.to_owned();
    }
    let verb = receipt_verb(body, action);
    let named = request_label(body).or_else(|| body["id"].as_str());
    let mut line = format!("{} {verb}", named.unwrap_or("the request"));
    if verb == "approved"
        && let Some(subject) = approval_receipt_subject(body)
    {
        line.push_str(&format!(" · {subject}"));
    }
    let resolution = &body["resolution"];
    let (by, at, channel, reason) = if resolution.is_object() {
        (
            resolution["by"]["name"].as_str(),
            resolution["resolved_at"].as_str(),
            resolution["channel"].as_str(),
            resolution["outcome"]
                .as_str()
                .filter(|text| action == "answer" || (*text != "Declined" && *text != "Dismissed")),
        )
    } else {
        (
            body["decided_by"].as_str(),
            body["decided_at"].as_str(),
            None,
            body["proposals"][0]["reject_reason"].as_str(),
        )
    };
    if let (Some(by), Some(at)) = (by, at.and_then(utc_clock)) {
        line.push_str(&format!(" by {by}"));
        if let Some(channel) = channel.filter(|text| !text.is_empty()) {
            append_channel(&mut line, channel);
        }
        line.push_str(&format!(" · {at}"));
    }
    if (matches!(action, "answer" | "decline")
        || matches!(
            resolution["decision"].as_str(),
            Some("not_yet_goal" | "decline_goal" | "decline_request")
        ))
        && let Some(reason) = reason.filter(|text| !text.is_empty())
    {
        line.push_str(&format!(": {reason}"));
    }
    line
}

/// One change's receipt, even while its request stays open.
fn change_receipt(body: &Value, change: &Value) -> String {
    let verb = match change["status"].as_str() {
        Some("approved") => "approved",
        Some("dismissed") => "dismissed",
        _ => "declined",
    };
    let named = request_label(body).or_else(|| body["id"].as_str());
    let mut line = format!("{} {verb}", named.unwrap_or("the request"));
    if verb == "approved" {
        line.push_str(&format!(" · {}", knowledge_approval_subject(change)));
    }
    if let (Some(by), Some(at)) = (change["decided_by"].as_str(), change["decided_at"].as_str())
        && let Some(time) = utc_clock(at)
    {
        line.push_str(&format!(" by {by}"));
        // API times have one fixed width, so their text order is their time order.
        let decided_since = body["proposals"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|other| other["decided_at"].as_str().is_some_and(|other| other > at));
        let channel = change["relayed"]["channel"]
            .as_str()
            .or_else(|| change["channel"].as_str())
            .or_else(|| {
                (!decided_since)
                    .then(|| body["resolution"]["channel"].as_str())
                    .flatten()
            });
        if let Some(channel) = channel.filter(|channel| !channel.is_empty()) {
            append_channel(&mut line, channel);
        }
        line.push_str(&format!(" · {time}"));
    }
    if let Some(reason) = change["reject_reason"].as_str() {
        line.push_str(&format!(": {reason}"));
    }
    line
}

fn append_channel(line: &mut String, channel: &str) {
    let separator = if channel.starts_with(STEP_UP_CHANNEL) {
        " "
    } else {
        " · "
    };
    line.push_str(&format!("{separator}{channel}"));
}

fn utc_clock(timestamp: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(|at| at.with_timezone(&Utc).format("%-I:%M %p UTC").to_string())
}

fn proposal_fields(words: &Value, proposal: &Value, unapprovable: bool) -> Vec<Field> {
    if proposal["erased"].is_object() {
        return erased_proposal_fields(proposal);
    }
    let mut fields: Vec<_> = [
        ("Proposal", "id"),
        ("Action", "action"),
        ("Status", "status"),
        ("Target", "target"),
        ("Rule change", "rule_change"),
        ("Proposed rule", "new_rule"),
        ("Proposed path", "new_path"),
        ("Proposed name", "new_name"),
        ("Clear name", "clear_name"),
        ("Proposed summary", "new_summary"),
        ("Content", "new_content"),
        ("Base version", "base_version"),
        ("Base path", "base_path"),
        ("Base name", "base_name"),
        ("Revision", "revision"),
        ("Hash", "hash"),
        ("Outdated", "outdated"),
        ("Submitting agent", "requester_agent_name"),
        ("Rationale", "rationale"),
        ("Revised by", "revised_by"),
        ("Revised at", "revised_at"),
    ]
    .into_iter()
    .filter(|(_, field)| *field != "new_rule" || !proposal["new_rule"].is_null())
    .flat_map(|(label, field)| {
        let value = person_request_field(proposal, field);
        if field == "new_content" {
            let content = Field::Multiline(label, multiline_indent(&value));
            [Some(content), change_field(words, proposal)]
        } else {
            [Some(Field::SingleLine(label, value)), None]
        }
    })
    .flatten()
    .collect();
    fields.extend(decision_fields(proposal));
    fields.extend(proposal_channel_fields(proposal));
    fields.push(Field::SingleLine(
        "Decline reason",
        person_request_field(proposal, "reject_reason"),
    ));
    let decisions = decision_line(proposal, unapprovable);
    if !decisions.is_empty() {
        let title = display_value(&proposal["proposed_title"]);
        fields.push(Field::SingleLine(
            "Decisions",
            format!("{title}: {decisions}"),
        ));
    }
    fields
}

fn proposal_channel_fields(proposal: &Value) -> impl Iterator<Item = Field> {
    let relayed = &proposal["relayed"];
    let channel = relayed["channel"]
        .as_str()
        .or_else(|| proposal["channel"].as_str());
    let taken_back = proposal["taken_back_by"].as_str();
    [
        channel.map(|text| Field::SingleLine("Channel", one_line(text.to_owned()))),
        relayed["relay"]["quote"]
            .as_str()
            .map(|text| Field::Multiline("Quoted words", multiline_indent(text))),
        relayed["not_me_command"]
            .as_str()
            .map(|text| Field::SingleLine("Not me", one_line(text.to_owned()))),
        taken_back
            .map(|name| Field::SingleLine("Taken back", one_line(format!("by {name} (Not me)")))),
    ]
    .into_iter()
    .flatten()
}

fn erased_proposal(proposal: &Value) -> String {
    output::safe(proposal["erased"]["line"].as_str().unwrap_or_default())
}

fn erased_proposal_fields(proposal: &Value) -> Vec<Field> {
    let mut fields = vec![
        Field::SingleLine("Proposal", display_value(&proposal["id"])),
        Field::SingleLine("Change", erased_proposal(proposal)),
    ];
    fields.extend(
        [
            ("Action", "action"),
            ("Status", "status"),
            ("Submitting agent", "requester_agent_name"),
        ]
        .map(|(label, field)| Field::SingleLine(label, person_request_field(proposal, field))),
    );
    fields.extend(decision_fields(proposal));
    fields.push(Field::SingleLine(
        "Decline reason",
        person_request_field(proposal, "reject_reason"),
    ));
    fields
}
