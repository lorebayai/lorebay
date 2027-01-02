use std::io::{self, IsTerminal, Write};
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use clap::ArgMatches;
use lorebay_types::{target_sentence, tool_beside};
use reqwest::Method;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::form_urlencoded::Serializer;
use uuid::Uuid;

use crate::addressing::{Space, resolve_sign_in, valid_username};
use crate::agent_shell::read_names;
use crate::args::{
    GoalChange, GoalCheck, GoalCommand, GoalEditOptions, GoalFilters, GoalGate, GoalPlan,
    GoalPropose, GoalReference, GoalRound, GoalSet, GoalSpendOptions, GoalSuggestOptions,
    GoalUpdateOptions, OutlineOptions, OutputMode, Page,
};
use crate::constants::{
    CLI_CANCELLED, CLI_USAGE, GOAL_GROUP, GOAL_STATE_INVALID, NAMESPACES, OUTCOME_WAITING,
    REQUEST_PREVIEW_CHANGED, USAGE_EXIT, VALIDATION_FAILED,
};
use crate::credentials::{Credential, Session, SignIn, Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{self, Outcome, Render};
use crate::writes::{WriteKey, bound_elsewhere};

use super::context::confirm_or_preview;
use super::knowledge_health::space_by_ids;
use super::pages::{parse_date, person_name};
use super::records::{self, RecordKind};
use super::uploads::{check_upload_path, complete_upload, file_start_body, prepare_upload};
use super::{Listing, api_path, content, display_time, display_value, page_outcome, read_page};
use super::{person_requests, space_members};

pub(super) async fn run(
    command: GoalCommand,
    store: &Store,
    mode: OutputMode,
    matches: &ArgMatches,
) -> Result<Outcome> {
    match command {
        command @ (GoalCommand::AskSponsor { .. }
        | GoalCommand::Ack { .. }
        | GoalCommand::Block { .. }
        | GoalCommand::Answer { .. }
        | GoalCommand::Offer { .. }
        | GoalCommand::Accept { .. }) => block_command(command, store).await,
        GoalCommand::Propose(options) => {
            propose(store, *options, goal_matches(matches, "propose")?).await
        }
        command @ (GoalCommand::Approve { .. } | GoalCommand::Decline { .. }) => {
            proposal_command(command, store, mode, matches).await
        }
        GoalCommand::History {
            target,
            chapter,
            limit,
            cursor,
        } => history(store, &target, (chapter, limit, cursor)).await,
        GoalCommand::Bearings(target) => context_read(store, &target, "bearings", None).await,
        GoalCommand::DoneCondition(target) => {
            context_read(store, &target, "done-condition", None).await
        }
        GoalCommand::DeadEnds { target, part } => {
            context_read(store, &target, "dead-ends", part).await
        }
        command @ (GoalCommand::Suggest(_)
        | GoalCommand::ReadBack { .. }
        | GoalCommand::Correct { .. }
        | GoalCommand::Withdraw { .. }
        | GoalCommand::Address { .. }
        | GoalCommand::DeclineSuggestion { .. }) => run_suggestion(command, store).await,
        GoalCommand::Standing {
            target,
            period,
            budget,
        } => make_standing(store, &target, &period, budget.as_deref()).await,
        command => run_existing(command, store, mode, matches).await,
    }
}

async fn run_suggestion(command: GoalCommand, store: &Store) -> Result<Outcome> {
    match command {
        GoalCommand::Suggest(options) => suggest(store, options).await,
        GoalCommand::ReadBack {
            space,
            suggestion,
            as_line,
        } => {
            super::tasks::run_suggestion_action(
                store,
                space.as_deref(),
                &suggestion,
                "read-back",
                Some(&json!({"as": as_line})),
            )
            .await
        }
        GoalCommand::Correct {
            space,
            suggestion,
            words,
        } => {
            let words = super::tasks::read_suggestion_words(words)?;
            super::tasks::run_suggestion_action(
                store,
                space.as_deref(),
                &suggestion,
                "correct",
                Some(&json!({"words": words})),
            )
            .await
        }
        GoalCommand::Withdraw { space, suggestion } => {
            super::tasks::withdraw_suggestion(store, space.as_deref(), &suggestion).await
        }
        GoalCommand::Address {
            space,
            suggestion,
            by,
        } => super::tasks::address_suggestion(store, space.as_deref(), &suggestion, &by).await,
        GoalCommand::DeclineSuggestion {
            space,
            suggestion,
            reason,
        } => super::tasks::decline_suggestion(store, space.as_deref(), &suggestion, &reason).await,
        _ => Err(usage("Choose a supported goal command.")),
    }
}

async fn ask_sponsor(
    store: &Store,
    target: &GoalReference,
    (agent, words): (&str, &str),
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let path = space.path(&[GOALS, &goal, "ask-sponsor"])?;
    let payload = json!({"agent": agent, "words": words});
    super::person_requests::request(&space.session, (Method::POST, path), Some(&payload), None)
        .await
}

pub(super) fn gate_lines(body: &Value) -> Vec<String> {
    body["terms"]["gates"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(|(index, gate)| {
            let decider = gate["in_place"]["words"].as_str().map_or_else(
                || {
                    format!(
                        "asks {}",
                        person_name(&gate["person"]["name"], gate["person"]["former"] == true)
                    )
                },
                str::to_owned,
            );
            let mut lines = vec![format!(
                "{}. {} · {decider}",
                index + 1,
                attributed_text(&gate["wording"]),
            )];
            lines.extend(
                gate["approvals"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(gate_approval_line),
            );
            if let Some(more) = gate["approvals_more"].as_u64().filter(|more| *more > 0) {
                lines.push(format!("   {more} more approvals"));
            }
            lines
        })
        .collect()
}

fn gate_approval_line(approval: &Value) -> String {
    if let Some(say) = approval["say"].as_str() {
        return format!("   {say}");
    }
    let values = approval["values"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|value| {
            format!(
                "{}: {}",
                display_value(&value["name"]),
                display_value(&value["value"])
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let values = if values.is_empty() {
        String::new()
    } else {
        format!(" · {values}")
    };
    format!(
        "   {} · {}{} · approved by {} · {} · {}",
        display_value(&approval["request"]["key"]),
        display_value(&approval["action"]),
        values,
        person_name(
            &approval["approver"]["name"],
            approval["approver"]["former"] == true
        ),
        display_time(&approval["when"]),
        display_value(&approval["channel"])
    )
}

pub(super) fn health_line(health: &Value) -> String {
    match health["health"].as_str() {
        Some(name) => format!(
            "{}: {}",
            state_words(name),
            display_value(&health["reason"])
        ),
        None => display_value(&health["reason"]),
    }
}

fn direction_words(target: &Value) -> &'static str {
    if target["direction"] == "at_most" {
        "at most"
    } else {
        "at least"
    }
}

fn check_wording(check: &Value, proposed: bool) -> String {
    let words = attributed_text(&check["wording"]);
    let target = &check["target"];
    if proposed || !target.is_object() {
        return words;
    }
    let sentence = escape_markers(&target_sentence(
        &display_value(&target["name"]),
        direction_words(target),
        target["target"].as_f64().unwrap_or_default(),
        &display_value(&target["unit"]),
    ));
    // Lorebay's own sentence isn't an agent's inference; a proposal keeps its marks.
    if words == format!("[inferred: {sentence}]") {
        sentence
    } else {
        words
    }
}

pub(super) fn check_lines(terms: &Value, proposed: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for check in terms["checks"].as_array().into_iter().flatten() {
        let mut line = format!(
            "{} · {} · {} · wording version {}",
            display_value(&check["key"]),
            check_wording(check, proposed),
            display_value(&check["state_line"]),
            display_value(&check["wording_version"])
        );
        if check["reset"].is_string()
            && let Some(decider) = check["decider"]["name"].as_str()
        {
            let role = check["decider"]["in_place"]["by"]["name"]
                .as_str()
                .map_or_else(
                    || format!("{decider} decides"),
                    |by| format!("{by} decides in {decider}'s place"),
                );
            line.push_str(&format!(
                " · {} · {role}",
                display_value(&check["state"]).replace('_', " ")
            ));
        }
        lines.push(line);
        if check["evidence_needed"].is_object() {
            let evidence = attributed_text(&check["evidence_needed"]);
            if !evidence.is_empty() {
                lines.push(format!("  Evidence: {evidence}"));
            }
        }
        if check["target"].is_object() {
            let target = &check["target"];
            lines.push(format!(
                "  Target: {}: {} → {} {} ({})",
                display_value(&target["name"]),
                display_value(&target["baseline"]),
                display_value(&target["target"]),
                display_value(&target["unit"]),
                direction_words(target)
            ));
        }
        for finding in check["findings"].as_array().into_iter().flatten() {
            let file = &finding["evidence"]["file"];
            if file.is_object() {
                let shown = file["removed"]
                    .as_str()
                    .or_else(|| file["name"].as_str())
                    .unwrap_or_default();
                lines.push(format!("  {} ({shown})", display_value(&file["key"])));
            }
        }
    }
    lines
}

async fn make_standing(
    store: &Store,
    target: &GoalReference,
    period: &str,
    budget: Option<&str>,
) -> Result<Outcome> {
    let body = json!({"period": period, "budget": budget.map(parse_budget).transpose()?});
    pursuit_write(store, target, "make-standing", Some(&body)).await
}

async fn proposal_command(
    command: GoalCommand,
    store: &Store,
    mode: OutputMode,
    matches: &ArgMatches,
) -> Result<Outcome> {
    match command {
        GoalCommand::Approve {
            edit,
            target,
            version,
            no_wait,
            quote,
        } => {
            let (space, goal) = goal_named(store, &target).await?;
            let edit = edit_body(&space, &edit, goal_matches(matches, "approve")?).await?;
            decide_proposal(
                (&space, &goal),
                (None, None),
                ("approve", version, None, quote.as_deref()),
                (edit, (mode, no_wait)),
            )
            .await
        }
        GoalCommand::Decline {
            target,
            version,
            reason,
            quote,
        } => decline_named(store, &target, (version, reason, quote), mode).await,
        _ => Err(usage("Choose a supported goal command.")),
    }
}

async fn decline_named(
    store: &Store,
    target: &GoalReference,
    (version, reason, quote): (Option<i64>, String, Option<String>),
    mode: OutputMode,
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let read = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[GOALS, &goal])?,
            None,
        )
        .await?;
    let person = match &space.session.sign_in.credential {
        Credential::Person(person) if person.person_id.is_some() => person.person_id.clone(),
        Credential::Person(_) | Credential::Token(_) => {
            super::status::run(&space.session.store).await?.body["sign_in"]["person"]["id"]
                .as_str()
                .map(str::to_owned)
        }
        Credential::Agent(agent) => Some(read_names(&space.session.store, agent).await?.sponsor_id),
    };
    if read["waiting"].as_array().is_some_and(|rows| {
        rows.iter().any(|r| {
            r["kind"] == "ownership"
                && person
                    .as_deref()
                    .is_some_and(|person| r["waits_on"]["id"] == person)
        })
    }) {
        let mut input = json!({"reason":reason,"quote":quote});
        if let Some(version) = version {
            input["version"] = json!(version);
        }
        return block_action((&space, &goal), "decline", input).await;
    }
    decide_proposal(
        (&space, &goal),
        (None, None),
        ("decline", version, Some(reason.as_str()), quote.as_deref()),
        (None, (mode, false)),
    )
    .await
}

async fn block_command(command: GoalCommand, store: &Store) -> Result<Outcome> {
    match command {
        GoalCommand::AskSponsor {
            target,
            agent,
            words,
        } => ask_sponsor(store, &target, (&agent, &words)).await,
        GoalCommand::Ack {
            target,
            request,
            by,
            quote,
        } => {
            let (space, goal) = goal_named(store, &target).await?;
            acknowledge((&space, &goal), (request.as_deref(), &by, quote.as_deref())).await
        }
        GoalCommand::Offer { target, to, quote } => {
            let (space, goal) = goal_named(store, &target).await?;
            block_action((&space, &goal), "offer", json!({"to":to,"quote":quote})).await
        }
        GoalCommand::Accept {
            target,
            request,
            quote,
        } => {
            let (space, goal) = goal_named(store, &target).await?;
            block_action(
                (&space, &goal),
                "accept",
                json!({"request":request,"quote":quote}),
            )
            .await
        }
        GoalCommand::Block { target, on, needs } => {
            let (space, goal) = goal_named(store, &target).await?;
            block_action((&space, &goal), "block", json!({"on":on,"needs":needs})).await
        }
        GoalCommand::Answer {
            target,
            request,
            answer,
            quote,
        } => {
            let (space, goal) = goal_named(store, &target).await?;
            block_action(
                (&space, &goal),
                "answer",
                json!({"request":request,"answer":answer,"quote":quote}),
            )
            .await
        }
        _ => Err(usage("Choose a supported goal command.")),
    }
}

async fn run_existing(
    command: GoalCommand,
    store: &Store,
    mode: OutputMode,
    matches: &ArgMatches,
) -> Result<Outcome> {
    match command {
        GoalCommand::Outline {
            target,
            round,
            options,
        } => outline(store, &target, round, options).await,
        GoalCommand::Ack { .. }
        | GoalCommand::Block { .. }
        | GoalCommand::Offer { .. }
        | GoalCommand::Accept { .. }
        | GoalCommand::Answer { .. }
        | GoalCommand::AskSponsor { .. }
        | GoalCommand::Propose(_)
        | GoalCommand::Approve { .. }
        | GoalCommand::Decline { .. }
        | GoalCommand::History { .. }
        | GoalCommand::Bearings(_)
        | GoalCommand::DoneCondition(_)
        | GoalCommand::DeadEnds { .. }
        | GoalCommand::Suggest(_)
        | GoalCommand::ReadBack { .. }
        | GoalCommand::Correct { .. }
        | GoalCommand::Withdraw { .. }
        | GoalCommand::Address { .. }
        | GoalCommand::DeclineSuggestion { .. }
        | GoalCommand::Standing { .. } => Err(usage("Choose a supported goal command.")),
        GoalCommand::Change(options) => {
            change(store, *options, goal_matches(matches, "change")?).await
        }
        GoalCommand::Bind { target, goal_mode } => bind_mode(store, &target, &goal_mode).await,
        GoalCommand::Check(options) => check(store, options).await,
        command @ (GoalCommand::Confirm { .. }
        | GoalCommand::NotYet { .. }
        | GoalCommand::Drop { .. }) => run_decision(command, store, mode).await,
        GoalCommand::Gate(options) => {
            change_gates(store, options, goal_matches(matches, "gate")?).await
        }
        GoalCommand::Join(_) | GoalCommand::Pursue(_) | GoalCommand::Release { .. } => {
            pursuit_command(command, store).await
        }
        GoalCommand::Plan(options) => plan(store, options).await,
        GoalCommand::Reopen(target) => reopen(store, &target).await,
        GoalCommand::Round(options) => round(store, options).await,
        GoalCommand::Spend(options) => spend(store, options).await,
        GoalCommand::Update(options) => update(store, options).await,
        GoalCommand::List { .. } | GoalCommand::Set(_) | GoalCommand::Show { .. } => {
            run_catalog(command, store, matches).await
        }
    }
}

async fn run_catalog(command: GoalCommand, store: &Store, matches: &ArgMatches) -> Result<Outcome> {
    match command {
        GoalCommand::List {
            space,
            filters,
            page,
        } => list(store, space.as_deref(), filters, page).await,
        GoalCommand::Set(options) => set(store, options, goal_matches(matches, "set")?).await,
        GoalCommand::Show {
            goal,
            space,
            version,
        } => show(store, space.as_deref(), &goal, version).await,
        _ => Err(usage("Choose a supported goal command.")),
    }
}

async fn pursuit_command(command: GoalCommand, store: &Store) -> Result<Outcome> {
    match command {
        GoalCommand::Join(target) => pursuit_write(store, &target, "join", None).await,
        GoalCommand::Pursue(target) => pursuit_write(store, &target, "pursue", None).await,
        GoalCommand::Release { target, reason } => {
            pursuit_write(store, &target, "release", Some(&json!({"reason": reason}))).await
        }
        _ => Err(usage("Choose a supported goal command.")),
    }
}

async fn run_decision(command: GoalCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        GoalCommand::Confirm {
            target,
            yes,
            quote,
            no_wait,
        } => confirm_named(store, &target, (yes, quote.as_deref(), mode, no_wait)).await,
        GoalCommand::NotYet {
            target,
            reason,
            check,
            quote,
            revision,
        } => {
            not_yet_named(
                store,
                &target,
                (&reason, check.as_deref(), quote.as_deref(), revision),
            )
            .await
        }
        GoalCommand::Drop {
            target,
            reason,
            yes,
            confirmation,
            revision,
        } => {
            drop_named(
                store,
                &target,
                (&reason, yes, confirmation.as_deref(), mode, revision),
            )
            .await
        }
        _ => Err(usage("Choose a supported goal command.")),
    }
}

async fn drop_named(
    store: &Store,
    target: &GoalReference,
    choice: (&str, bool, Option<&str>, OutputMode, Option<i64>),
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    drop_goal((&space, &goal), choice).await
}

async fn not_yet_named(
    store: &Store,
    target: &GoalReference,
    choice: (&str, Option<&str>, Option<&str>, Option<i64>),
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    not_yet((&space, &goal), None, choice).await
}
async fn confirm_named(
    store: &Store,
    target: &GoalReference,
    choice: (bool, Option<&str>, OutputMode, bool),
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    confirm((&space, &goal), None, choice).await
}

async fn show(
    store: &Store,
    space: Option<&str>,
    goal: &str,
    version: Option<i64>,
) -> Result<Outcome> {
    let named = records::named(store, space, goal, RecordKind::Goal).await?;
    let store = &named.store;
    if let (Some(link), Some(flag)) = (named.revision, version)
        && link != flag
    {
        return Err(usage(format!(
            "The link names version {link}, and --version names {flag}."
        )));
    }
    let (space, key) = Space::item(store, named.space.as_deref(), &named.item, GOAL_GROUP).await?;
    read(&space, &key, version.or(named.revision)).await
}

pub(super) async fn read(space: &Space, goal: &str, version: Option<i64>) -> Result<Outcome> {
    let mut path = space.path(&[GOALS, goal])?;
    if let Some(version) = version {
        if version <= 0 {
            return Err(usage("Choose one positive goal version."));
        }
        path.push_str(&format!("?v={version}"));
    }
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await?;
    let mut lines = goal_lines(&body);
    no_agent_lines(&body, space, &mut lines);
    let proposed = &body["proposed"];
    let mut review = proposed["request"]["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .zip(proposed["version"].as_i64());
    if review.is_some() && version.is_some() {
        let latest = Http::for_session(&space.session)?
            .authorized(
                &space.session,
                Method::GET,
                &space.path(&[GOALS, goal])?,
                None,
            )
            .await?;
        if latest["proposed"]["request"]["id"] != proposed["request"]["id"]
            || latest["proposed"]["version"] != proposed["version"]
        {
            review = None;
        }
    }
    let outcome = Outcome::new(body, GoalLines::builder().lines(lines).build());
    Ok(match review {
        Some((request, version)) => {
            person_requests::remember_goal_after_output(outcome, &space.session, request, version)
        }
        None => outcome,
    })
}

const GOALS: &str = "goals";
const MEMBERS: &str = "members";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct GoalLines {
    lines: Vec<String>,
}

impl Render for GoalLines {
    fn human(&self) -> String {
        self.lines
            .iter()
            .map(|line| output::safe(line))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct People {
    #[builder(default = None)]
    members: Option<Vec<Value>>,
}

impl People {
    async fn resolve(&mut self, space: &Space, text: &str) -> Result<String> {
        if Uuid::parse_str(text).is_ok() {
            return Ok(text.to_owned());
        }
        if self.members.is_none() {
            self.members = Some(member_pages(space).await?);
        }
        let members = self.members.as_deref().unwrap_or_default();
        if let Some(person) = members.iter().find(|person| person["username"] == text) {
            return Ok(display_value(&person["id"]));
        }
        let matching: Vec<_> = members
            .iter()
            .filter(|person| {
                person["name"]
                    .as_str()
                    .is_some_and(|name| name.to_lowercase() == text.to_lowercase())
            })
            .collect();
        match matching.as_slice() {
            [person] => Ok(display_value(&person["id"])),
            [] => Err(usage(format!(
                "No one in {} is called '{text}'. Use their username.",
                space.slug
            ))),
            _ => Err(usage(format!(
                "More than one person in {} is called '{text}'. Use their username.",
                space.slug
            ))),
        }
    }
}

fn goal_matches<'a>(matches: &'a ArgMatches, verb: &str) -> Result<&'a ArgMatches> {
    matches
        .subcommand_matches(GOAL_GROUP)
        .and_then(|matches| matches.subcommand_matches(verb))
        .ok_or_else(|| usage("Could not read the goal flags."))
}

async fn goal_named(store: &Store, target: &GoalReference) -> Result<(Space, String)> {
    let named = records::named(
        store,
        target.space.as_deref(),
        &target.goal,
        RecordKind::Goal,
    )
    .await?;
    let store = &named.store;
    Space::item(store, named.space.as_deref(), &named.item, GOAL_GROUP).await
}

async fn change(store: &Store, options: GoalChange, matches: &ArgMatches) -> Result<Outcome> {
    let (space, goal) = goal_named(store, &options.target_goal).await?;
    let mut request = change_body(&options.edit)?;
    let mut checks = changed_checks(matches)?;
    bind_people(
        &space,
        &mut People::builder().build(),
        &mut checks,
        "decider",
    )
    .await?;
    request["checks"] = json!(checks);
    let http = Http::for_session(&space.session)?;
    let body = if let Some(version) = options.version {
        request["version"] = json!(version);
        http.authorized(
            &space.session,
            Method::PATCH,
            &space.path(&[GOALS, &goal])?,
            Some(&request),
        )
        .await?
    } else {
        change_current(&space, &goal, request, (Method::PATCH, None)).await?
    };
    // The change is made: a failed read of the old version only leaves the line unsaid.
    let before = terms_before(&space, &goal, &body).await.unwrap_or_default();
    let mut lines = vec![record_line(&body), terms_line(&body, Some("changed"))];
    lines.extend(cleared_lines(&before, &body));
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn terms_before(space: &Space, goal: &str, changed: &Value) -> Result<Value> {
    let version = changed["terms"]["version"]
        .as_i64()
        .ok_or_else(invalid_response)?;
    let path = space.path(&[GOALS, goal])?;
    Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &format!("{path}?v={}", version - 1),
            None,
        )
        .await
}

fn cleared_lines(before: &Value, after: &Value) -> Vec<String> {
    let checks = |goal: &Value| goal["terms"]["checks"].as_array().cloned();
    let earlier = checks(before).unwrap_or_default();
    checks(after)
        .unwrap_or_default()
        .iter()
        .filter(|check| check["state"] == "not_checked")
        .filter_map(|check| {
            let held = earlier.iter().find(|held| held["id"] == check["id"])?;
            let result = match held["state"].as_str()? {
                "claimed_pass" => "claimed pass",
                "failed" => "failure",
                "passed" => "pass",
                _ => return None,
            };
            let key = display_value(&check["key"]);
            Some(format!("{key} changed, so its {result} cleared."))
        })
        .collect()
}

fn change_body(options: &GoalEditOptions) -> Result<Value> {
    let mut request = json!({"remove": options.remove});
    for (field, value) in [
        ("title", &options.title),
        ("outcome", &options.outcome),
        ("constraints", &options.constraints),
        ("due", &options.due),
        ("cadence", &options.cadence),
    ] {
        if let Some(value) = value {
            if field == "due" {
                parse_due(value)?;
            }
            request[field] = if field == "constraints" && value.is_empty() {
                Value::Null
            } else {
                json!(value)
            };
        }
    }
    if let Some(budget) = &options.budget {
        request["budget"] = parse_budget(budget)?;
    }
    if options.no_budget {
        request["budget"] = Value::Null;
    }
    Ok(request)
}

async fn change_current(
    space: &Space,
    goal: &str,
    mut request: Value,
    (method, suffix): (Method, Option<&str>),
) -> Result<Value> {
    let store = &space.session.store;
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let result = async {
        let target = match write.target(store).await? {
            Some(target) => target,
            None => {
                let current = http
                    .authorized(
                        &space.session,
                        Method::GET,
                        &space.path(&[GOALS, goal])?,
                        None,
                    )
                    .await?;
                let id = current["id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                    .ok_or_else(invalid_response)?;
                let version = current["terms"]["version"]
                    .as_i64()
                    .filter(|version| *version > 0)
                    .ok_or_else(invalid_response)?;
                write
                    .bind_target(
                        store,
                        WriteTarget::builder().id(id).version(Some(version)).build(),
                    )
                    .await?
            }
        };
        request["version"] = json!(target.version);
        let id = target.id.to_string();
        let mut path = vec![GOALS, id.as_str()];
        path.extend(suffix);
        http.authorized_write(
            &space.session,
            (method, &space.path(&path)?),
            &request,
            &write,
        )
        .await
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

fn changed_checks(matches: &ArgMatches) -> Result<Vec<Value>> {
    let mut checks: Vec<Value> = Vec::new();
    for (_, flag, value) in positioned(
        matches,
        &[
            "check",
            "target",
            "edit-check",
            "wording",
            "evidence",
            "decided-by",
            "kind",
        ],
    ) {
        match flag.as_str() {
            "check" => checks.push(json!({"wording": value, "kind": "pass_fail"})),
            "edit-check" => checks.push(json!({"check": value})),
            "target" if checks.last().is_none_or(|check| check["check"].is_null()) => {
                checks.push(json!({"kind": "target", "target": parse_target(&value)?}));
            }
            _ => {
                if matches!(flag.as_str(), "kind" | "wording")
                    && checks.last().is_none_or(|check| check["check"].is_null())
                {
                    return Err(usage(format!("Give --{flag} after --edit-check.")));
                }
                let check = checks.last_mut().ok_or_else(|| {
                    usage(format!(
                        "Give --{flag} after --check, --target or --edit-check."
                    ))
                })?;
                check_flag(check, &flag, &value)?;
            }
        }
    }
    for check in &checks {
        if !check["check"].is_null()
            && ((!check["target"].is_null() && check["kind"] != "target")
                || (!check["decider"].is_null() && check["kind"] != "judgment"))
        {
            return Err(usage(
                "Give --kind target with --target, or --kind judgment with --decided-by.",
            ));
        }
    }
    Ok(checks)
}

fn check_flag(check: &mut Value, flag: &str, value: &str) -> Result<()> {
    match flag {
        "target" => {
            check["target"] = parse_target(value)?;
            if check["kind"].is_null() {
                check["kind"] = json!("target");
            }
        }
        "decided-by" => {
            check["decider"] = json!(value);
            if check["kind"].is_null() || (check["check"].is_null() && check["kind"] == "pass_fail")
            {
                check["kind"] = json!("judgment");
            }
        }
        "evidence" => {
            check["evidence_needed"] = if value.is_empty() {
                Value::Null
            } else {
                json!(value)
            };
        }
        _ => {
            check[flag] = json!(value);
        }
    }
    Ok(())
}

async fn change_gates(store: &Store, options: GoalGate, matches: &ArgMatches) -> Result<Outcome> {
    if options.add.is_none() && options.edit.is_none() && options.remove.is_none() {
        return Err(usage("Give --add, --edit or --remove."));
    }
    let (space, goal) = goal_named(store, &options.target).await?;
    let mut request = json!({});
    if let Some(wording) = options.add {
        request["add"] = json!({"wording": wording});
    }
    if let Some(gate) = options.edit {
        request["edit"] = json!({"gate": gate});
    }
    if let Some(gate) = options.remove {
        request["remove"] = json!(gate);
    }
    let parents = positioned(matches, &["add", "edit"]);
    let mut people = People::builder().build();
    for (index, person) in bind_to_preceding(matches, "person", &["add", "edit"])? {
        request[&parents[index].1]["person"] = json!(people.resolve(&space, &person).await?);
    }
    for (index, wording) in bind_to_preceding(matches, "wording", &["add", "edit"])? {
        if parents[index].1 != "edit" {
            return Err(usage("Give --wording after --edit."));
        }
        request["edit"]["wording"] = json!(wording);
    }
    if !request["add"].is_null() && request["add"]["person"].is_null() {
        return Err(usage("Give --person after --add."));
    }
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::PATCH,
            &space.path(&[GOALS, &goal, "gates"])?,
            Some(&request),
        )
        .await?;
    let mut lines = vec![format!(
        "{} terms v{}",
        display_value(&body["key"]),
        display_value(&body["terms"]["version"])
    )];
    lines.extend(gate_lines(&body));
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn reopen(store: &Store, target: &GoalReference) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let path = space.path(&[GOALS, &goal, "reopen"])?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::POST, &path, None)
        .await?;
    Ok(terms_outcome(body, None))
}

async fn observe_goal_revision(
    http: &Http,
    space: &Space,
    (goal, verb): (&str, &str),
    (revision, request): (Option<i64>, Option<&str>),
) -> Result<(Space, WriteTarget)> {
    let current = http
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[GOALS, goal])?,
            None,
        )
        .await?;
    let id = current["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    let revision = match revision {
        Some(revision) => revision,
        None => current["revision"]
            .as_i64()
            .filter(|revision| *revision > 0)
            .ok_or_else(invalid_response)?,
    };
    let space = space_by_ids(http, space, required_text(&current["space"], "id")?).await?;
    let path = space.path(&[GOALS, &id.to_string(), verb])?;
    let target = WriteTarget::builder()
        .id(id)
        .version(Some(revision))
        .path(Some(path))
        .label(request.map(str::to_owned))
        .build();
    Ok((space, target))
}

fn revision_input(mut input: Value, revision: Option<i64>) -> Value {
    if let Some(revision) = revision {
        input["revision"] = json!(revision);
    }
    input
}

fn goal_target_path(space: &Space, target: &WriteTarget, verb: &str) -> Result<String> {
    match target.path.as_deref() {
        Some(path) => Ok(path.to_owned()),
        None => space.path(&[GOALS, &target.id.to_string(), verb]),
    }
}

async fn drop_goal(
    (space, goal): (&Space, &str),
    (reason, yes, confirmation, mode, revision): (
        &str,
        bool,
        Option<&str>,
        OutputMode,
        Option<i64>,
    ),
) -> Result<Outcome> {
    let store = &space.session.store;
    let http = Http::for_session(&space.session)?;
    let view = space_members::PreviewRender {
        mode,
        agent_verb: "",
        render: space_members::render_member_preview,
    };
    if let Some(target) = WriteKey::saved_target(store, &space.session.sign_in).await? {
        return send_drop_with_target(&http, space, reason, target, view).await;
    }
    let (space, mut target) =
        observe_goal_revision(&http, space, (goal, "drop"), (revision, None)).await?;
    if let Some(token) = confirmation {
        target.confirmation = Some(token.to_owned());
        return send_drop_with_target(&http, &space, reason, target, view).await;
    }
    let path = goal_target_path(&space, &target, "drop")?;
    let preview_input = revision_input(json!({"reason": reason, "confirm": false}), target.version);
    let Some((preview, token)) = read_drop_preview(&http, &space, &path, &preview_input).await?
    else {
        return send_drop_with_target(&http, &space, reason, target, view).await;
    };
    if yes || !io::stdin().is_terminal() {
        if !matches!(mode, OutputMode::Json) {
            space_members::render_member_preview(&preview, mode, "")?;
        }
        return Err(Failure::local(
            CLI_CANCELLED,
            format!("Confirm with --confirmation {token}"),
        )
        .local_with_confirmation(preview, token));
    }
    drop_confirm_loop(
        (&http, &space),
        (goal, reason, &path, &target),
        (preview, token),
        view,
    )
    .await
}

async fn read_drop_preview(
    http: &Http,
    space: &Space,
    path: &str,
    preview_input: &Value,
) -> Result<Option<(Value, String)>> {
    let result = http
        .authorized_without_key(&space.session, Method::POST, path, Some(preview_input))
        .await;
    match result {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            let token = body["confirmation"]
                .as_str()
                .ok_or_else(invalid_response)?
                .to_owned();
            Ok(Some((body["preview"].clone(), token)))
        }
        Err(Failure::Server { body, .. })
            if body["code"] == GOAL_STATE_INVALID
                && WriteKey::has_pending(&space.session.store, &space.session.sign_in, None)
                    .await? =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
        Ok(_) => Err(invalid_response()),
    }
}

async fn drop_confirm_loop(
    (http, space): (&Http, &Space),
    (goal, reason, path, target): (&str, &str, &str, &WriteTarget),
    (mut preview, mut token): (Value, String),
    view: space_members::PreviewRender,
) -> Result<Outcome> {
    let store = &space.session.store;
    let mut write: Option<WriteKey> = None;
    loop {
        space_members::show_interactive_preview(&preview, &token, view)?;
        if matches!(view.mode, OutputMode::Human) {
            output::hint(&format!("{goal} stays read-only with your reason."))?;
        }
        if let Err(error) = output::confirm("Drop", goal) {
            if let Some(key) = write.take() {
                key.finish(store, error.exit_code()).await?;
            }
            return Err(if matches!(view.mode, OutputMode::Json) {
                error.local_with_confirmation(preview, token)
            } else {
                error
            });
        }
        let key =
            ensure_drop_key(&mut write, store, &space.session.sign_in, target, &token).await?;
        let input = confirmed_drop_body(reason, target.version, Some(&token));
        match http
            .authorized_write(&space.session, (Method::POST, path), &input, key)
            .await
        {
            Ok(body) => {
                if let Some(key) = write.take() {
                    key.finish(store, 0).await?;
                }
                let lines = vec![record_line(&body)];
                return Ok(Outcome::new(
                    body,
                    GoalLines::builder().lines(lines).build(),
                ));
            }
            Err(Failure::Server { ref body, .. })
                if body["code"] == REQUEST_PREVIEW_CHANGED
                    && body["preview"].is_array()
                    && body["confirmation"].is_string() =>
            {
                if !matches!(view.mode, OutputMode::Json) {
                    output::hint("This changed since you read it.")?;
                }
                preview = body["preview"].clone();
                token = body["confirmation"].as_str().unwrap_or_default().to_owned();
            }
            Err(error) => {
                if let Some(key) = write.take() {
                    key.finish(store, error.exit_code()).await?;
                }
                return Err(error);
            }
        }
    }
}

async fn ensure_drop_key<'a>(
    slot: &'a mut Option<WriteKey>,
    store: &Store,
    sign_in: &SignIn,
    target: &WriteTarget,
    confirmation: &str,
) -> Result<&'a WriteKey> {
    if let Some(key) = slot.as_ref() {
        key.update_target_confirmation(store, confirmation.to_owned())
            .await?;
    } else {
        let mut observed = target.clone();
        observed.confirmation = Some(confirmation.to_owned());
        let key = WriteKey::begin_with_target(store, sign_in).await?;
        let bound = key.bind_target(store, observed).await?;
        if bound.id != target.id || bound.version != target.version {
            return Err(bound_elsewhere());
        }
        *slot = Some(key);
    }
    slot.as_ref().ok_or_else(invalid_response)
}

