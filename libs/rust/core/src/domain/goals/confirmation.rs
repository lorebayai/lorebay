//! A finite goal's wait for its owner's confirmation, with or without an Achievement request.

use crate::domain::request_reads::waiting_notice_parts;
use crate::{PersonRequestStatus, RequestRead, ServerWordsInput};

use crate::domain::person_request_list::request_wire_kind;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::iter::once;
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::change::goal_key;
use super::check_state::{Board, CLAIMED_PASS, PASSED};
use super::words::{self, Names};
use super::{
    GoalConfirmation, GoalError, GoalFinding, GoalNotYet, GoalNotYetAction, GoalRequest,
    GoalWaiting,
};
use crate::domain::agent_members::and_list;
use crate::domain::agent_names::{
    qualified_agent_name, qualified_token_name, qualifies_for_caller,
};
use crate::domain::id::primary_key;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::people::{people_names, people_with_former};
use crate::domain::person_request_events::request_event_metadata;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::request_ask::next_identifiers;
use crate::domain::request_decide::{HoldAction, event_parts, settle_or_take_back};
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{
    space_goal, space_goal_finding, space_goal_plan, space_goal_pursuit, space_goal_update,
    space_person_request,
};
use crate::operation::object_refs;
use crate::repository::{
    CheckStanding, GoalCheckRepository, GoalFindingRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalRepository, GoalTermCheckRepository, GoalUpdateRepository,
    PersonRequestRepository, unique_uuids,
};
use crate::{
    ACHIEVEMENT_REQUESTS_SURFACE, AchievementCheck, Caller, EventKind, GOAL_READY_TO_CONFIRM,
    REQUEST_CREATED, REQUEST_RESOLVED, REQUEST_REVISED, REQUEST_STALE, Write,
};
use crate::{StoredReason, messages};

/// What an Achievement request keeps in its `values`.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct AchievementValues {
    pub checks: Vec<AchievementCheck>,
    /// The label's first half, such as `Sam's Quill says 2 checks pass`.
    pub head: String,
    /// How many checks only an agent says pass.
    pub claimed: usize,
    /// Optional check ID selected when the owner answered Not yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub not_yet_check_id: Option<Uuid>,
}

impl AchievementValues {
    pub fn read(row: &space_person_request::Model) -> anyhow::Result<Self> {
        let values = row.values.clone().unwrap_or_default();
        Ok(serde_json::from_value(values)?)
    }

    /// The label for the goal's owner, or for anyone else, who reads whom it waits for.
    pub fn label(&self, waiting_for: Option<&str>) -> String {
        achievement_label(&self.head, self.claimed, waiting_for)
    }
}

/// Formats the first half of an achievement confirmation label from check counts and claimant names.
pub fn achievement_head(
    total: usize,
    claimed: usize,
    (claimant_count, claimant_names): (usize, &[String]),
) -> String {
    let who = match (claimant_count, claimant_names) {
        (1, [name]) => format!("{name} says"),
        (2, [first, second]) => format!("{} report", and_list(&[first.clone(), second.clone()])),
        (1, _) => "An agent says".into(),
        (count, _) => format!("{count} agents report"),
    };
    match (claimed, total) {
        (0, 1) => "The check passes".into(),
        (0, total) => format!("All {total} checks pass"),
        (1, _) => format!("{who} 1 check passes"),
        (claimed, _) => format!("{who} {claimed} checks pass"),
    }
}

/// Formats an achievement confirmation label from its head, claimed check count, and optional waiter.
pub fn achievement_label(head: &str, claimed: usize, waiting_for: Option<&str>) -> String {
    let them = if claimed == 1 { "it" } else { "them" };
    let rest = match (waiting_for, claimed) {
        (None, 0) => "confirm it's reached".into(),
        (None, _) => format!("review {them} to confirm"),
        (Some(owner), 0) => format!("waiting for {owner} to confirm"),
        (Some(owner), _) => format!("waiting for {owner} to review {them}"),
    };
    format!("{head} · {rest}")
}

/// An evidence line of a check the owner is about to confirm.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ConfirmEvidence {
    pub label: String,
    pub url: Option<String>,
    /// Who attached a person's own evidence, and when.
    pub attached: Option<String>,
}

/// What the write calling [`sync`] did to the goal's checks, with the goal's revision after it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Touched {
    Finding(i64),
    Nothing,
    Terms(i64),
}

impl Touched {
    fn revision(self) -> Option<i64> {
        match self {
            Self::Finding(revision) | Self::Terms(revision) => Some(revision),
            Self::Nothing => None,
        }
    }
}

/// The goal-backed wait to save alongside the caller's own goal write.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ConfirmationColumns {
    pub state: Option<String>,
    pub head: Option<String>,
    pub claimed: Option<i32>,
    pub checks: Option<serde_json::Value>,
    pub version: Option<i64>,
    pub independent: bool,
    pub superseded_request_id: Option<Uuid>,
    pub not_yet_check_id: Option<Uuid>,
}

impl ConfirmationColumns {
    pub fn apply(&self, row: &space_goal::Model) -> (space_goal::Model, space_goal::ActiveModel) {
        let mut facts = row.clone();
        facts.confirmation_state.clone_from(&self.state);
        facts.confirmation_head.clone_from(&self.head);
        facts.confirmation_claimed = self.claimed;
        facts.confirmation_checks.clone_from(&self.checks);
        facts.confirmation_version = self.version;
        facts.confirmation_independent = self.independent;
        facts.confirmation_superseded_request_id = self
            .superseded_request_id
            .or(row.confirmation_superseded_request_id);
        facts.not_yet_check_id = self.not_yet_check_id;
        let mut active = row.clone().into_active_model();
        active.confirmation_state = Set(facts.confirmation_state.clone());
        active.confirmation_head = Set(facts.confirmation_head.clone());
        active.confirmation_claimed = Set(facts.confirmation_claimed);
        active.confirmation_checks = Set(facts.confirmation_checks.clone());
        active.confirmation_version = Set(facts.confirmation_version);
        active.confirmation_independent = Set(facts.confirmation_independent);
        active.confirmation_superseded_request_id = Set(facts.confirmation_superseded_request_id);
        active.not_yet_check_id = Set(facts.not_yet_check_id);
        (facts, active)
    }
}

/// The wait and any columns its caller must persist.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Synced {
    pub waiting: bool,
    pub columns: Option<ConfirmationColumns>,
}

impl Synced {
    fn cleared(goal: &space_goal::Model) -> Self {
        Self {
            waiting: false,
            columns: goal
                .confirmation_state
                .is_some()
                .then(ConfirmationColumns::default),
        }
    }
}

/// A check as its findings stand, for the request and the confirmation preview.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct StandingCheck {
    pub check: super::GoalCheck,
    /// The finding that sets the check's state, if one does.
    pub setter: Option<GoalFinding>,
    pub evidence_version_id: Option<Uuid>,
    /// An agent's claim on a passed check, since its latest failure, such as `Quill says it passes`.
    pub corroboration: Option<String>,
}

impl StandingCheck {
    pub fn passes(&self) -> bool {
        matches!(self.check.state.as_str(), PASSED | CLAIMED_PASS)
    }

    /// The agent whose claim alone passes the check.
    pub fn claimant(&self) -> Option<(Uuid, String)> {
        self.setter
            .as_ref()
            .filter(|_| self.check.state == CLAIMED_PASS)
            .map(|finding| {
                (
                    finding
                        .source
                        .token
                        .as_ref()
                        .map_or(finding.source.by.id, |t| t.id),
                    self.reader_source(),
                )
            })
    }

    /// The agent whose claim alone passes the check, always named with its person.
    fn claimant_source(&self) -> Option<(Uuid, String)> {
        self.setter
            .as_ref()
            .filter(|_| self.check.state == CLAIMED_PASS)
            .map(|finding| {
                (
                    finding
                        .source
                        .token
                        .as_ref()
                        .map_or(finding.source.by.id, |t| t.id),
                    self.source(),
                )
            })
    }

    /// The setting finding's source formatted without a reader (always `"Sam's Quill"`).
    pub fn source(&self) -> String {
        let Some(source) = self.setter.as_ref().map(|finding| &finding.source) else {
            return String::new();
        };
        if let Some(token) = &source.token {
            return qualified_token_name(&token.name, &source.by.name);
        }
        let Some(sponsor) = &source.sponsor else {
            return source.by.name.clone();
        };
        qualified_agent_name(&source.by.name, Some(sponsor.name.as_str()))
    }

    /// The setting finding's source as already named on this check's board.
    pub fn reader_source(&self) -> String {
        self.setter
            .as_ref()
            .map(|finding| {
                finding.source.token.as_ref().map_or_else(
                    || finding.source.by.name.clone(),
                    |token| qualified_token_name(&token.name, &finding.source.by.name),
                )
            })
            .unwrap_or_default()
    }

    pub fn evidence(&self) -> Vec<ConfirmEvidence> {
        let Some(finding) = &self.setter else {
            return Vec::new();
        };
        let Some(evidence) = &finding.evidence else {
            return Vec::new();
        };
        let attached = (finding.source.sponsor.is_none()
            && evidence.by.id
                == finding
                    .source
                    .token
                    .as_ref()
                    .map_or(finding.source.by.id, |token| token.id))
        .then(|| format_attached(&evidence.by.name, evidence.at.0.fixed_offset()));
        let link = evidence
            .link
            .iter()
            .map(|link| (link.clone(), Some(link.clone())));
        let note = evidence.note.iter().map(|note| (note.clone(), None));
        let file = evidence.file.iter().map(|file| {
            let label = file.removed.clone().unwrap_or_else(|| file.name.clone());
            let url = file
                .removed
                .is_none()
                .then(|| file.short_link.clone())
                .flatten();
            (label, url)
        });
        link.chain(note)
            .chain(file)
            .map(|(label, url)| ConfirmEvidence {
                label,
                url,
                attached: attached.clone(),
            })
            .collect()
    }

    fn listed(&self) -> AchievementCheck {
        let evidence = self
            .evidence()
            .into_iter()
            .map(|item| format_evidence_line(&item.label, item.attached.as_deref()));
        AchievementCheck {
            key: self.check.key.clone(),
            wording: self.check.wording.clone(),
            evidence: evidence.collect(),
            source: self.source(),
        }
    }
}

fn format_attached(name: &str, at: DateTime<FixedOffset>) -> String {
    format!("attached by {name} · {}", format_month_day(at))
}

fn format_evidence_line(label: &str, attached: Option<&str>) -> String {
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    match attached {
        Some(attached) => format!("{label} · {attached}"),
        None => label,
    }
}

/// The deduplicated names of agents claiming passes.
pub(super) fn claimants(checks: &[StandingCheck]) -> Vec<String> {
    let items = checks
        .iter()
        .filter_map(|check| check.claimant().map(|(id, name)| (id, name.to_owned())));
    unique_claimant_names(items)
}

pub(super) fn claimant_kind(checks: &[StandingCheck]) -> &'static str {
    if checks.iter().any(|c| {
        c.check.state == CLAIMED_PASS && c.setter.as_ref().is_some_and(|f| f.source.token.is_some())
    }) {
        "sources"
    } else {
        "agents"
    }
}

fn stored_claimants(checks: &[StandingCheck]) -> String {
    format_claimants(
        checks.iter().filter_map(StandingCheck::claimant_source),
        claimant_kind(checks),
    )
}

fn unique_claimant_names(items: impl IntoIterator<Item = (Uuid, String)>) -> Vec<String> {
    let mut ids = Vec::new();
    let mut names = Vec::new();
    for (id, name) in items {
        if !ids.contains(&id) {
            ids.push(id);
            names.push(name);
        }
    }
    names
}

fn format_claimants(items: impl IntoIterator<Item = (Uuid, String)>, kind: &str) -> String {
    let names = unique_claimant_names(items);
    match names.len() {
        1 => format!("{} says", names[0]),
        2 => format!("{} report", and_list(&names)),
        count => format!("{count} {kind} report"),
    }
}

/// The goal's checks at its current terms, with the finding that sets each one's state.
pub(super) async fn standing_checks(
    write: &Write<'_>,
    goal: &space_goal::Model,
    space: &AuthorizedSpace,
) -> Result<Vec<StandingCheck>, GoalError> {
    standing_checks_for(write, goal, &space.space.name, None).await
}