async fn send_drop_with_target(
    http: &Http,
    space: &Space,
    reason: &str,
    target: WriteTarget,
    view: space_members::PreviewRender,
) -> Result<Outcome> {
    let store = &space.session.store;
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let bound = write.bind_target(store, target.clone()).await?;
    if bound.id != target.id || bound.version != target.version {
        return Err(bound_elsewhere());
    }
    let path = goal_target_path(space, &bound, "drop")?;
    let input = confirmed_drop_body(reason, bound.version, bound.confirmation.as_deref());
    let result = http
        .authorized_write(&space.session, (Method::POST, &path), &input, &write)
        .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    space_members::hint_preview_changed(&result, view)?;
    let body = result?;
    let lines = vec![record_line(&body)];
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

fn confirmed_drop_body(reason: &str, revision: Option<i64>, confirmation: Option<&str>) -> Value {
    let mut body = json!({"reason": reason, "confirm": true});
    if let Some(confirmation) = confirmation {
        body["confirmation"] = json!(confirmation);
    }
    revision_input(body, revision)
}

/// What the call without confirmation answers: the preview, or what the confirmation waits for.
enum Previewed {
    Ready(Value),
    Waiting(Value),
}

/// Previews what confirming a goal reached does, asks, then confirms it.
pub(super) async fn confirm(
    (space, goal): (&Space, &str),
    request: Option<&str>,
    (yes, quote, mode, no_wait): (bool, Option<&str>, OutputMode, bool),
) -> Result<Outcome> {
    let outcome = confirm_bound((space, goal), request, (yes, quote, mode)).await?;
    if outcome.body["outcome"] == OUTCOME_WAITING && !outcome.body["request_id"].is_string() {
        let line = outcome.body["detail"]
            .as_str()
            .ok_or_else(invalid_response)?
            .to_owned();
        return Ok(Outcome::sentence(outcome.body, line));
    }
    if outcome.body["outcome"] == OUTCOME_WAITING && outcome.body["destination"].is_string() {
        return super::person_requests::hand_off_goal_step_up(
            &space.session,
            outcome.body,
            no_wait,
        )
        .await;
    }
    Ok(outcome)
}

/// Binds the previewed revision to the write, so a retry sends what was confirmed.
async fn confirm_bound(
    (space, goal): (&Space, &str),
    request: Option<&str>,
    (yes, quote, mode): (bool, Option<&str>, OutputMode),
) -> Result<Outcome> {
    let store = &space.session.store;
    let http = Http::for_session(&space.session)?;
    let mut space = space.clone();
    let target = match WriteKey::saved_target(store, &space.session.sign_in).await? {
        Some(target) => target,
        None => {
            match observe_confirm_target(&http, (&mut space, goal), request, (yes, quote, mode))
                .await?
            {
                PreviewedTarget::Ready(target) => target,
                PreviewedTarget::Waiting(waiting) => return Ok(waiting),
            }
        }
    };
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let bound = write.bind_target(store, target.clone()).await?;
    if bound.id != target.id || bound.version != target.version {
        return Err(bound_elsewhere());
    }
    let result = async {
        let path = space.path(&[GOALS, &target.id.to_string(), "confirm"])?;
        let input = confirm_body(request, target.version, true, quote);
        let body = http
            .keyed_decision(&space.session, &path, &input, &write)
            .await?;
        if let Some(receipt) = Outcome::recovered_decision(&body) {
            return Ok(receipt);
        }
        let mut lines = vec![record_line(&body)];
        if let Some(words) = body["finished"]["words"].as_str() {
            lines.push(words.to_owned());
        }
        Ok(goal_outcome(body, lines))
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

enum PreviewedTarget {
    Ready(WriteTarget),
    Waiting(Outcome),
}

async fn observe_confirm_target(
    http: &Http,
    (space, goal): (&mut Space, &str),
    request: Option<&str>,
    (yes, quote, mode): (bool, Option<&str>, OutputMode),
) -> Result<PreviewedTarget> {
    let current = http
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[GOALS, goal])?,
            None,
        )
        .await?;
    let id = current["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    *space =
        super::knowledge_health::space_by_ids(http, space, required_text(&current["space"], "id")?)
            .await?;
    let preview = match previewed(http, space, (&id.to_string(), request, quote)).await? {
        Previewed::Ready(preview) => preview,
        Previewed::Waiting(body) => {
            return Ok(PreviewedTarget::Waiting(goal_outcome(body, Vec::new())));
        }
    };
    print_confirm_preview(&preview, mode, yes)?;
    let revision = preview[0]["revision"]
        .as_i64()
        .ok_or_else(invalid_response)?;
    let key = current["key"].as_str().unwrap_or(goal);
    confirm_or_preview("Confirm", key, preview, yes, mode)?;
    Ok(PreviewedTarget::Ready(
        WriteTarget::builder()
            .id(id)
            .version(Some(revision))
            .build(),
    ))
}

fn confirm_body(
    request: Option<&str>,
    revision: Option<i64>,
    confirm: bool,
    quote: Option<&str>,
) -> Value {
    let mut input = json!({"request": request, "confirm": confirm});
    if let Some(revision) = revision {
        input["revision"] = json!(revision);
    }
    if let Some(quote) = quote {
        input["quote"] = json!(quote);
    }
    input
}

async fn previewed(
    http: &Http,
    space: &Space,
    (goal, request, quote): (&str, Option<&str>, Option<&str>),
) -> Result<Previewed> {
    let input = confirm_body(request, None, false, quote);
    let result = http
        .authorized_without_key(
            &space.session,
            Method::POST,
            &space.path(&[GOALS, goal, "confirm"])?,
            Some(&input),
        )
        .await;
    match result {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Ok(Previewed::Ready(body["preview"].clone()))
        }
        Err(error) => Err(error),
        Ok(body) if body["outcome"] == OUTCOME_WAITING => Ok(Previewed::Waiting(body)),
        Ok(_) => Err(invalid_response()),
    }
}

/// Lists each check with what it rests on, then what confirming does.
fn print_confirm_preview(preview: &Value, mode: OutputMode, yes: bool) -> Result<()> {
    if matches!(mode, OutputMode::Json) {
        if yes || io::stdin().is_terminal() {
            writeln!(io::stderr().lock(), "{}", json!({"preview": preview}))?;
        }
        return Ok(());
    }
    let mut lines = Vec::new();
    for check in preview[0]["checks"].as_array().into_iter().flatten() {
        lines.push(format!(
            "{} · {} · {}",
            display_value(&check["key"]),
            attributed_text(&check["wording"]),
            display_value(&check["state_line"])
        ));
        lines.push(format!("  {}", display_value(&check["source"])));
        for evidence in check["evidence"].as_array().into_iter().flatten() {
            let mut line = format!("  {}", display_value(&evidence["label"]));
            if let Some(attached) = evidence["attached"].as_str() {
                line.push_str(&format!(" · {attached}"));
            }
            lines.push(line);
        }
        if let Some(claim) = check["corroboration"].as_str() {
            lines.push(format!("  {claim}"));
        }
    }
    let effects: Vec<_> = preview[0]["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !effects.is_empty() {
        lines.push(format!("{}.", effects.join(", ")));
    }
    let mut stdout = io::stdout().lock();
    for line in lines {
        writeln!(stdout, "{}", output::safe(&line))?;
    }
    Ok(())
}

/// Answers that a goal isn't reached yet.
pub(super) async fn not_yet(
    (space, goal): (&Space, &str),
    request: Option<&str>,
    (reason, check, quote, revision): (&str, Option<&str>, Option<&str>, Option<i64>),
) -> Result<Outcome> {
    let store = &space.session.store;
    let http = Http::for_session(&space.session)?;
    let (space, target) = match WriteKey::saved_target(store, &space.session.sign_in).await? {
        Some(target) => (space.clone(), target),
        None => observe_goal_revision(&http, space, (goal, "not-yet"), (revision, request)).await?,
    };
    send_not_yet(&http, &space, (target, request), (reason, check, quote)).await
}

/// Resends a saved Not yet write using its bound path and request ID.
pub(super) async fn not_yet_saved(
    session: &Session,
    target: WriteTarget,
    (reason, check, quote): (&str, Option<&str>, Option<&str>),
) -> Result<Outcome> {
    let http = Http::for_session(session)?;
    let space = Space {
        session: session.clone(),
        slug: String::new(),
        id: None,
    };
    send_not_yet(&http, &space, (target, None), (reason, check, quote)).await
}

async fn send_not_yet(
    http: &Http,
    space: &Space,
    (target, request): (WriteTarget, Option<&str>),
    (reason, check, quote): (&str, Option<&str>, Option<&str>),
) -> Result<Outcome> {
    let store = &space.session.store;
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let bound = write.bind_target(store, target.clone()).await?;
    if bound.id != target.id || bound.version != target.version {
        return Err(bound_elsewhere());
    }
    let result = async {
        let path = goal_target_path(space, &target, "not-yet")?;
        let request = target.label.as_deref().or(request);
        let mut input = revision_input(
            json!({"request": request, "reason": reason}),
            target.version,
        );
        if let Some(check) = check {
            input["check"] = json!(check);
        }
        if let Some(quote) = quote {
            input["quote"] = json!(quote);
        }
        let body = http
            .keyed_decision(&space.session, &path, &input, &write)
            .await?;
        if let Some(receipt) = Outcome::recovered_decision(&body) {
            return Ok(receipt);
        }
        if body["outcome"] == OUTCOME_WAITING {
            let line = body["detail"]
                .as_str()
                .ok_or_else(invalid_response)?
                .to_owned();
            return Ok(Outcome::sentence(body, line));
        }
        let mut lines = vec![record_line(&body)];
        lines.extend(not_yet_line(&body));
        Ok(goal_outcome(body, lines))
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

fn not_yet_line(body: &Value) -> Option<String> {
    let words = body["confirmation"]["not_yet"]["words"].as_str()?;
    Some(words.to_owned())
}

fn goal_outcome(body: Value, lines: Vec<String>) -> Outcome {
    Outcome::new(body, GoalLines::builder().lines(lines).build())
}

async fn pursuit_write(
    store: &Store,
    target: &GoalReference,
    verb: &str,
    request: Option<&Value>,
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let path = space.path(&[GOALS, &goal, verb])?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::POST, &path, request)
        .await?;
    if verb == "bind" {
        let text = format!(
            "{}\n{}",
            display_value(&body["goal_mode"]["words"]),
            display_value(&body["bearings"]["text"])
        );
        return Ok(Outcome::text(body, text));
    }
    let mut lines = vec![record_line(&body)];
    lines.extend(pursuit_line(&body));
    if verb == "join" {
        lines.extend(verifier_lines(&body));
    }
    if verb == "pursue" {
        if let Some(text) = body["outline"]["text"].as_str() {
            lines.extend(text.lines().map(str::to_owned));
        }
        if let Some(progress) = body["plan"]["progress_words"].as_str() {
            lines.push(progress.to_owned());
        }
        if let Some(say) = body["say"].as_str() {
            lines.push(say.to_owned());
        }
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn check(store: &Store, options: GoalCheck) -> Result<Outcome> {
    let (space, goal) = goal_named(store, &options.target).await?;
    let reading = match &options.reading {
        Some(text) => {
            let (value, unit) = measurement(text)?;
            Some(json!({"value": value, "unit": (!unit.is_empty()).then_some(unit)}))
        }
        None => None,
    };
    let verdict = match (options.pass, options.fail) {
        (true, _) => Some("pass"),
        (_, true) => Some("fail"),
        _ => None,
    };
    let request = json!({"verdict": verdict, "reading": reading, "evidence": options.evidence,
        "note": options.note, "wording_version": options.wording_version});
    let path = space.path(&[GOALS, &goal, "checks", &options.check, "findings"])?;
    let body = if let Some(file_path) = options.file {
        if matches!(space.session.sign_in.credential, Credential::Agent(_)) {
            return Err(Failure::server(json!({
                "code": VALIDATION_FAILED,
                "detail": "Only a person can attach a file.",
                "errors": [{"field": "file", "code": "invalid", "detail": "Only a person can attach a file."}],
                "status": 422,
                "exit_code": USAGE_EXIT,
            })));
        }
        check_with_file(&space, (&goal, &options.check), &file_path, request).await?
    } else {
        Http::for_session(&space.session)?
            .authorized(&space.session, Method::POST, &path, Some(&request))
            .await?
    };
    let mut lines = vec![display_value(&body["say"])];
    if let Some(next) = body["next"].as_str() {
        lines.push(format!("Next: {next}"));
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn check_with_file(
    space: &Space,
    (goal, check): (&str, &str),
    file_path: &Path,
    mut request: Value,
) -> Result<Value> {
    check_upload_path(file_path)?;
    let store = &space.session.store;
    space.session.sign_in.ensure_limits(store).await?;
    let inline_limit = space.session.sign_in.limits().inline_upload;
    let prepared = prepare_upload(file_path, inline_limit)?;
    request["file"] = file_start_body(&prepared);
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin_with_target_and_digest(
        store,
        &space.session.sign_in,
        Some(&prepared.digest),
    )
    .await?;
    let result = async {
        let target = resolve_check_target(&http, space, store, &write, (goal, check)).await?;
        let path = target.path.as_deref().ok_or_else(invalid_response)?;
        let start_answer = http
            .authorized_write(&space.session, (Method::POST, path), &request, &write)
            .await?;
        complete_upload(space, &http, &prepared, file_path, start_answer).await
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    result
}

async fn resolve_check_target(
    http: &Http,
    space: &Space,
    store: &Store,
    write: &WriteKey,
    (goal, check): (&str, &str),
) -> Result<WriteTarget> {
    if let Some(target) = write.target(store).await? {
        return Ok(target);
    }
    let current = http
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[GOALS, goal])?,
            None,
        )
        .await?;
    let namespace_id = space
        .session
        .sign_in
        .namespace_id()
        .ok_or_else(invalid_response)?;
    let space_id = current["space"]["id"]
        .as_str()
        .ok_or_else(invalid_response)?;
    let goal_id = current["id"].as_str().ok_or_else(invalid_response)?;
    let checks = current["terms"]["checks"]
        .as_array()
        .ok_or_else(invalid_response)?;
    let Some(check_id) = checks
        .iter()
        .find(|entry| entry["key"].as_str() == Some(check) || entry["id"].as_str() == Some(check))
        .and_then(|entry| entry["id"].as_str())
    else {
        return Err(Failure::not_found());
    };
    let uuid = Uuid::parse_str(check_id).map_err(|_| invalid_response())?;
    let path = format!(
        "/v1/namespaces/{namespace_id}/spaces/{space_id}/goals/{goal_id}/checks/{check_id}/findings"
    );
    write
        .bind_target(
            store,
            WriteTarget::builder().id(uuid).path(Some(path)).build(),
        )
        .await
}

async fn round(store: &Store, options: GoalRound) -> Result<Outcome> {
    let (mut request, digest) = match options.body_file {
        Some(path) => content::read_json_object(&path, "Give the round body as a JSON object.")?,
        None => (serde_json::Map::new(), None),
    };
    request.insert("headline".to_owned(), json!(options.headline));
    if let Some(spend) = super::spend::report(options.spend) {
        request.insert("spend".to_owned(), spend);
    }
    let (space, goal) = goal_named(store, &options.target).await?;
    let path = space.path(&[GOALS, &goal, "rounds"])?;
    let body = super::spend::send(
        &space.session,
        (Method::POST, &path),
        Value::Object(request),
        digest.as_deref(),
    )
    .await?;
    let mut lines = vec![format!("Round {}", display_value(&body["number"]))];
    for item in body["findings"].as_array().into_iter().flatten() {
        lines.push(display_value(&item["say"]));
    }
    if let Some(next) = body["next"].as_str() {
        lines.push(format!("Next: {next}"));
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn plan(store: &Store, options: GoalPlan) -> Result<Outcome> {
    let text = content::read_source(&options.body_file)?;
    let mut request = serde_json::from_str::<serde_json::Map<String, Value>>(&text)
        .map_err(|_| usage("Give the plan body as a JSON object."))?;
    request.insert("reason".to_owned(), json!(options.reason));
    let (space, goal) = goal_named(store, &options.target).await?;
    let path = space.path(&[GOALS, &goal, "plan", "revisions"])?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &path,
            Some(&Value::Object(request)),
        )
        .await?;
    let mut lines = vec![display_value(&body["say"])];
    if let Some(words) = body["diff"]["words"]
        .as_str()
        .filter(|words| !words.is_empty())
    {
        lines.push(words.to_owned());
    }
    if let Some(progress) = body["plan"]["progress_words"].as_str() {
        lines.push(progress.to_owned());
    }
    if let Some(next) = body["next"].as_str() {
        lines.push(format!("Next: {next}"));
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

/// Who pursues the goal, or else why the last agent stopped.
fn pursuit_line(body: &Value) -> Option<String> {
    body["pursuer"]["words"]
        .as_str()
        .or_else(|| body["released"]["words"].as_str())
        .map(str::to_owned)
}

/// Who verifies the goal, one agent a line.
fn verifier_lines(body: &Value) -> Vec<String> {
    let verifiers = body["verifiers"].as_array().into_iter().flatten();
    verifiers
        .map(|verifier| {
            let mut agent = display_value(&verifier["agent"]["name"]);
            if let Some(vendor) = verifier["agent"]["vendor"]
                .as_str()
                .and_then(|vendor| tool_beside(&agent, vendor))
            {
                agent = format!("{agent} ({vendor})");
            }
            let since = display_value(&verifier["since"]);
            let day = DateTime::parse_from_rfc3339(&since)
                .map_or(since, |at| at.format("%b %-d").to_string());
            format!(
                "{agent} · verifying {} since {day}",
                display_value(&body["key"])
            )
        })
        .collect()
}

fn terms_outcome(body: Value, attribution: Option<&str>) -> Outcome {
    let lines = vec![record_line(&body), terms_line(&body, attribution)];
    Outcome::new(body, GoalLines::builder().lines(lines).build())
}

fn terms_line(body: &Value, attribution: Option<&str>) -> String {
    let terms = &body["terms"];
    let mut line = format!("Terms v{}", display_value(&terms["version"]));
    if let Some(attribution) = attribution {
        line.push_str(&format!(
            " · {attribution} by {} · {}",
            person_name(
                &terms["made"]["by"]["name"],
                terms["made"]["by"]["former"] == true
            ),
            display_time(&terms["made"]["at"])
        ));
    }
    line
}

async fn member_pages(space: &Space) -> Result<Vec<Value>> {
    let listing = Listing::builder()
        .path(space.path(&[MEMBERS])?)
        .command(String::new())
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let mut page = Page { after: None };
    let mut members = Vec::new();
    loop {
        let body = read_page(&space.session, &page, &listing).await?;
        members.extend(
            body["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|member| member["former"].is_null())
                .map(|member| member["person"].clone()),
        );
        page.after = body["next_cursor"].as_str().map(str::to_owned);
        if page.after.is_none() {
            return Ok(members);
        }
    }
}

async fn list(
    store: &Store,
    supplied: Option<&str>,
    filters: GoalFilters,
    page: Page,
) -> Result<Outcome> {
    let space = match supplied {
        Some(space) => Some(Space::resolve(store, space, GOAL_GROUP).await?),
        None => None,
    };
    let session = match &space {
        Some(space) => space.session.clone(),
        None => resolve_sign_in(store, GOAL_GROUP).await?,
    };
    let query = list_query(space.as_ref(), filters).await?;
    let mut command = format!(
        "goal list --namespace {}",
        output::shell_word(&session.sign_in.slug)
    );
    let (path, columns, fields) = if let Some(space) = &space {
        command.push_str(&format!(" --space {}", space.argument()));
        (
            space.path(&[GOALS])?,
            vec!["Goal", "Title", "Health", "Link"],
            vec!["key", "title", "health", "short_link"],
        )
    } else {
        (
            api_path(&[NAMESPACES, &session.sign_in.namespace, GOALS])?,
            vec!["Space", "Goal", "Title", "Health", "Link"],
            vec!["space", "key", "title", "health", "short_link"],
        )
    };
    for (name, value) in &query {
        command.push_str(&format!(" --{name} {}", output::shell_word(value)));
    }
    let listing = Listing::builder()
        .path(path)
        .command(command)
        .columns(columns)
        .fields(fields)
        .query(query)
        .display_field(goal_field as fn(&Value, &str) -> String)
        .build();
    let body = read_page(&session, &page, &listing).await?;
    let mut outcome = page_outcome(&listing, &body)?;
    if let Some(empty) = body["empty"].as_str() {
        outcome.human = Outcome::plain(empty.to_owned()).human;
        if body["can_set"] == true {
            outcome = outcome.with_human_footer("Set one with lorebay goal set.".into());
        }
    }
    Ok(outcome)
}

async fn list_query(
    space: Option<&Space>,
    filters: GoalFilters,
) -> Result<Vec<(&'static str, String)>> {
    if space.is_none()
        && let Some(owner) = filters.owner.as_deref()
        && Uuid::parse_str(owner).is_err()
        && !valid_username(owner)
    {
        return Err(usage(
            "Use an owner username or ID. Add --space to resolve a display name.",
        ));
    }
    let mut query = Vec::new();
    for (name, value) in [
        ("view", filters.view),
        ("state", filters.state),
        ("health", filters.health),
        ("owner", filters.owner),
        ("pursuer", filters.pursuer),
        ("order", filters.order),
    ] {
        if let Some(mut value) = value {
            if name == "owner"
                && let Some(space) = &space
            {
                value = People::builder().build().resolve(space, &value).await?;
            }
            query.push((name, value));
        }
    }
    Ok(query)
}

async fn set(store: &Store, options: GoalSet, matches: &ArgMatches) -> Result<Outcome> {
    set_goal_input(store, options, matches, GoalCreation::Set).await
}

#[derive(Clone, Debug)]
enum GoalCreation {
    Proposed(Vec<String>),
    Set,
}

async fn set_goal_input(
    store: &Store,
    options: GoalSet,
    matches: &ArgMatches,
    creation: GoalCreation,
) -> Result<Outcome> {
    if let Some(due) = &options.due {
        parse_due(due)?;
    }
    let budget = options.budget.as_deref().map(parse_budget).transpose()?;
    let space = Space::required(store, options.space.as_deref(), GOAL_GROUP).await?;
    let mut people = People::builder().build();
    let mut checks = checks(matches)?;
    bind_people(&space, &mut people, &mut checks, "decider").await?;
    let mut gates = gates(matches)?;
    bind_people(&space, &mut people, &mut gates, "person").await?;
    let generated_title = options.title.is_none();
    space.session.sign_in.ensure_limits(store).await?;
    let title_limit = space.session.sign_in.limits().title_max_chars;
    let title = options
        .title
        .unwrap_or_else(|| outcome_title(&options.outcome, title_limit));
    let mut request = json!({"title": title, "outcome": options.outcome, "due": options.due,
        "constraints": options.constraints, "cadence": options.cadence, "budget": budget,
        "checks": checks, "gates": gates});
    if let Some(period) = &options.period {
        request["period"] = json!(period);
    }
    if let Some(to) = options.offer_to {
        request["offer_to"] = json!(people.resolve(&space, &to).await?);
    }
    if let GoalCreation::Proposed(inferred) = &creation {
        prepare_proposal(&mut request, inferred, generated_title, title_limit)?;
    }
    let path = space.path(if matches!(creation, GoalCreation::Proposed(_)) {
        &[GOALS, "propose"]
    } else {
        &[GOALS]
    })?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::POST, &path, Some(&request))
        .await?;
    let slug = body["space"]["slug"].as_str().unwrap_or(&space.slug);
    let mut lines = vec![
        record_line(&body),
        format!(
            "Work on {} in {slug}: {}",
            display_value(&body["key"]),
            display_value(&body["short_link"])
        ),
    ];
    if matches!(creation, GoalCreation::Proposed(_)) {
        lines = goal_lines(&body);
    } else {
        let checks = body["terms"]["checks"].as_array().into_iter().flatten();
        let targets: Vec<_> = checks.filter(|check| check["target"].is_object()).collect();
        lines.extend(check_lines(&json!({ "checks": targets }), false));
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn bind_people(
    space: &Space,
    people: &mut People,
    items: &mut [Value],
    field: &str,
) -> Result<()> {
    for item in items {
        if let Some(text) = item[field].as_str() {
            item[field] = json!(people.resolve(space, text).await?);
        }
    }
    Ok(())
}

fn positioned(matches: &ArgMatches, names: &[&str]) -> Vec<(usize, String, String)> {
    let mut values: Vec<_> = names
        .iter()
        .flat_map(|name| {
            matches
                .indices_of(name)
                .into_iter()
                .flatten()
                .zip(matches.get_many::<String>(name).into_iter().flatten())
                .map(|(index, value)| (index, (*name).to_owned(), value.clone()))
        })
        .collect();
    values.sort_by_key(|(index, _, _)| *index);
    values
}

fn bind_to_preceding(
    matches: &ArgMatches,
    flag: &str,
    preceding: &[&str],
) -> Result<Vec<(usize, String)>> {
    let parents = positioned(matches, preceding);
    positioned(matches, &[flag])
        .into_iter()
        .map(|(index, _, value)| {
            parents
                .iter()
                .rposition(|(parent, _, _)| *parent < index)
                .map(|parent| (parent, value))
                .ok_or_else(|| {
                    usage(format!(
                        "Give --{flag} after {}.",
                        preceding
                            .iter()
                            .map(|name| format!("--{name}"))
                            .collect::<Vec<_>>()
                            .join(" or ")
                    ))
                })
        })
        .collect()
}

fn checks(matches: &ArgMatches) -> Result<Vec<Value>> {
    let mut checks = positioned(matches, &["check", "target"])
        .into_iter()
        .map(|(_, kind, value)| {
            if kind == "target" {
                Ok(json!({"kind": "target", "target": parse_target(&value)?}))
            } else {
                Ok(json!({"wording": value, "kind": "pass_fail"}))
            }
        })
        .collect::<Result<Vec<_>>>()?;
    for flag in ["decided-by", "evidence"] {
        for (index, value) in bind_to_preceding(matches, flag, &["check", "target"])? {
            check_flag(&mut checks[index], flag, &value)?;
        }
    }
    Ok(checks)
}

fn gates(matches: &ArgMatches) -> Result<Vec<Value>> {
    let mut gates: Vec<_> = positioned(matches, &["gate"])
        .into_iter()
        .map(|(_, _, wording)| json!({"wording": wording}))
        .collect();
    for (index, value) in bind_to_preceding(matches, "person", &["gate"])? {
        gates[index]["person"] = json!(value);
    }
    if gates.iter().any(|gate| gate["person"].is_null()) {
        return Err(usage("Give --person after each --gate."));
    }
    Ok(gates)
}

fn parse_due(text: &str) -> Result<()> {
    parse_date(text)
        .map(|_| ())
        .ok_or_else(|| usage("Give the due date as YYYY-MM-DD."))
}

fn parse_budget(text: &str) -> Result<Value> {
    let invalid = || usage("Give the budget with its unit, such as --budget \"400 usd\".");
    let (amount, unit) = if let Some(amount) = text.strip_prefix('$') {
        (amount.trim(), "usd")
    } else {
        text.trim()
            .split_once(char::is_whitespace)
            .map(|(amount, unit)| (amount, unit.trim()))
            .ok_or_else(invalid)?
    };
    if unit.is_empty() {
        return Err(invalid());
    }
    Ok(json!({"amount": finite(amount)?, "unit": unit, "words": text}))
}

fn finite(text: &str) -> Result<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| usage("Give a finite number for the amount or measurement."))
}

fn parse_target(text: &str) -> Result<Value> {
    let (index, direction, marker) = [("at_most", " at most "), ("at_least", " at least ")]
        .into_iter()
        .filter_map(|(direction, marker)| {
            text.rfind(marker).map(|index| (index, direction, marker))
        })
        .max_by_key(|(index, _, _)| *index)
        .ok_or_else(|| {
            usage("Give the target as name at most/at least number unit from baseline [unit].")
        })?;
    let name = text[..index].trim();
    let (threshold, baseline) = text[index + marker.len()..]
        .rsplit_once(" from ")
        .ok_or_else(|| {
            usage("Give the target's baseline, such as \"Load time at most 120 ms from 180 ms\".")
        })?;
    let (target, unit) = measurement(threshold)?;
    let (baseline, baseline_unit) = measurement(baseline)?;
    if name.is_empty() || unit.is_empty() {
        return Err(usage("Give the target's name and unit."));
    }
    Ok(
        json!({"name": name, "unit": unit, "direction": direction, "target": target,
        "baseline": baseline, "baseline_unit": if baseline_unit.is_empty() { None } else { Some(baseline_unit) }}),
    )
}

fn measurement(text: &str) -> Result<(f64, &str)> {
    let text = text.trim();
    let (number, unit) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    Ok((finite(number)?, unit.trim()))
}

fn outcome_title(text: &str, max_chars: usize) -> String {
    let text = text.trim();
    let mut title: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars
        && text
            .chars()
            .nth(max_chars)
            .is_some_and(|ch| !ch.is_whitespace())
        && let Some(boundary) = title.rfind(char::is_whitespace)
    {
        title.truncate(boundary);
    }
    title.trim_end().to_owned()
}

fn goal_field(item: &Value, field: &str) -> String {
    match field {
        "space" => display_value(&item["space"]["slug"]),
        "health" => health_line(&item["health"]),
        _ => display_value(&item[field]),
    }
}

fn state_words(state: &str) -> String {
    let text = state.replace('_', " ");
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn record_line(body: &Value) -> String {
    let state = if body["state"] == "dropped" {
        format!("Dropped: '{}'", display_value(&body["finished"]["reason"]))
    } else {
        state_words(body["state"].as_str().unwrap_or_default())
    };
    format!(
        "{} · {} · {} · {}",
        display_value(&body["key"]),
        display_value(&body["title"]),
        state,
        display_value(&body["short_link"])
    )
}

pub(super) fn attributed_text(value: &Value) -> String {
    value["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(
            |part| match (part["quoted"].as_str(), part["inferred"].as_str()) {
                (Some(quoted), _) => escape_markers(quoted),
                (_, Some(inferred)) => format!("[inferred: {}]", escape_markers(inferred)),
                _ => String::new(),
            },
        )
        .collect::<Vec<_>>()
        .join("")
}

pub(super) fn goal_lines(body: &Value) -> Vec<String> {
    let terms = &body["terms"];
    let mut lines = vec![record_line(body), terms_line(body, Some("made"))];
    proposal_lines(body, &mut lines);
    lines.push(attributed_text(&terms["outcome"]));
    if !terms["constraints"].is_null() {
        lines.push(attributed_text(&terms["constraints"]));
    }
    if let Some(due) = terms["deadline"].as_str() {
        lines.push(format!("Due {due}"));
    }
    lines.push(format!("Cadence {}", display_value(&terms["cadence"])));
    lines.extend(body["spend"]["words"].as_str().map(str::to_owned));
    if !terms["budget"].is_null() {
        lines.push(attributed_text(&terms["budget"]["words"]));
    }
    lines.extend(check_lines(terms, body["proposed"].is_object()));
    lines.extend(gate_lines(body));
    // A proposed goal's health reason is the proposal's credit, which is printed above.
    if body["proposed"]["words"].is_null() || body["health"]["health"] != "proposed" {
        lines.push(health_line(&body["health"]));
    }
    for fired in body["health"]["fired"].as_array().into_iter().flatten() {
        lines.push(health_line(fired));
    }
    lines.extend(
        body["waiting"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["seen"].as_str())
            .map(str::to_owned),
    );
    lines.extend(not_yet_line(body));
    lines.extend(pursuit_line(body));
    if !body["doing_now"].is_null() {
        lines.push(format!(
            "Doing now: {} ({})",
            display_value(&body["doing_now"]["headline"]),
            display_value(&body["doing_now"]["age"])
        ));
    }
    lines.extend(verifier_lines(body));
    if !body["passed_on"].is_null() {
        lines.push(display_value(&body["passed_on"]["words"]));
    }
    if !body["finished"].is_null() {
        let finished = &body["finished"];
        lines.push(format!(
            "Finished by {} · {}",
            person_name(&finished["by"]["name"], finished["by"]["former"] == true),
            display_time(&finished["at"])
        ));
        if let Some(reason) = finished["reason"].as_str() {
            lines.push(reason.to_owned());
        }
    }
    lines.extend(work_lines(&body["work"]));
    for suggestion in body["suggestions"].as_array().into_iter().flatten() {
        lines.push(super::tasks::suggestion_line(suggestion));
    }
    lines
}

async fn suggest(store: &Store, options: GoalSuggestOptions) -> Result<Outcome> {
    let words = super::tasks::read_suggestion_words(options.words)?;
    let anchors = super::tasks::parse_suggestion_anchors(options.on)?;
    let (space, goal) = goal_named(
        store,
        &GoalReference {
            goal: options.goal,
            space: options.space,
        },
    )
    .await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[GOALS, &goal, "suggestions"])?,
            Some(&json!({"words": words, "on": anchors})),
        )
        .await?;
    let line = super::tasks::suggestion_line(&body);
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(vec![line]).build(),
    ))
}

fn work_lines(work: &Value) -> Vec<String> {
    let counts = &work["counts"];
    let mut parts = Vec::new();
    for state in [
        "planned", "working", "waiting", "done", "failed", "canceled",
    ] {
        if let Some(count) = counts[state].as_u64().filter(|&n| n > 0) {
            parts.push(format!("{count} {state}"));
        }
    }
    let questions = work["questions"].as_array().map_or(&[][..], Vec::as_slice);
    let results = work["results"].as_array().map_or(&[][..], Vec::as_slice);
    if parts.is_empty() && questions.is_empty() && results.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    if !parts.is_empty() {
        lines.push(format!("Work · {}", parts.join(" · ")));
    }
    for question in questions {
        if let Some(say) = output::notice_say(question) {
            lines.push(say.to_owned());
            continue;
        }
        lines.push(format!(
            "{} · {}",
            display_value(&question["key"]),
            display_value(&question["title"])
        ));
    }
    for result in results {
        lines.push(format!(
            "{} · {} · {}",
            display_value(&result["key"]),
            display_value(&result["title"]),
            display_value(&result["review"])
        ));
    }
    lines
}

fn no_agent_lines(body: &Value, space: &Space, lines: &mut Vec<String>) {
    let no_agent = &body["no_agent"];
    if no_agent.is_null() {
        return;
    }
    lines.push(display_value(&no_agent["line"]));
    if !no_agent["prompt"].is_null() {
        lines.push(format!(
            "{} {}",
            display_value(&no_agent["prompt"]["words"]),
            display_value(&no_agent["prompt"]["short_link"])
        ));
    }
    lines.extend(
        no_agent["read_only"]
            .as_array()
            .into_iter()
            .flatten()
            .map(display_value),
    );
    if no_agent["needs_connect"] == true {
        lines.push(format!(
            "Run lorebay space join-prompt {}/{} to connect an agent.",
            space.session.sign_in.slug,
            body["space"]["slug"].as_str().unwrap_or(&space.slug)
        ));
    }
}

fn usage(text: impl Into<String>) -> Failure {
    Failure::local(CLI_USAGE, text)
}

pub(super) fn mark_proposal(body: &mut Value) {
    for key in ["outcome", "constraints"] {
        if let Some(value) = body.get_mut(key) {
            mark_field(value);
        }
    }
    if body["budget"].is_object() {
        mark_field(&mut body["budget"]["words"]);
    }
    for check in body
        .get_mut("checks")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for key in ["wording", "evidence_needed"] {
            if let Some(value) = check.get_mut(key) {
                mark_field(value);
            }
        }
    }
    for gate in body
        .get_mut("gates")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        mark_field(&mut gate["wording"]);
    }
}

fn mark_field(value: &mut Value) {
    if let Some(text) = value.as_str() {
        *value = json!({"parts":[{"quoted":text}]});
    }
}

pub(super) async fn decide_proposal(
    (space, goal): (&Space, &str),
    (request, mark): (Option<&str>, Option<&str>),
    (action, version, reason, quote): (&str, Option<i64>, Option<&str>, Option<&str>),
    (edit, (mode, no_wait)): (Option<Value>, (OutputMode, bool)),
) -> Result<Outcome> {
    let store = &space.session.store;
    let current = if WriteKey::saved_target(store, &space.session.sign_in)
        .await?
        .is_some()
    {
        None
    } else {
        let current = proposal_request(space, goal, request).await?;
        if let Some(preview) = person_requests::verify_proposal_read(
            &space.session,
            &current,
            request.unwrap_or(goal),
            (mark, None),
            (action, mode),
        )
        .await?
        {
            return Ok(preview);
        }
        Some(current)
    };
    let write = WriteKey::begin_with_target(store, &space.session.sign_in).await?;
    let result = async {
        let target = proposal_target(space, current.as_ref(), version, &write).await?;
        let body = proposal_decision_body(&target, edit.as_ref(), reason, quote)?;
        let path = space.path(&[GOALS, &target.id.to_string(), action])?;
        let answer = Http::for_session(&space.session)?
            .keyed_decision(&space.session, &path, &body, &write)
            .await?;
        if let Some(receipt) = Outcome::recovered_decision(&answer) {
            return Ok(receipt);
        }
        if answer["outcome"] == OUTCOME_WAITING {
            return Ok(Outcome::sentence(answer, String::new()));
        }
        let outcome = terms_outcome(answer, None);
        Ok(if action == "approve" {
            outcome.with_human_footer(format!(
                "Approved {} at version {}.",
                target.label.as_deref().unwrap_or("goal proposal"),
                target.version.map_or_else(String::new, |v| v.to_string())
            ))
        } else {
            outcome
        })
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    proposal_decision_outcome(space, result?, (action, no_wait)).await
}

fn proposal_decision_body(
    target: &WriteTarget,
    edit: Option<&Value>,
    reason: Option<&str>,
    quote: Option<&str>,
) -> Result<Value> {
    let mut body = json!({"version":target.version,"request":target.request,"quote":quote});
    if let Some(edit) = edit {
        body.as_object_mut()
            .ok_or_else(invalid_response)?
            .extend(edit.as_object().ok_or_else(invalid_response)?.clone());
    }
    if let Some(reason) = reason {
        body["reason"] = json!(reason);
    }
    Ok(body)
}

async fn proposal_decision_outcome(
    space: &Space,
    outcome: Outcome,
    (action, no_wait): (&str, bool),
) -> Result<Outcome> {
    if outcome.body["outcome"] == OUTCOME_WAITING {
        if action == "approve"
            && outcome.body["destination"].is_string()
            && outcome.body["needs_click"] != true
        {
            return person_requests::hand_off_goal_step_up(&space.session, outcome.body, no_wait)
                .await;
        }
        let line = outcome.body["detail"]
            .as_str()
            .ok_or_else(invalid_response)?
            .to_owned();
        return Ok(Outcome::sentence(outcome.body, line));
    }
    Ok(outcome)
}

fn escape_markers(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

async fn proposal_target(
    space: &Space,
    current: Option<&Value>,
    version: Option<i64>,
    write: &WriteKey,
) -> Result<WriteTarget> {
    let store = &space.session.store;
    if let Some(target) = write.target(store).await? {
        if target.request.is_none() {
            return Err(usage(
                "This saved goal decision has no request ID. Review its request before deciding again.",
            ));
        }
        return Ok(target);
    }
    let current = current.ok_or_else(invalid_response)?;
    let (request, current_version) =
        person_requests::goal_proposal_review(current).ok_or_else(invalid_response)?;
    let id = current["target"]["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    write
        .bind_target(
            store,
            WriteTarget::builder()
                .id(id)
                .version(Some(version.unwrap_or(current_version)))
                .request(Some(request))
                .label(Some(person_requests::goal_approval_subject(current)))
                .build(),
        )
        .await
}

fn mark_inferred(body: &mut Value, field: &str) -> Result<()> {
    let pointer = match field {
        "outcome" => "/outcome".to_owned(),
        "constraints" => "/constraints".to_owned(),
        "budget" => "/budget/words".to_owned(),
        _ => {
            let (kind, number) = field
                .split_once(':')
                .ok_or_else(|| usage("Name an inferred field, such as outcome or check:2."))?;
            let index = number
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or_else(|| usage("Use a positive inferred field number."))?;
            match kind {
                "check" => format!("/checks/{index}/wording"),
                "evidence" => format!("/checks/{index}/evidence_needed"),
                "gate" => format!("/gates/{index}/wording"),
                _ => {
                    return Err(usage(
                        "Use outcome, constraints, budget, check:N, evidence:N, or gate:N.",
                    ));
                }
            }
        }
    };
    let value = body
        .pointer_mut(&pointer)
        .filter(|v| v.is_object())
        .ok_or_else(|| usage(format!("The proposal has no {field} text.")))?;
    for part in value["parts"].as_array_mut().into_iter().flatten() {
        if let Some(quoted) = part.as_object_mut().and_then(|p| p.remove("quoted")) {
            part["inferred"] = quoted;
        }
    }
    Ok(())
}

fn prepare_proposal(
    request: &mut Value,
    inferred: &[String],
    generated_title: bool,
    title_limit: usize,
) -> Result<()> {
    mark_proposal(request);
    for field in inferred {
        mark_inferred(request, field)?;
    }
    if generated_title {
        let words = request["outcome"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["quoted"].as_str().or_else(|| p["inferred"].as_str()))
            .collect::<String>();
        request["title"] = json!(outcome_title(&words, title_limit));
    }
    Ok(())
}

fn proposal_lines(body: &Value, lines: &mut Vec<String>) {
    if let Some(say) = output::notice_say(&body["proposed"]) {
        lines.push(say.to_owned());
        return;
    }
    if let Some(words) = body["proposed"]["words"].as_str() {
        lines.push(format!(
            "{words} · proposal v{} · {}",
            display_value(&body["proposed"]["version"]),
            display_value(&body["proposed"]["request"]["key"])
        ));
        if let Some(words) = body["proposed"]["not_started"].as_str() {
            lines.push(words.into());
        }
    }
}

async fn context_read(
    store: &Store,
    target: &GoalReference,
    verb: &str,
    part: Option<i64>,
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let mut path = space.path(&[GOALS, &goal, verb])?;
    if let Some(part) = part {
        path.push_str(&format!("?part={part}"));
    }
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &path, None)
        .await?;
    let text = display_value(&body["text"]);
    Ok(Outcome::text(body, text))
}

async fn bind_mode(store: &Store, target: &GoalReference, mode: &str) -> Result<Outcome> {
    let body = json!({"goal_mode":mode});
    pursuit_write(store, target, "bind", Some(&body)).await
}

async fn spend(store: &Store, options: GoalSpendOptions) -> Result<Outcome> {
    let (space, goal) = goal_named(store, &options.target).await?;
    let path = space.path(&[GOALS, &goal, "spend-reports"])?;
    let mut request = json!({"period": options.spend_period, "period_amount": options.spend_period_amount, "unsplit": options.spend_unsplit, "amount": options.amount, "unit":options.unit, "basis":options.basis});
    if let Some(as_of) = options.as_of {
        request["as_of"] = json!(as_of);
    }
    let body = super::spend::send(&space.session, (Method::POST, &path), request, None).await?;
    let mut lines = vec![format!(
        "Spend {} {} · {}",
        display_value(&body["amount"]),
        display_value(&body["unit"]),
        display_value(&body["basis"])
    )];
    if let Some(next) = body["next"].as_str() {
        lines.push(format!("Next: {next}"));
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

async fn propose(store: &Store, options: GoalPropose, matches: &ArgMatches) -> Result<Outcome> {
    if options.reference.is_some() {
        return propose_change(store, options, matches).await;
    }
    let input = GoalSet {
        offer_to: None,
        space: options.space,
        outcome: options
            .outcome
            .ok_or_else(|| usage("A new goal needs --outcome."))?,
        due: Some(
            options
                .due
                .ok_or_else(|| usage("A new goal needs --due."))?,
        ),
        period: None,
        title: options.title,
        constraints: options.constraints,
        cadence: options.cadence,
        budget: options.budget,
        check: options.check,
        target: options.target,
        decided_by: options.decided_by,
        evidence: options.evidence,
        gate: options.gate,
        person: options.person,
    };
    set_goal_input(
        store,
        input,
        matches,
        GoalCreation::Proposed(options.inferred),
    )
    .await
}

async fn propose_change(
    store: &Store,
    options: GoalPropose,
    matches: &ArgMatches,
) -> Result<Outcome> {
    let target = GoalReference {
        goal: options.reference.clone().ok_or_else(invalid_response)?,
        space: options.space.clone(),
    };
    let (space, goal) = goal_named(store, &target).await?;
    let change = change_from_proposal(&options, target);
    let mut request = change_body(&change.edit)?;
    let mut checks = changed_checks(matches)?;
    let mut people = People::builder().build();
    bind_people(&space, &mut people, &mut checks, "decider").await?;
    request["checks"] = json!(checks);
    request["rationale"] = json!(
        options
            .rationale
            .ok_or_else(|| usage("A change proposal needs --rationale."))?
    );
    if let Some(reason) = options.drop {
        request["drop"] = json!(reason);
    }
    let mut gates = gates(matches)?;
    if gates.len() > 1 {
        return Err(usage("Propose one ask-first gate at a time."));
    }
    bind_people(&space, &mut people, &mut gates, "person").await?;
    request["gates"] = json!(gates);
    mark_proposal(&mut request);
    for field in &options.inferred {
        mark_inferred(&mut request, field)?;
    }
    let gates = request
        .as_object_mut()
        .ok_or_else(invalid_response)?
        .remove("gates")
        .unwrap_or(Value::Null);
    if let Some(gate) = gates.as_array().and_then(|g| g.first()) {
        request["gate"] = gate.clone();
    }
    let body = if let Some(version) = options.version {
        request["version"] = json!(version);
        Http::for_session(&space.session)?
            .authorized(
                &space.session,
                Method::POST,
                &space.path(&[GOALS, &goal, "changes"])?,
                Some(&request),
            )
            .await?
    } else {
        change_current(&space, &goal, request, (Method::POST, Some("changes"))).await?
    };
    Ok(terms_outcome(body, Some("proposed")))
}

fn change_from_proposal(options: &GoalPropose, target: GoalReference) -> GoalChange {
    GoalChange {
        target_goal: target,
        version: options.version,
        edit: GoalEditOptions {
            title: options.title.clone(),
            outcome: options.outcome.clone(),
            constraints: options.constraints.clone(),
            due: options.due.clone(),
            cadence: options.cadence.clone(),
            budget: options.budget.clone(),
            no_budget: options.no_budget,
            check: options.check.clone(),
            target: options.target.clone(),
            edit_check: options.edit_check.clone(),
            wording: options.wording.clone(),
            kind: options.kind.clone(),
            decided_by: options.decided_by.clone(),
            evidence: options.evidence.clone(),
            remove: options.remove.clone(),
        },
    }
}

async fn proposal_request(space: &Space, goal: &str, request: Option<&str>) -> Result<Value> {
    let http = Http::for_session(&space.session)?;
    let request = match request {
        Some(request) => request.to_owned(),
        None => {
            let read = http
                .authorized(
                    &space.session,
                    Method::GET,
                    &space.path(&[GOALS, goal])?,
                    None,
                )
                .await?;
            if let Some(id) = read["proposed"]["request"]["id"].as_str() {
                id.to_owned()
            } else {
                let pending = read["waiting"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r["kind"] == "proposal")
                    .collect::<Vec<_>>();
                let [proposal] = pending.as_slice() else {
                    return Err(usage(
                        "Read one pending goal proposal before deciding it, or use its request.",
                    ));
                };
                proposal["request"]["id"]
                    .as_str()
                    .ok_or_else(invalid_response)?
                    .to_owned()
            }
        }
    };
    http.authorized(
        &space.session,
        Method::GET,
        &space.path(&["requests", &request])?,
        None,
    )
    .await
}

async fn update(store: &Store, options: GoalUpdateOptions) -> Result<Outcome> {
    let (mut request, digest) = match options.body_file {
        Some(path) => content::read_json_object(&path, "Give the update body as a JSON object.")?,
        None => (serde_json::Map::new(), None),
    };
    request.insert("headline".into(), json!(options.headline));
    request.insert("health".into(), json!(options.health));
    request.insert("done".into(), json!(options.done));
    if let Some(reason) = options.stopped {
        request.insert("stopped".into(), json!(reason));
    }
    if let Some(spend) = super::spend::report(options.spend) {
        request.insert("spend".into(), spend);
    }
    let (space, goal) = goal_named(store, &options.target).await?;
    let path = space.path(&[GOALS, &goal, "updates"])?;
    let body = super::spend::send(
        &space.session,
        (Method::POST, &path),
        Value::Object(request),
        digest.as_deref(),
    )
    .await?;
    let mut lines = vec![format!(
        "Update recorded · period {}",
        display_value(&body["period"])
    )];
    let counts = &body["counts"];
    lines.push(format!(
        "{} results · {} tasks ended · {} findings · {} rounds",
        display_value(&counts["results"]),
        display_value(&counts["tasks_ended"]),
        display_value(&counts["findings"]),
        display_value(&counts["rounds"])
    ));
    for rule in body["fired"].as_array().into_iter().flatten() {
        lines.push(health_line(rule));
    }
    if let Some(due) = body["next_update_due"].as_str() {
        lines.push(format!("Next update due {}", display_time(&json!(due))));
    }
    if let Some(next) = body["next"].as_str() {
        lines.push(format!("Next: {next}"));
    }
    Ok(Outcome::new(
        body,
        GoalLines::builder().lines(lines).build(),
    ))
}

pub(super) async fn acknowledge(
    target: (&Space, &str),
    (request, by, quote): (Option<&str>, &str, Option<&str>),
) -> Result<Outcome> {
    let by = DateTime::parse_from_rfc3339(by)
        .map_err(|_| usage("Give an RFC 3339 answer time with its time zone."))?
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true);
    block_action(
        target,
        "ack",
        json!({"request":request,"by":by,"quote":quote}),
    )
    .await
}

pub(super) async fn edit_body(
    space: &Space,
    options: &GoalEditOptions,
    matches: &ArgMatches,
) -> Result<Option<Value>> {
    let mut body = change_body(options)?;
    let mut checks = changed_checks(matches)?;
    bind_people(
        space,
        &mut People::builder().build(),
        &mut checks,
        "decider",
    )
    .await?;
    if !checks.is_empty() {
        body["checks"] = json!(checks);
    }
    if options.remove.is_empty() {
        body.as_object_mut()
            .ok_or_else(invalid_response)?
            .remove("remove");
    }
    Ok(body
        .as_object()
        .is_some_and(|body| !body.is_empty())
        .then_some(body))
}

pub(super) async fn block_action(
    (space, goal): (&Space, &str),
    action: &str,
    input: Value,
) -> Result<Outcome> {
    let path = space.path(&[GOALS, goal, action])?;
    let http = Http::for_session(&space.session)?;
    let body = if action == "ack" {
        http.authorized(&space.session, Method::POST, &path, Some(&input))
            .await?
    } else {
        http.decision(&space.session, &path, &input, None).await?
    };
    if let Some(receipt) = Outcome::recovered_decision(&body) {
        return Ok(receipt);
    }
    if body["outcome"] == OUTCOME_WAITING {
        let line = body["detail"]
            .as_str()
            .ok_or_else(invalid_response)?
            .to_owned();
        return Ok(Outcome::sentence(body, line));
    }
    let line = record_line(&body);
    Ok(goal_outcome(body, vec![line]))
}

async fn history(
    store: &Store,
    target: &GoalReference,
    (chapter, limit, cursor): (Option<i64>, Option<u64>, Option<String>),
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let mut query = chapter
        .map(|n| vec![("chapter", n.to_string())])
        .unwrap_or_default();
    if let Some(limit) = limit {
        query.push(("limit", limit.to_string()));
    }
    let listing = Listing::builder()
        .path(space.path(&[GOALS, &goal, "history"])?)
        .command(format!(
            "goal history {} --space {}",
            output::shell_word(&goal),
            space.argument()
        ))
        .query(query)
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let body = read_page(&space.session, &Page { after: cursor }, &listing).await?;
    let items = body["items"].as_array().ok_or_else(invalid_response)?;
    let mut lines = Vec::new();
    for item in items {
        lines.push(format!(
            "Chapter {} · {} · {}",
            display_value(&item["number"]),
            display_value(&item["dates"]),
            display_value(&item["name"])
        ));
        for event in item["events"].as_array().ok_or_else(invalid_response)? {
            lines.push(format!(
                "  {} · {}",
                display_time(&event["at"]),
                display_value(&event["words"])
            ));
        }
    }
    let next = body["next_cursor"].as_str().map(|cursor| {
        let cap = limit.map(|n| format!(" --limit {n}")).unwrap_or_default();
        format!(
            "lorebay {}{} --cursor {}",
            listing.command,
            cap,
            output::shell_word(cursor)
        )
    });
    let mut outcome = Outcome::text(body, lines.join("\n"));
    outcome.next = next;
    Ok(outcome)
}

async fn outline(
    store: &Store,
    target: &GoalReference,
    round: Option<u64>,
    options: OutlineOptions,
) -> Result<Outcome> {
    let (space, goal) = goal_named(store, target).await?;
    let mut query = Serializer::new(String::new());
    query.append_pair("text", "true");
    for (name, value) in [
        ("chapter", options.chapter.map(|n| n.to_string())),
        ("round", round.map(|n| n.to_string())),
        ("part", options.part.map(|n| n.to_string())),
        ("revision", options.revision),
        ("order", options.order.map(|o| o.as_str().to_owned())),
    ] {
        if let Some(value) = value {
            query.append_pair(name, &value);
        }
    }
    let path = space.path(&[GOALS, &goal, "outline"])?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &format!("{path}?{}", query.finish()),
            None,
        )
        .await?;
    let text = body["text"]
        .as_str()
        .ok_or_else(invalid_response)?
        .to_owned();
    Ok(Outcome::text(body, text))
}