/// Loads the goal's standing checks, naming agents for `reader_person` when given.
pub(super) async fn standing_checks_for(
    write: &Write<'_>,
    goal: &space_goal::Model,
    space_name: &str,
    reader_person: Option<&str>,
) -> Result<Vec<StandingCheck>, GoalError> {
    let tx = write.transaction();
    let version = goal.terms_version;
    let rows = GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal.id, version)
        .await?;
    let identities = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?;
    let at = (tx, write.state(), None);
    let ids: Vec<_> = rows.iter().map(|row| row.check_id).collect();
    let claims = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .claims_and_failures(&ids)
        .await?;
    let checks_at = (&rows[..], version, Vec::new());
    let mut board = Board::load(at, goal, space_name, checks_at, &claims).await?;
    let tenant = goal.tenant_id.to_string();
    if let Some(reader) = reader_person {
        board
            .qualify_agents_for(tx, (&tenant, goal.space_id), reader)
            .await?;
    }
    let findings = (from_ref(goal), board.findings().chain(&claims));
    let names = words::names(tx, &tenant, findings, &[], &rows).await?;
    let checks = words::checks(&identities, &rows, &names, &board)?;
    checks
        .into_iter()
        .zip(&rows)
        .map(|(check, row)| {
            let evidence_version_id = board
                .setter_of(row)?
                .and_then(|finding| finding.evidence_version_id);
            let setter = board
                .setter_of(row)?
                .map(|finding| board.finding(finding, &names))
                .transpose()?;
            // The first of the two on this wording is the newer one.
            let corroboration = claims
                .iter()
                .find(|claim| {
                    claim.check_id == row.check_id && claim.wording_version == row.wording_version
                })
                .filter(|claim| check.state == PASSED && claim.verdict == PASSED)
                .map(|claim| board.author(claim, &names))
                .transpose()?
                .map(|author| format!("{author} says it passes"));
            Ok(StandingCheck {
                check,
                setter,
                corroboration,
                evidence_version_id,
            })
        })
        .collect()
}

/// Each goal's open or last answered request, adding the people its words name to `names`.
pub(super) async fn answers<C: ConnectionTrait>(
    tx: &C,
    tenant: &str,
    goals: &[Uuid],
    names: &mut Names,
) -> Result<BTreeMap<Uuid, space_person_request::Model>, GoalError> {
    let latest = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .latest_achievements_for_goals(goals)
        .await?;
    let people: Vec<_> = latest
        .values()
        .flat_map(|row| [row.decided_by, row.waits_on])
        .flatten()
        .map(|id| id.to_string())
        .collect();
    names.extend(people_with_former(tx, tenant, &people).await?);
    Ok(latest)
}

/// What a reader sees of the goal's confirmation: the wait, or the owner's Not yet.
pub(super) fn view(
    goal: &space_goal::Model,
    request: Option<&space_person_request::Model>,
    (names, reader): (&Names, &str),
    (words, slug): (Option<&ServerWordsInput>, Option<&str>),
) -> Result<(Option<GoalConfirmation>, Vec<RequestRead<GoalWaiting>>), GoalError> {
    let Some(request) = request.filter(|row| {
        row.status == "pending"
            || (goal.confirmation_state.is_none()
                && goal.confirmation_superseded_request_id != Some(row.id)
                && goal
                    .not_yet_at
                    .is_none_or(|at| row.decided_at.is_some_and(|decided| decided >= at)))
    }) else {
        return goal_view(goal, names, reader);
    };
    if let Some(words) = words {
        return Ok(notice_view(request, words, slug));
    }
    let owner = words::person(names, goal.owner_person_id)?;
    let values = AchievementValues::read(request)?;
    if request.status == "pending" {
        // The owner's own agents read what their person reads.
        let waiting_for = (owner.id.to_string() != reader).then_some(owner.name.as_str());
        let label = values.label(waiting_for);
        let waiting = GoalWaiting {
            request: GoalRequest {
                id: request.id,
                key: request
                    .number
                    .map(|number| format_key(KeyKind::Request, number))
                    .unwrap_or_default(),
            },
            needs: None,
            seen: None,
            check_id: None,
            kind: request_wire_kind(request).into(),
            waits_on: words::person(names, request.waits_on.unwrap_or(goal.owner_person_id))?,
            since: words::api_time(request.created_at),
        };
        return Ok((
            Some(GoalConfirmation::Label { label }),
            vec![RequestRead::Full(waiting)],
        ));
    }
    let Some((at, reason)) = request
        .decided_at
        .zip(request.resolution_text.clone())
        .filter(|_| goal.state == "active")
    else {
        return Ok((None, Vec::new()));
    };
    let by = words::person(names, request.decided_by.unwrap_or(goal.owner_person_id))?;
    let not_yet = not_yet_view(&by.name, at, reason, values.not_yet_check_id);
    Ok((Some(GoalConfirmation::NotYet { not_yet }), Vec::new()))
}

fn notice_view(
    request: &space_person_request::Model,
    words: &ServerWordsInput,
    slug: Option<&str>,
) -> (Option<GoalConfirmation>, Vec<RequestRead<GoalWaiting>>) {
    if request.status != "pending" {
        return (None, Vec::new());
    }
    let (say, address) = waiting_notice_parts(
        (&request.id.to_string(), slug),
        words,
        PersonRequestStatus::Pending,
    );
    (
        Some(GoalConfirmation::Label { label: say.clone() }),
        vec![RequestRead::Waiting { say, address }],
    )
}

fn goal_view(
    goal: &space_goal::Model,
    names: &Names,
    reader: &str,
) -> Result<(Option<GoalConfirmation>, Vec<RequestRead<GoalWaiting>>), GoalError> {
    let confirmation = match goal.confirmation_state.as_deref() {
        Some("waiting") => {
            let owner = words::person(names, goal.owner_person_id)?;
            let waiting_for = (owner.id.to_string() != reader).then_some(owner.name.as_str());
            let values = AchievementValues {
                checks: Vec::new(),
                head: goal.confirmation_head.clone().unwrap_or_default(),
                claimed: usize::try_from(goal.confirmation_claimed.unwrap_or_default())
                    .unwrap_or_default(),
                not_yet_check_id: None,
            };
            Some(GoalConfirmation::Label {
                label: values.label(waiting_for),
            })
        }
        Some("not_yet") if goal.state == "active" => {
            let by = words::person(names, goal.not_yet_by.unwrap_or(goal.owner_person_id))?;
            goal.not_yet_at
                .zip(goal.not_yet_reason.clone())
                .map(|(at, reason)| GoalConfirmation::NotYet {
                    not_yet: not_yet_view(&by.name, at, reason, goal.not_yet_check_id),
                })
        }
        _ => None,
    };
    Ok((confirmation, Vec::new()))
}

fn not_yet_view(
    by: &str,
    at: chrono::DateTime<chrono::FixedOffset>,
    reason: String,
    check_id: Option<Uuid>,
) -> GoalNotYet {
    GoalNotYet {
        words: format!("{by} said not yet: '{reason}' · {}", format_month_day(at)),
        reason,
        at: words::api_time(at),
        check_id,
        after_action: None,
    }
}

/// Earliest timestamp when an active Not yet applies to `goal`, matching [`view`].
pub(super) fn active_not_yet_at(
    goal: &space_goal::Model,
    request: Option<&space_person_request::Model>,
) -> Option<DateTime<Utc>> {
    if goal.state != "active" {
        return None;
    }
    if let Some(row) = request.filter(|row| {
        row.status == "pending"
            || (goal.confirmation_state.is_none()
                && goal.confirmation_superseded_request_id != Some(row.id)
                && goal
                    .not_yet_at
                    .is_none_or(|at| row.decided_at.is_some_and(|decided| decided >= at)))
    }) {
        return (row.status != "pending" && row.resolution_text.is_some())
            .then_some(row.decided_at)
            .flatten()
            .map(|at| at.to_utc());
    }
    (goal.confirmation_state.as_deref() == Some("not_yet"))
        .then(|| goal.not_yet_at.filter(|_| goal.not_yet_reason.is_some()))
        .flatten()
        .map(|at| at.to_utc())
}

pub(super) struct AfterNotYetHit {
    pub(super) kind: &'static str,
    pub(super) at: DateTime<FixedOffset>,
    pub(super) agent_id: Uuid,
}

/// Earliest pursuing-agent report, plan revision, or finding recorded strictly after `not_yet_at`.
pub(super) fn first_after_not_yet(
    not_yet_at: DateTime<Utc>,
    pursuits: &[space_goal_pursuit::Model],
    updates: &[space_goal_update::Model],
    plans: &[space_goal_plan::Model],
    findings: &[space_goal_finding::Model],
) -> Option<AfterNotYetHit> {
    let update = updates
        .iter()
        .filter(|row| row.created_at.to_utc() > not_yet_at)
        .filter(|row| agent_pursued_at(pursuits, row.agent_id, row.created_at))
        .map(|row| ((row.created_at, 0_u8, row.id), "update", row.agent_id));
    let plan = plans
        .iter()
        .filter(|row| row.created_at.to_utc() > not_yet_at)
        .filter(|row| agent_pursued_at(pursuits, row.agent_id, row.created_at))
        .map(|row| {
            (
                (row.created_at, 1_u8, row.id),
                "plan_revision",
                row.agent_id,
            )
        });
    let finding = findings
        .iter()
        .filter(|row| row.created_at.to_utc() > not_yet_at)
        .filter_map(|row| {
            let agent_id = row.agent_id?;
            agent_pursued_at(pursuits, agent_id, row.created_at).then_some((
                (row.created_at, 2_u8, row.id),
                "finding",
                agent_id,
            ))
        });
    update
        .chain(plan)
        .chain(finding)
        .min_by_key(|(order, _, _)| *order)
        .map(|((at, _, _), kind, agent_id)| AfterNotYetHit { kind, at, agent_id })
}

fn agent_pursued_at(
    pursuits: &[space_goal_pursuit::Model],
    agent_id: Uuid,
    at: DateTime<FixedOffset>,
) -> bool {
    pursuits.iter().any(|p| {
        p.agent_id == agent_id && p.started_at <= at && p.ended_at.is_none_or(|end| end >= at)
    })
}

/// Bulk-computes [`GoalNotYet.after_action`] for a batch of `(goal_id, space_id, not_yet_at)`.
pub(super) async fn not_yet_after_actions(
    (tx, state, caller): (&DatabaseTransaction, &crate::LibraryState, &Caller),
    items: &[(Uuid, Uuid, DateTime<Utc>)],
) -> Result<HashMap<Uuid, GoalNotYetAction>, GoalError> {
    if items.is_empty() {
        return Ok(HashMap::new());
    }
    let hits = collect_after_not_yet_hits(tx, &caller.tenant_id, items).await?;
    if hits.is_empty() {
        return Ok(HashMap::new());
    }
    let spaces = unique_uuids(&hits.iter().map(|(_, space, _)| *space).collect::<Vec<_>>());
    let agent_ids = unique_uuids(
        &hits
            .iter()
            .map(|(_, _, hit)| hit.agent_id)
            .collect::<Vec<_>>(),
    );
    let reader = qualifies_for_caller(caller).then_some(caller);
    let agents =
        super::pursuit::named_agents((tx, state), &caller.tenant_id, &spaces, &agent_ids, reader)
            .await?;
    hits.into_iter()
        .map(|(goal_id, _, hit)| {
            let by = agents
                .get(&hit.agent_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing Not yet follow-through agent"))?;
            Ok((
                goal_id,
                GoalNotYetAction {
                    kind: hit.kind.into(),
                    at: words::api_time(hit.at),
                    by,
                },
            ))
        })
        .collect()
}

async fn collect_after_not_yet_hits(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    items: &[(Uuid, Uuid, DateTime<Utc>)],
) -> Result<Vec<(Uuid, Uuid, AfterNotYetHit)>, GoalError> {
    let tenant = require_stored_id(tenant_id)?;
    let goals: Vec<Uuid> = items.iter().map(|(id, _, _)| *id).collect();
    let pursuits = group_by_goal(
        GoalPursuitRepository::builder()
            .connection(tx)
            .build()
            .for_goals_in_tenant(tenant, &goals)
            .await?,
        |row| row.goal_id,
    );
    let updates = group_by_goal(
        GoalUpdateRepository::builder()
            .connection(tx)
            .build()
            .for_goals(tenant, &goals)
            .await?,
        |row| row.goal_id,
    );
    let plans = group_by_goal(
        GoalPlanRepository::builder()
            .connection(tx)
            .build()
            .for_goals(tenant, &goals)
            .await?,
        |row| row.goal_id,
    );
    let findings = group_by_goal(
        GoalFindingRepository::builder()
            .connection(tx)
            .build()
            .for_goals(tenant, &goals)
            .await?,
        |row| row.goal_id,
    );
    Ok(items
        .iter()
        .filter_map(|&(goal_id, space_id, not_yet_at)| {
            first_after_not_yet(
                not_yet_at,
                pursuits.get(&goal_id).map_or(&[], Vec::as_slice),
                updates.get(&goal_id).map_or(&[], Vec::as_slice),
                plans.get(&goal_id).map_or(&[], Vec::as_slice),
                findings.get(&goal_id).map_or(&[], Vec::as_slice),
            )
            .map(|hit| (goal_id, space_id, hit))
        })
        .collect())
}

fn group_by_goal<T>(rows: Vec<T>, goal_id: impl Fn(&T) -> Uuid) -> HashMap<Uuid, Vec<T>> {
    let mut grouped = HashMap::<Uuid, Vec<T>>::new();
    for row in rows {
        grouped.entry(goal_id(&row)).or_default().push(row);
    }
    grouped
}

/// Which of these goals wait for their owner's confirmation.
pub(super) async fn waiting_goals(
    write: &Write<'_>,
    goals: &[space_goal::Model],
) -> Result<BTreeSet<Uuid>, DbErr> {
    let ids: Vec<_> = goals.iter().map(|goal| goal.id).collect();
    let latest = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_achievements_for_goals(&ids)
        .await?;
    Ok(latest
        .into_iter()
        .filter(|(_, row)| row.status == "pending")
        .map(|(goal, _)| goal)
        .chain(
            goals
                .iter()
                .filter(|goal| goal.confirmation_state.as_deref() == Some("waiting"))
                .map(|goal| goal.id),
        )
        .collect())
}

pub(super) async fn draft_waiting(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    (check_count, standings): (usize, &[CheckStanding]),
) -> Result<bool, GoalError> {
    if goal.state != "active"
        || goal.kind != "finite"
        || check_count == 0
        || standings.len() != check_count
        || standings
            .iter()
            .any(|check| !matches!(check.state.as_str(), PASSED | CLAIMED_PASS))
    {
        return Ok(false);
    }
    let latest = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .latest_achievements_for_goals(&[goal.id])
        .await?
        .remove(&goal.id);
    if latest.as_ref().is_some_and(|row| row.status == "pending") {
        return Ok(true);
    }
    Ok(!not_yet_stands(tx, latest_not_yet(goal, latest.as_ref())).await?)
}

/// Refreshes an open Achievement request or goal-backed wait after an attached check file is removed.
///
/// Advances both the goal revision and target version when displayed evidence changes,
/// so a confirmation carrying an earlier preview revision returns the updated preview.
pub(in crate::domain) async fn refresh_goal_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    let latest = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_latest_achievement(goal.id)
        .await?;
    if let Some(mut open) = latest.filter(|row| row.status == "pending") {
        let checks = standing_checks(write, goal, space).await?;
        let next_revision = goal.revision + 1;
        if !apply_checks(&mut open, &checks, Some(next_revision)) {
            return Ok(());
        }
        bump_goal_revision_tx(write.transaction(), goal, next_revision).await?;
        return save(write, caller, &open, REQUEST_REVISED).await;
    }
    if goal.confirmation_state.as_deref() != Some("waiting") {
        return Ok(());
    }
    let checks = standing_checks(write, goal, space).await?;
    let next_revision = goal.revision + 1;
    let wait = GoalWaitState {
        goal,
        answered: None,
        answered_request_id: None,
    };
    let synced = sync_goal_wait(
        write,
        caller,
        wait,
        &checks,
        Touched::Finding(next_revision),
    )
    .await?;
    let Some(columns) = synced
        .columns
        .filter(|columns| columns.version == Some(next_revision))
    else {
        return Ok(());
    };
    let (_, mut active) = columns.apply(goal);
    active.revision = Set(next_revision);
    GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    Ok(())
}

/// Updates stored confirmation evidence and advances both revisions during check-file removal replay.
pub(in crate::domain) async fn refresh_goal_request_for_removed_file(
    tx: &DatabaseTransaction,
    (tenant_id, space_id, file_id): (Uuid, Uuid, Uuid),
    tombstone: &str,
) -> Result<(), GoalError> {
    let Some(finding) = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .by_evidence_file(tenant_id, file_id)
        .await?
    else {
        return Ok(());
    };
    let Some(goal) = GoalRepository::builder()
        .connection(tx)
        .build()
        .lock_in_space(space_id, &finding.goal_id.to_string())
        .await?
    else {
        return Ok(());
    };
    let latest = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .lock_latest_achievement(goal.id)
        .await?;
    if let Some(mut open) = latest.filter(|row| row.status == "pending") {
        let mut stored = AchievementValues::read(&open)?;
        if !replace_removed_check_evidence(tx, (&goal, &finding, &mut stored.checks), tombstone)
            .await?
        {
            return Ok(());
        }
        let next_revision = goal.revision + 1;
        open.values = Some(json!(stored));
        open.target_version = next_revision;
        bump_goal_revision_tx(tx, &goal, next_revision).await?;
        PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .update(open.into_active_model().reset_all())
            .await?;
        return Ok(());
    }
    if goal.confirmation_state.as_deref() == Some("waiting") {
        refresh_goal_wait_for_removed_file(tx, (&goal, &finding), tombstone).await?;
    }
    Ok(())
}

async fn refresh_goal_wait_for_removed_file(
    tx: &DatabaseTransaction,
    (goal, finding): (&space_goal::Model, &space_goal_finding::Model),
    tombstone: &str,
) -> Result<(), GoalError> {
    let Some(mut checks) = goal
        .confirmation_checks
        .clone()
        .map(serde_json::from_value::<Vec<AchievementCheck>>)
        .transpose()
        .map_err(anyhow::Error::from)?
    else {
        return Ok(());
    };
    if !replace_removed_check_evidence(tx, (goal, finding, &mut checks), tombstone).await? {
        return Ok(());
    }
    let next_revision = goal.revision + 1;
    let mut updated_goal = goal.clone().into_active_model();
    updated_goal.revision = Set(next_revision);
    updated_goal.confirmation_checks = Set(Some(json!(checks)));
    updated_goal.confirmation_version = Set(Some(next_revision));
    GoalRepository::builder()
        .connection(tx)
        .build()
        .update(updated_goal)
        .await?;
    Ok(())
}

async fn replace_removed_check_evidence(
    tx: &DatabaseTransaction,
    (goal, finding, checks): (
        &space_goal::Model,
        &space_goal_finding::Model,
        &mut [AchievementCheck],
    ),
    tombstone: &str,
) -> Result<bool, GoalError> {
    if !is_standing_setter(tx, goal, finding).await? {
        return Ok(false);
    }
    let Some(check_number) = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.id)
        .await?
        .into_iter()
        .find(|row| row.id == finding.check_id)
        .map(|row| row.number)
    else {
        return Ok(false);
    };
    let rebuilt = rebuild_removed_evidence(tx, finding, tombstone).await?;
    let key = format_key(KeyKind::Check, check_number);
    let Some(check) = checks.iter_mut().find(|check| check.key == key) else {
        return Ok(false);
    };
    if check.evidence == rebuilt {
        return Ok(false);
    }
    check.evidence = rebuilt;
    Ok(true)
}

pub(in crate::domain) async fn is_standing_setter(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    finding: &space_goal_finding::Model,
) -> Result<bool, GoalError> {
    let on_current_terms = GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .iter()
        .any(|row| {
            row.check_id == finding.check_id && row.wording_version == finding.wording_version
        });
    if !on_current_terms {
        return Ok(false);
    }
    Ok(GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .latest_by_wording(goal.id, None)
        .await?
        .iter()
        .any(|latest| {
            latest.check_id == finding.check_id
                && latest.wording_version == finding.wording_version
                && latest.state_finding_id == Some(finding.id)
        }))
}

async fn rebuild_removed_evidence(
    tx: &DatabaseTransaction,
    finding: &space_goal_finding::Model,
    tombstone: &str,
) -> Result<Vec<String>, GoalError> {
    let attached = if finding.agent_id.is_none() && finding.evidence_agent_id.is_none() {
        let tenant = finding.tenant_id.to_string();
        let person_id = finding.person_id.to_string();
        let names = people_names(tx, &tenant, from_ref(&person_id)).await?;
        names
            .get(&person_id)
            .map(|name| format_attached(name, finding.created_at.to_utc().fixed_offset()))
    } else {
        None
    };
    Ok(finding
        .evidence_link
        .iter()
        .map(String::as_str)
        .chain(finding.evidence_note.iter().map(String::as_str))
        .chain(once(tombstone))
        .map(|label| format_evidence_line(label, attached.as_deref()))
        .collect())
}

async fn bump_goal_revision_tx(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    next_revision: i64,
) -> Result<(), GoalError> {
    let mut updated_goal = goal.clone().into_active_model();
    updated_goal.revision = sea_orm::Set(next_revision);
    GoalRepository::builder()
        .connection(tx)
        .build()
        .update(updated_goal)
        .await?;
    Ok(())
}

/// Brings the goal's confirmation up to date; the caller saves any returned columns.
pub(super) async fn sync(
    write: &mut Write<'_>,
    (caller, space): (&Caller, &AuthorizedSpace),
    goal: &space_goal::Model,
    touched: Touched,
) -> Result<Synced, GoalError> {
    let released = write
        .state()
        .settings()
        .released
        .contains(ACHIEVEMENT_REQUESTS_SURFACE);
    let mut latest = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_latest_achievement(goal.id)
        .await?;
    if let Some(row) = latest.as_mut() {
        settle_due_achievement_hold(write, row).await?;
    }
    let (open, answered) = match latest {
        Some(row) if row.status == "pending" => (Some(row), None),
        row => (None, row),
    };
    if matches!(goal.state.as_str(), "dropped" | "proposed")
        && let Some(open) = open
    {
        stale_inactive(write, caller, goal, open).await?;
        return Ok(Synced::cleared(goal));
    }
    if goal.state != "active" || goal.kind != "finite" {
        return Ok(Synced::cleared(goal));
    }
    let checks = standing_checks(write, goal, space).await?;
    if checks.is_empty() || checks.iter().any(|check| !check.passes()) {
        stale_lost_pass(write, caller, goal, open, &checks).await?;
        return Ok(if goal.confirmation_state.as_deref() == Some("waiting") {
            Synced::cleared(goal)
        } else {
            Synced::default()
        });
    }
    let answered_request_id = answered
        .as_ref()
        .filter(|row| row.resolution_decision.as_deref() == Some("not_yet_goal"))
        .map(|row| row.id);
    let answered = latest_not_yet(goal, answered.as_ref());
    if !released && open.is_none() {
        let wait = GoalWaitState {
            goal,
            answered,
            answered_request_id,
        };
        return sync_goal_wait(write, caller, wait, &checks, touched).await;
    }
    sync_request(write, caller, goal, (open, answered), (&checks, touched)).await
}

async fn stale_inactive(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    open: space_person_request::Model,
) -> Result<(), GoalError> {
    let reason = if goal.state == "proposed" {
        returned_to_proposed_reason(goal)
    } else {
        StoredReason::coded(
            "request_stale.goal_dropped",
            message!(
                messages,
                "request-stale-goal-dropped",
                goal = MessageValue::Text(goal_key(goal))
            ),
        )
    };
    stale(write, caller, open, reason).await
}

fn latest_not_yet(
    goal: &space_goal::Model,
    answered: Option<&space_person_request::Model>,
) -> Option<(Uuid, DateTime<FixedOffset>)> {
    let request_at = answered
        .filter(|row| row.resolution_decision.as_deref() == Some("not_yet_goal"))
        .and_then(|row| row.decided_at);
    let goal_at = goal
        .not_yet_at
        .filter(|_| goal.confirmation_state.as_deref() == Some("not_yet"));
    request_at.max(goal_at).map(|at| (goal.id, at))
}

async fn sync_request(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (open, answered): (
        Option<space_person_request::Model>,
        Option<(Uuid, DateTime<FixedOffset>)>,
    ),
    (checks, touched): (&[StandingCheck], Touched),
) -> Result<Synced, GoalError> {
    if let Some(open) = open {
        refresh(write, caller, open, checks, touched.revision()).await?;
    } else {
        if !matches!(touched, Touched::Finding(_))
            && not_yet_stands(write.transaction(), answered).await?
        {
            return Ok(Synced::default());
        }
        open_request(
            write,
            caller,
            goal,
            (checks, touched.revision().unwrap_or(goal.revision)),
        )
        .await?;
    }
    Ok(Synced {
        waiting: true,
        ..Synced::cleared(goal)
    })
}

async fn stale_lost_pass(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    open: Option<space_person_request::Model>,
    checks: &[StandingCheck],
) -> Result<(), GoalError> {
    if let Some(open) = open {
        let lost = checks
            .iter()
            .find(|check| !check.passes())
            .ok_or(GoalError::NotFound)?;
        let reason = lost_reason(goal, &open, &lost.check.key)?;
        stale(write, caller, open, reason).await?;
    }
    Ok(())
}

struct GoalWaitState<'a> {
    goal: &'a space_goal::Model,
    answered: Option<(Uuid, DateTime<FixedOffset>)>,
    answered_request_id: Option<Uuid>,
}

async fn sync_goal_wait(
    write: &mut Write<'_>,
    caller: &Caller,
    wait: GoalWaitState<'_>,
    checks: &[StandingCheck],
    touched: Touched,
) -> Result<Synced, GoalError> {
    let (goal, answered, answered_request_id) =
        (wait.goal, wait.answered, wait.answered_request_id);
    if !matches!(touched, Touched::Finding(_))
        && not_yet_stands(write.transaction(), answered).await?
    {
        return Ok(Synced::default());
    }
    let values = values(checks);
    let claimed = i32::try_from(values.claimed).map_err(anyhow::Error::from)?;
    let checks_json = Some(json!(values.checks));
    let changed = goal.confirmation_head.as_ref() != Some(&values.head)
        || goal.confirmation_claimed != Some(claimed)
        || goal.confirmation_checks != checks_json;
    let version = if changed {
        touched.revision().unwrap_or(goal.revision)
    } else {
        goal.confirmation_version.unwrap_or(goal.revision)
    };
    if goal.confirmation_state.as_deref() != Some("waiting") {
        record_ready_to_confirm(write, caller, goal, checks, values.claimed)?;
    }
    let mut independent = goal.confirmation_independent;
    if values.claimed == 0 && !independent {
        tell_pursuer_goal_ready(write, goal).await?;
        independent = true;
    }
    Ok(Synced {
        waiting: true,
        columns: Some(ConfirmationColumns {
            state: Some("waiting".into()),
            head: Some(values.head),
            claimed: Some(claimed),
            checks: checks_json,
            version: Some(version),
            independent,
            superseded_request_id: answered_request_id.or(goal.confirmation_superseded_request_id),
            not_yet_check_id: None,
        }),
    })
}

fn record_ready_to_confirm(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    checks: &[StandingCheck],
    claimed_count: usize,
) -> Result<(), GoalError> {
    let operation = write
        .current_operation()
        .ok_or_else(|| anyhow::anyhow!("Missing goal operation"))?;
    let mut claimant_ids = Vec::new();
    for check in checks {
        if let Some((id, _)) = check.claimant()
            && !claimant_ids.contains(&id)
        {
            claimant_ids.push(id);
        }
    }
    let mut metadata = BTreeMap::from([
        ("recipients".into(), json!([goal.owner_person_id])),
        ("key".into(), json!(goal_key(goal))),
        ("checks_total".into(), json!(checks.len())),
        ("claimed_count".into(), json!(claimed_count)),
        ("claimant_count".into(), json!(claimant_ids.len())),
    ]);
    if matches!(claimant_ids.len(), 1 | 2) {
        metadata.insert("claimant_agent_id".into(), json!(claimant_ids[0]));
        if let Some(second) = claimant_ids.get(1) {
            metadata.insert("second_claimant_agent_id".into(), json!(second));
        }
    }
    write.record_kind_metadata(
        operation,
        GOAL_READY_TO_CONFIRM,
        &caller.tenant_id,
        (
            vec![object_refs("goal", goal.id, Some(goal.space_id))],
            metadata,
        ),
    );
    Ok(())
}

async fn tell_pursuer_goal_ready(
    write: &mut Write<'_>,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    let Some(pursuit) = super::pursuit::latest_row(write, goal.id)
        .await?
        .filter(|pursuit| pursuit.ended_at.is_none())
    else {
        return Ok(());
    };
    let arrival = NewArrival::goal_ready(
        (pursuit.space_id, pursuit.agent_id),
        pursuit.id,
        goal.owner_person_id,
        stored_time(write.now_millis()?)?,
    );
    write.queue_arrival(pursuit.tenant_id, arrival);
    Ok(())
}

/// Whether the owner answered Not yet and no finding has come since.
pub(super) async fn not_yet_stands(
    tx: &DatabaseTransaction,
    answered: Option<(Uuid, chrono::DateTime<chrono::FixedOffset>)>,
) -> Result<bool, GoalError> {
    let Some((goal, at)) = answered else {
        return Ok(false);
    };
    let findings = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .latest_by_wording(goal, None)
        .await?;
    Ok(!findings.iter().any(|finding| finding.created_at > at))
}

pub(super) fn apply_checks(
    row: &mut space_person_request::Model,
    checks: &[StandingCheck],
    revision: Option<i64>,
) -> bool {
    let values = values(checks);
    let prompt = Some(values.label(None));
    let values = Some(json!(values));
    let changed = row.prompt != prompt || row.values != values;
    if changed {
        row.prompt = prompt;
        row.values = values;
        if let Some(revision) = revision {
            row.target_version = revision;
        }
    }
    changed
}

fn values(checks: &[StandingCheck]) -> AchievementValues {
    let claimed = checks
        .iter()
        .filter(|check| check.claimant().is_some())
        .count();
    let names = unique_claimant_names(checks.iter().filter_map(StandingCheck::claimant_source));
    let head = if claimant_kind(checks) == "sources" {
        let who = stored_claimants(checks);
        if claimed == 1 {
            format!("{who} 1 check passes")
        } else {
            format!("{who} {claimed} checks pass")
        }
    } else {
        achievement_head(checks.len(), claimed, (names.len(), &names))
    };
    AchievementValues {
        checks: checks.iter().map(StandingCheck::listed).collect(),
        head,
        claimed,
        not_yet_check_id: None,
    }
}

/// Settles any due Not me hold on a locked Achievement request; true if that reopened it.
pub(super) async fn settle_due_achievement_hold(
    write: &mut Write<'_>,
    row: &mut space_person_request::Model,
) -> Result<bool, GoalError> {
    let before = row.status.clone();
    let now = super::health::now(write)?;
    let settled = Box::pin(settle_or_take_back(write, row, now, HoldAction::Keep))
        .await
        .map_err(anyhow::Error::from)?;
    Ok(settled.is_some() && before != "pending" && row.status == "pending")
}

pub(super) fn lost_reason(
    goal: &space_goal::Model,
    open: &space_person_request::Model,
    check: &str,
) -> Result<StoredReason, GoalError> {
    let listed = AchievementValues::read(open)?;
    let goal = MessageValue::Text(goal_key(goal));
    let check_value = MessageValue::Text(check.into());
    let (code, reason) = if listed.checks.iter().any(|listed| listed.key == check) {
        (
            "request_stale.check_lost_pass",
            message!(
                messages,
                "request-stale-check-lost-pass",
                goal = goal,
                check = check_value
            ),
        )
    } else {
        (
            "request_stale.check_has_no_pass",
            message!(
                messages,
                "request-stale-check-has-no-pass",
                goal = goal,
                check = check_value
            ),
        )
    };
    Ok(StoredReason::coded(code, reason))
}

async fn open_request(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (checks, revision): (&[StandingCheck], i64),
) -> Result<(), GoalError> {
    let row = new_request(write, caller, goal, (checks, revision)).await?;
    open(write, caller, row).await
}

pub(super) async fn open(
    write: &mut Write<'_>,
    caller: &Caller,
    row: space_person_request::Model,
) -> Result<(), GoalError> {
    open_many(write, caller, from_ref(&row)).await
}

pub(super) async fn open_many(
    write: &mut Write<'_>,
    caller: &Caller,
    rows: &[space_person_request::Model],
) -> Result<(), GoalError> {
    if rows.is_empty() {
        return Ok(());
    }
    let active = rows
        .iter()
        .cloned()
        .map(IntoActiveModel::into_active_model)
        .collect();
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(active)
        .await?;
    let operation = write
        .current_operation()
        .ok_or_else(|| anyhow::anyhow!("Missing goal operation"))?;
    for row in rows {
        let arrival = NewArrival::request(
            row.space_id,
            row.waits_on.ok_or(GoalError::NotFound)?,
            row.id,
            None,
            row.created_at,
        );
        write.queue_arrival(row.tenant_id, arrival);
        let refs = vec![object_refs("request", row.id, row.space_id)];
        let metadata = request_event_metadata(row, REQUEST_CREATED, false);
        write.record_kind_metadata(
            operation,
            REQUEST_CREATED,
            &caller.tenant_id,
            (refs, metadata),
        );
    }
    Ok(())
}

pub(super) async fn new_request(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (checks, revision): (&[StandingCheck], i64),
) -> Result<space_person_request::Model, GoalError> {
    let space = goal.space_id.to_string();
    let (number, link_token) = next_identifiers(write, &space).await?;
    let values = values(checks);
    let now = stored_time(write.now_millis()?)?;
    let opening = RequestOpening::builder()
        .id(primary_key())
        .number(number)
        .link_token(link_token)
        .requested_by(require_stored_id(caller.person_id())?)
        .requester_agent_id(caller.agent_id())
        .created_at(now)
        .build();
    Ok(achievement_request_model(goal, &values, revision, opening))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RequestOpening {
    pub id: Uuid,
    pub number: i64,
    pub link_token: String,
    pub requested_by: Uuid,
    pub requester_agent_id: Option<Uuid>,
    pub created_at: DateTimeWithTimeZone,
}

pub(super) fn new_request_model(
    goal: &space_goal::Model,
    revision: i64,
    opening: RequestOpening,
) -> space_person_request::Model {
    space_person_request::Model {
        text_folded: String::new(),
        id: opening.id,
        tenant_id: goal.tenant_id,
        space_id: Some(goal.space_id),
        number: Some(opening.number),
        link_token: opening.link_token,
        requested_by: opening.requested_by,
        requester_agent_id: opening.requester_agent_id,
        operation: None,
        arguments: None,
        opened_for_join: false,
        reverses_decision: None,
        from_task_id: None,
        open_task_id: None,
        goal_id: Some(goal.id),
        gate: None,
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: Some(goal.owner_person_id),
        status: "pending".into(),
        kind: "achievement".into(),
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at: opening.created_at,
        target_version: revision,
        blocking: false,
        words_removed: false,
        words_removed_notice_pending: false,
        prompt: None,
        why: None,
        meanwhile: None,
        if_no_answer_text: None,
        if_no_answer_at: None,
        options: None,
        values: None,
        details: None,
        decided_channel: None,
        decided_device: None,
        decided_tool: None,
        decision_id: None,
        resolution_decision: None,
        resolution_option_id: None,
        take_option_id: None,
        take_ended_at: None,
        resolution_text: None,
        from_task_deleted: false,
        picked_up_at: None,
        reminded_at: None,
        acknowledged_for: None,
        acknowledged_decision_id: None,
        host_kind: None,
        host_target: None,
        host_target_kind: None,
        host_words: None,
    }
}

fn achievement_request_model(
    goal: &space_goal::Model,
    values: &AchievementValues,
    revision: i64,
    opening: RequestOpening,
) -> space_person_request::Model {
    let mut row = new_request_model(goal, revision, opening);
    row.prompt = Some(values.label(None));
    row.values = Some(json!(values));
    row
}

async fn refresh(
    write: &mut Write<'_>,
    caller: &Caller,
    mut row: space_person_request::Model,
    checks: &[StandingCheck],
    touched: Option<i64>,
) -> Result<(), GoalError> {
    let changed = apply_checks(&mut row, checks, touched);
    if touched.is_none() && !changed {
        return Ok(());
    }
    if let Some(revision) = touched {
        row.target_version = revision;
    }
    save(write, caller, &row, REQUEST_REVISED).await
}

pub(super) fn returned_to_proposed_reason(goal: &space_goal::Model) -> StoredReason {
    StoredReason::coded(
        "request_stale.goal_returned_to_proposed",
        message!(
            messages,
            "request-stale-goal-returned-to-proposed",
            goal = MessageValue::Text(goal_key(goal))
        ),
    )
}

pub(super) async fn stale(
    write: &mut Write<'_>,
    caller: &Caller,
    mut row: space_person_request::Model,
    reason: StoredReason,
) -> Result<(), GoalError> {
    row.status = "stale".into();
    StoredReason::set_request(&reason, &mut row);
    row.decided_at = Some(stored_time(write.now_millis()?)?);
    save(write, caller, &row, REQUEST_STALE).await
}

pub(super) async fn save(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    kind: EventKind,
) -> Result<(), GoalError> {
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.clone().into_active_model().reset_all())
        .await?;
    let operation = write
        .current_operation()
        .ok_or_else(|| anyhow::anyhow!("Missing goal operation"))?;
    let before = if kind == REQUEST_CREATED {
        ""
    } else {
        "pending"
    };
    let (refs, mut metadata) = event_parts(row, before);
    if kind == REQUEST_RESOLVED
        && let Some(resolution) = &row.resolution_decision
    {
        metadata.insert("resolution".into(), json!(resolution));
    }
    if kind == REQUEST_RESOLVED
        && row.decided_channel.as_deref() == Some("relay")
        && let Some(decider) = row.decided_by
    {
        metadata.insert("recorded_for".into(), json!(decider));
    }
    write.record_kind_metadata(operation, kind, &caller.tenant_id, (refs, metadata));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::check_state::FAILED;
    use super::super::{GoalCheck, GoalCheckKind, GoalFindingSource, GoalText};
    use super::*;
    use crate::PersonRef;
    use chrono::Utc;
    use lorebay_http::ApiTime;

    fn standing(state: &str, token: Option<&str>) -> StandingCheck {
        let id = Uuid::now_v7();
        StandingCheck::builder()
            .check(GoalCheck {
                id,
                key: "C-1".into(),
                wording: GoalText { parts: Vec::new() },
                wording_version: 1,
                evidence_needed: None,
                kind: GoalCheckKind::PassFail,
                target: None,
                decider: None,
                state: state.into(),
                state_line: String::new(),
                state_finding: None,
                reset: None,
                findings: Vec::new(),
            })
            .setter(Some(GoalFinding {
                id,
                goal: id,
                check: id,
                wording_version: 1,
                source: GoalFindingSource {
                    by: PersonRef::builder().id(id).name("Agent").build(),
                    vendor: None,
                    sponsor: None,
                    token: token.map(|name| PersonRef::builder().id(id).name(name).build()),
                },
                independent: false,
                verdict: "passed".into(),
                reading: None,
                sets_state: true,
                evidence: None,
                recorded_at: ApiTime(Utc::now()),
                words: String::new(),
            }))
            .evidence_version_id(None)
            .corroboration(None)
            .build()
    }

    #[test]
    fn claimant_kind_counts_only_claimed_pass_token_checks() {
        let checks = vec![
            standing(CLAIMED_PASS, None),
            standing(CLAIMED_PASS, None),
            standing(CLAIMED_PASS, None),
            standing(FAILED, Some("ci-bot")),
        ];
        assert_eq!(claimant_kind(&checks), "agents");
        let with_token_claim = vec![
            standing(CLAIMED_PASS, None),
            standing(CLAIMED_PASS, Some("ci-bot")),
        ];
        assert_eq!(claimant_kind(&with_token_claim), "sources");
    }
}
