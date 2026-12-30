use crate::domain::person_request_apply::waiting_person_name;
use crate::domain::short_links::request_short_link;
use crate::domain::step_ups::spend_step_up;
use crate::entity::space_goal_proposal_version;
use crate::messages;
use sea_orm::{IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::change::goal_key;
use super::confirm::{
    decided, goal_relay_error, lock_decided_goal_scope, reject_person_quote, resolve,
    stale_request_error, withdrawn,
};
use super::confirmation::{self, Touched};
use super::finish::LockedGoal;
use std::collections::{BTreeMap, BTreeSet};

use super::pursuit::{PursuitTarget, apply_health, latest_row};
use super::read::render;
use super::write::enum_text;
use super::{DeciderRefusal, GoalEdits};
use super::{GoalError, GoalState, GoalWrite};
use crate::EventKind;
use crate::domain::agent_members::and_list;
use crate::domain::agent_only;
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::request_decide::{queue_answer_arrival, request_label};
use crate::domain::request_relays::{
    RelayAct, RelayContext, RelayTarget, refusal_words, relay_gate, relay_words,
};
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::stored::stored_id;
use crate::domain::task_input::validate_one_line;
use crate::entity::{space_goal, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    GoalTermCheckRepository, GoalTermsRepository, MemberRepository, PersonRequestRepository,
};
use crate::{Caller, GOAL_APPROVED, GOAL_DECLINED, Write, WriteOperation};

/// The exact proposal version the owner approves.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalApproval {
    #[serde(flatten)]
    #[builder(default = GoalEdits::default())]
    pub edit: GoalEdits,
    #[serde(skip)]
    #[builder(default = false)]
    pub from_step_up_page: bool,
    pub request: Option<String>,
    pub version: i64,
    pub quote: Option<String>,
}

/// The exact proposal version the owner declines; a blank `reason` records none.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalDecline {
    #[serde(skip)]
    #[builder(default = false)]
    pub from_step_up_page: bool,
    pub request: Option<String>,
    pub version: Option<i64>,
    #[serde(default)]
    pub reason: String,
    pub quote: Option<String>,
}

/// Approves the exact goal proposal or proposed change version.
pub async fn approve_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalApproval,
) -> Result<super::ConfirmGoalOutcome, GoalError> {
    decide(write, caller, target, (input, GoalDecision::Approve)).await
}

/// Declines a goal proposal or change without applying it.
pub async fn decline_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalDecline,
) -> Result<GoalWrite, GoalError> {
    let mut reason = Some(input.reason);
    let reason_limit = write.state().settings().core.texts.reason;
    super::input::optional(&mut reason, "reason", reason_limit, None)?;
    if let Some(reason) = &reason {
        validate_one_line(reason, reason_limit).map_err(|_| {
            super::input::invalid(
                "reason",
                lorebay_messages::message!(messages, "core-validation-failed-goal-reason-line"),
            )
        })?;
    }
    let (space, locked) =
        lock_decided_goal_scope(write, caller, target, WriteOperation::DeclineGoal).await?;
    let decision = (input.request.as_deref(), input.version);
    if let Some(request) =
        super::offer::declining_request(write, caller, &locked.goal, decision).await?
    {
        if input.version.is_some() {
            return Err(super::input::invalid(
                "version",
                lorebay_messages::message!(messages, "goal-offer-no-version"),
            ));
        }
        return super::offer::decide_offer(
            write,
            caller,
            (&space, &locked.goal, request),
            (false, reason, input.quote),
        )
        .await;
    }
    let version = input.version.ok_or_else(|| {
        super::input::invalid(
            "version",
            lorebay_messages::message!(messages, "goal-proposal-needs-version"),
        )
    })?;
    let approval = GoalApproval {
        edit: Default::default(),
        from_step_up_page: input.from_step_up_page,
        request: input.request,
        version,
        quote: input.quote,
    };
    decide_locked(
        write,
        caller,
        (space, locked),
        (approval, GoalDecision::Decline(reason)),
    )
    .await
    .and_then(|outcome| match outcome {
        super::ConfirmGoalOutcome::Done(goal) => Ok(*goal),
        super::ConfirmGoalOutcome::Waiting(_) => {
            Err(anyhow::anyhow!("A decline cannot wait for step-up").into())
        }
    })
}

#[derive(Clone, Debug)]
enum GoalDecision {
    Approve,
    Decline(Option<String>),
}

impl GoalDecision {
    fn operation(&self) -> WriteOperation {
        match self {
            Self::Approve => WriteOperation::ApproveGoal,
            Self::Decline(_) => WriteOperation::DeclineGoal,
        }
    }
    fn event(&self) -> EventKind {
        match self {
            Self::Approve => GOAL_APPROVED,
            Self::Decline(_) => GOAL_DECLINED,
        }
    }
    fn state(&self) -> GoalState {
        match self {
            Self::Approve => GoalState::Active,
            Self::Decline(_) => GoalState::Declined,
        }
    }
    fn act(&self) -> RelayAct {
        match self {
            Self::Approve => RelayAct::ApproveGoal,
            Self::Decline(_) => RelayAct::DeclineGoal,
        }
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Approve => "approve_goal",
            Self::Decline(_) => "decline_goal",
        }
    }
    fn text(&self) -> Option<&str> {
        match self {
            Self::Approve => None,
            Self::Decline(reason) => reason.as_deref(),
        }
    }
    fn resolution(self) -> (&'static str, Option<String>, RelayAct) {
        let name = self.name();
        let act = self.act();
        (
            name,
            match self {
                Self::Approve => None,
                Self::Decline(reason) => reason,
            },
            act,
        )
    }
}

async fn decide(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    (input, decision): (GoalApproval, GoalDecision),
) -> Result<super::ConfirmGoalOutcome, GoalError> {
    let (space, locked) =
        lock_decided_goal_scope(write, caller, target, decision.operation()).await?;
    decide_locked(write, caller, (space, locked), (input, decision)).await
}

async fn decide_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, mut locked): (AuthorizedSpace, LockedGoal),
    (mut input, decision): (GoalApproval, GoalDecision),
) -> Result<super::ConfirmGoalOutcome, GoalError> {
    let row = &locked.goal;
    super::confirm::require_decider(write.handle(), caller, decision.operation(), &space, row)
        .await?;
    reject_person_quote(caller, input.quote.as_deref())?;
    let mut request =
        lock_proposal_decision(write, caller, (&space, &locked), (&input, &decision)).await?;
    let relay =
        prepare_proposal_relay(write, caller, (row, &request), (&mut input, &decision)).await?;
    if request.status == "resolved" {
        return repeated(write, caller, locked.goal, &space)
            .await
            .map(|goal| super::ConfirmGoalOutcome::Done(Box::new(goal)));
    }
    if request.kind == "goal_change" {
        return decide_change(
            write,
            caller,
            (&space, &locked, request),
            (input, decision),
            relay.as_ref(),
        )
        .await;
    }
    edit_new_proposal(
        write,
        caller,
        (&space, &mut locked.goal, &mut request),
        (&input, &decision),
    )
    .await?;
    commit_decision(
        write,
        caller,
        (&space, &locked.goal, request),
        (input, decision),
        relay.as_ref(),
    )
    .await
    .map(|goal| super::ConfirmGoalOutcome::Done(Box::new(goal)))
}

async fn prepare_proposal_relay(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, request): (&space_goal::Model, &space_person_request::Model),
    (input, decision): (&mut GoalApproval, &GoalDecision),
) -> Result<Option<RelayContext>, GoalError> {
    let target = RelayTarget::Goal {
        goal: row,
        request: Some(request),
    };
    let sign_in = relay_gate(
        write,
        caller,
        target,
        (input.quote.is_some(), decision.act()),
    )
    .await
    .map_err(goal_relay_error)?;
    if matches!(decision, GoalDecision::Approve) && caller.is_agent() {
        kept_from_proposal_relay(write, caller, (row, request), sign_in.as_ref()).await?;
    }
    relay_words(
        write,
        caller,
        target,
        (sign_in, input.quote.take(), decision.act()),
    )
    .await
    .map_err(goal_relay_error)
}

async fn commit_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, row, request): (
        &AuthorizedSpace,
        &space_goal::Model,
        space_person_request::Model,
    ),
    (input, decision): (GoalApproval, GoalDecision),
    relay: Option<&RelayContext>,
) -> Result<GoalWrite, GoalError> {
    if matches!(decision, GoalDecision::Approve) {
        recheck_people(write, caller, space, row).await?;
    }
    let saved = activate(write, row, decision.state()).await?;
    let (operation, event, approved) = (
        decision.operation(),
        decision.event(),
        matches!(decision, GoalDecision::Approve),
    );
    let id = request.id;
    let proposal_version = request.target_version;
    resolve(
        write,
        caller,
        (row, request),
        decision.resolution(),
        (relay, input.from_step_up_page),
    )
    .await?;
    let answered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&id.to_string())
        .await?
        .ok_or(GoalError::NotFound)?;
    queue_answer_arrival(write, &answered, (super::health::now(write)?, None));
    if approved {
        record_terms(write, row, &answered).await?;
    }
    write.record_kind_metadata(
        operation,
        event,
        &caller.tenant_id,
        (
            vec![object_refs("goal", row.id, Some(row.space_id))],
            [("version".into(), json!(proposal_version))].into(),
        ),
    );
    render(
        (write.transaction(), write.state(), caller),
        saved,
        space,
        None,
    )
    .await
}

async fn request(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    (input, decision, reason): (&GoalApproval, &str, Option<&str>),
) -> Result<space_person_request::Model, GoalError> {
    let observed = selected_request(write, caller, (space, goal), input.request.as_deref()).await?;
    let row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(
            &goal.space_id.to_string(),
            ItemRef::parse(KeyKind::Request, &observed.id.to_string()),
        )
        .await?
        .ok_or(GoalError::NotFound)?;
    match row.status.as_str() {
        "pending"
            if goal.state == "proposed"
                || (row.kind == "goal_change" && goal.state == "active") =>
        {
            Ok(row)
        }
        "resolved"
            if row.decided_by == stored_id(caller.person_id())
                && row.resolution_decision.as_deref() == Some(decision)
                && row.resolution_text.as_deref() == reason =>
        {
            Ok(row)
        }
        "stale" => Err(stale_request_error(write, &request_label(&row), &row)),
        "withdrawn" => Err(withdrawn(write, caller, &row).await?),
        "pending" => Err(no_proposal(goal)),
        _ => Err(decided(write, caller, &row).await?),
    }
}

async fn selected_request(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    reference: Option<&str>,
) -> Result<space_person_request::Model, GoalError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let selected = if let Some(reference) = reference {
        reference.to_owned()
    } else {
        let pending: Vec<_> = repo
            .goal_proposals(&[goal.id])
            .await?
            .into_iter()
            .filter(|row| row.status == "pending")
            .collect();
        match pending.as_slice() {
            [row] => row.id.to_string(),
            [] if goal.state == "proposed" => {
                return super::proposal::open(write, caller, (goal, space)).await;
            }
            [] => return Err(no_proposal(goal)),
            rows => {
                return Err(super::input::invalid(
                    "request",
                    lorebay_messages::message!(
                        messages,
                        "core-validation-failed-goal-proposal-request",
                        requests = lorebay_messages::Value::Text(and_list(
                            &rows.iter().map(request_label).collect::<Vec<_>>()
                        ))
                    ),
                ));
            }
        }
    };
    repo.read(
        &goal.space_id.to_string(),
        ItemRef::parse(KeyKind::Request, &selected),
    )
    .await?
    .filter(|row| {
        matches!(row.kind.as_str(), "goal_proposal" | "goal_change") && row.goal_id == Some(goal.id)
    })
    .ok_or(GoalError::NotFound)
}

fn no_proposal(goal: &space_goal::Model) -> GoalError {
    GoalError::StateInvalid(lorebay_messages::message!(
        messages,
        "goal-state-invalid-proposal",
        goal = lorebay_messages::Value::Text(goal_key(goal)),
        state = lorebay_messages::Value::Text(goal.state.clone())
    ))
}

async fn activate(
    write: &mut Write<'_>,
    row: &space_goal::Model,
    state: GoalState,
) -> Result<space_goal::Model, GoalError> {
    let now = super::health::now(write)?;
    let mut updated = row.clone().into_active_model();
    updated.state = Set(enum_text(state)?);
    let mut facts = row.clone();
    facts.state = enum_text(state)?;
    if state == GoalState::Active {
        let active_since = now.fixed_offset();
        updated.active_since = Set(active_since);
        facts.active_since = active_since;
        let terms = GoalTermsRepository::builder()
            .connection(write.transaction())
            .build()
            .at_version(row.id, row.terms_version)
            .await?
            .ok_or(GoalError::NotFound)?;
        super::periods::open(write, &facts, &terms).await?;
    }
    let latest = latest_row(write, row.id).await?;
    apply_health(write, (row, updated, &facts), latest.as_ref(), now).await
}

async fn record_terms(
    write: &Write<'_>,
    goal: &space_goal::Model,
    request: &space_person_request::Model,
) -> Result<(), GoalError> {
    let repo = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build();
    let mut terms = repo
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?
        .into_active_model();
    terms.decision_id = Set(request.decision_id);
    terms.made_at = Set(request.decided_at.ok_or(GoalError::NotFound)?);
    terms.made_by_person_id = Set(request.decided_by.ok_or(GoalError::NotFound)?);
    let channel = if request.decided_channel.as_deref() == Some("relay") {
        let relay = crate::repository::RequestRelayRepository::builder()
            .connection(write.transaction())
            .build()
            .by_ids(request.tenant_id, request.decision_id.as_slice())
            .await?;
        if relay
            .first()
            .is_some_and(|relay| relay.channel == "chat_relay")
        {
            "chat"
        } else {
            "cli"
        }
    } else {
        request.decided_channel.as_deref().unwrap_or("web")
    };
    terms.made_channel = Set(channel.into());
    repo.update(terms).await?;
    Ok(())
}

async fn recheck_people(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    let checks = GoalTermCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?;
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let mut ids: BTreeSet<_> = checks.iter().filter_map(|c| c.decider_person_id).collect();
    ids.extend(
        terms
            .gates
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|gate| gate["person_id"].as_str().and_then(stored_id)),
    );
    check_decider_ids(write, caller, space, ids).await
}

async fn check_decider_ids(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    ids: BTreeSet<uuid::Uuid>,
) -> Result<(), GoalError> {
    if ids.is_empty() {
        return Ok(());
    }
    let members: BTreeMap<_, _> = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_space(&caller.tenant_id, &space.space.id.to_string())
        .await?
        .into_iter()
        .map(|m| (m.account_id, m.role))
        .collect();
    for id in ids {
        match members.get(&id).map(String::as_str) {
            None => {
                return Err(GoalError::DeciderNotAllowed(DeciderRefusal::NotMember {
                    space: space.space.name.clone(),
                }));
            }
            Some("viewer") => {
                return Err(GoalError::DeciderNotAllowed(DeciderRefusal::Viewer {
                    space: space.space.name.clone(),
                }));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

async fn kept_from_proposal_relay(
    write: &Write<'_>,
    caller: &Caller,
    (goal, request): (&space_goal::Model, &space_person_request::Model),
    sign_in: Option<&crate::RelaySignIn>,
) -> Result<(), GoalError> {
    let pursuing = latest_row(write, goal.id)
        .await?
        .is_some_and(|p| p.ended_at.is_none() && Some(p.agent_id) == caller.agent_id());
    if request.requester_agent_id != caller.agent_id() && !pursuing {
        return Ok(());
    }
    let words = refusal_words(
        write,
        caller,
        RelayTarget::Goal {
            goal,
            request: Some(request),
        },
        RelayAct::ApproveGoal,
    )
    .await
    .map_err(goal_relay_error)?;
    let detail = agent_only(format!(
        "{} {} proposed it or works on it, so {} approves it{} or through another of their agents.",
        words.prefix,
        words.agent,
        words.person,
        words.at()
    ));
    if crate::step_up_served(write.state().settings()) {
        return Err(GoalError::StepUpRelay {
            request_id: request.id,
            tool_name: sign_in.ok_or(GoalError::NotFound)?.tool_name.clone(),
            detail,
        });
    }
    Err(GoalError::RelayNotAllowed(detail))
}

async fn repeated(
    write: &mut Write<'_>,
    caller: &Caller,
    row: space_goal::Model,
    space: &AuthorizedSpace,
) -> Result<GoalWrite, GoalError> {
    write.finish_without_record();
    render(
        (write.transaction(), write.state(), caller),
        row,
        space,
        None,
    )
    .await
}

async fn decide_change(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, locked, mut request): (&AuthorizedSpace, &LockedGoal, space_person_request::Model),
    (input, decision): (GoalApproval, GoalDecision),
    relay: Option<&RelayContext>,
) -> Result<super::ConfirmGoalOutcome, GoalError> {
    let goal = &locked.goal;
    let mut version = super::change_proposal::version(write.transaction(), &request).await?;
    if goal.terms_version != version.base_terms_version {
        return Err(GoalError::ChangeStale {
            goal: goal_key(goal),
            current: goal.terms_version,
        });
    }
    let edited =
        review_approval(write, caller, (space, goal, &request), (&input, &decision)).await?;
    if let Some(wait) = change_step_up(
        write,
        caller,
        &request,
        (&input, &decision, relay),
        edited.as_ref().map(|(_, r)| r),
    )
    .await?
    {
        return Ok(super::ConfirmGoalOutcome::Waiting(wait));
    }
    if let Some((Some(draft), review)) = edited
        && review.edit_hash.is_some()
    {
        edited_revision(write, caller, (space, goal), &mut request, &draft).await?;
        version = super::change_proposal::version(write.transaction(), &request).await?;
    }
    let id = request.id;
    let approved = matches!(decision, GoalDecision::Approve);
    resolve(
        write,
        caller,
        (goal, request),
        decision.resolution(),
        (relay, input.from_step_up_page),
    )
    .await?;
    let answered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&id.to_string())
        .await?
        .ok_or(GoalError::NotFound)?;
    let target = (space, locked, &answered);
    let saved = apply_change(write, caller, target, (version, approved)).await?;
    queue_answer_arrival(
        write,
        &answered,
        (
            super::health::now(write)?,
            approved.then_some(saved.terms.version),
        ),
    );
    Ok(super::ConfirmGoalOutcome::Done(Box::new(saved)))
}

async fn recheck_draft(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    (goal, draft): (&space_goal::Model, &super::change::Draft),
) -> Result<(), GoalError> {
    if draft.checks.is_empty() {
        return Err(super::input::invalid(
            "checks",
            lorebay_messages::message!(messages, "core-validation-failed-goal-keep-check"),
        ));
    }
    let base = super::change::draft(write.transaction(), goal).await?;
    let checks = draft
        .checks
        .iter()
        .filter(|check| {
            !base.checks.iter().any(|old| {
                old.check_id == check.check_id
                    && old.decider_person_id == check.decider_person_id
                    && old.kind == check.kind
            })
        })
        .filter_map(|c| c.decider_person_id);
    let gates = draft
        .terms
        .gates
        .as_array()
        .into_iter()
        .flatten()
        .filter(|gate| {
            base.terms.gates.as_array().is_none_or(|old| {
                !old.iter()
                    .any(|old| old["id"] == gate["id"] && old["person_id"] == gate["person_id"])
            })
        })
        .filter_map(|g| g["person_id"].as_str().and_then(stored_id));
    check_decider_ids(write, caller, space, checks.chain(gates).collect()).await
}

async fn change_wait(
    write: &Write<'_>,
    caller: &Caller,
    request: &space_person_request::Model,
) -> Result<crate::StepUpWait, GoalError> {
    let waiting = waiting_person_name(write.transaction(), &caller.tenant_id, request, caller)
        .await
        .map_err(anyhow::Error::from)?;
    let link = request_short_link(write.state().settings(), &request.link_token);
    let destination = crate::step_up_served(write.state().settings())
        .then(|| link.clone())
        .flatten();
    let detail = lorebay_messages::message!(
        messages,
        "goal-change-step-up-wait",
        link = lorebay_messages::Value::Text(destination.clone().unwrap_or_default())
    );
    Ok(crate::StepUpWait::builder()
        .waiting_on(waiting)
        .request_id(request.id.to_string())
        .short_link(link)
        .destination(destination)
        .detail(detail)
        .build())
}

async fn lock_proposal_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, locked): (&AuthorizedSpace, &LockedGoal),
    (input, decision): (&GoalApproval, &GoalDecision),
) -> Result<space_person_request::Model, GoalError> {
    let row = &locked.goal;
    let observed = selected_request(write, caller, (space, row), input.request.as_deref()).await?;
    let scope = if !matches!(decision, GoalDecision::Approve) {
        super::change_proposal::TaskScope::None
    } else if observed.kind == "goal_change"
        && observed
            .values
            .as_ref()
            .is_some_and(|v| v["drop_reason"].is_string())
    {
        super::change_proposal::TaskScope::WithDescendants
    } else {
        super::change_proposal::TaskScope::Open
    };
    super::change_proposal::lock_tasks_and_requests(write, locked, scope, Some(observed.id))
        .await?;
    let request = request(
        write,
        caller,
        (space, row),
        (input, decision.name(), decision.text()),
    )
    .await?;
    if !decision_version(write, &request, input.version).await? {
        return Err(GoalError::ProposalVersionChanged {
            goal: goal_key(row),
            given: input.version,
            current: request.target_version,
        });
    }
    if request.status == "resolved"
        && (input.edit.has_edits() || input.version != request.target_version)
        && !super::edit_review::repeats_edits(
            (write.transaction(), write.state(), caller),
            (space, row, &request),
            input,
        )
        .await?
    {
        return Err(decided(write, caller, &request).await?);
    }
    Ok(request)
}

async fn change_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &space_person_request::Model,
    (input, decision, relay): (&GoalApproval, &GoalDecision, Option<&RelayContext>),
    review: Option<&super::EditReview>,
) -> Result<Option<crate::StepUpWait>, GoalError> {
    if matches!(decision, GoalDecision::Approve)
        && review.map_or_else(
            || {
                request
                    .values
                    .as_ref()
                    .is_some_and(|v| v["requires_step_up"] == true)
            },
            |r| r.requires_step_up,
        )
    {
        if caller.is_agent() {
            let detail = agent_only(
                "This change rewords a check. Its owner reviews and approves it in Lorebay.",
            );
            if crate::step_up_served(write.state().settings()) {
                return Err(GoalError::StepUpRelay {
                    request_id: request.id,
                    tool_name: relay.ok_or(GoalError::NotFound)?.sign_in.tool_name.clone(),
                    detail,
                });
            }
            return Err(GoalError::RelayNotAllowed(detail));
        }
        let spent = input.from_step_up_page
            && spend_step_up(
                write.transaction(),
                caller,
                crate::domain::step_ups::StepUpFor {
                    request: Some(request.id),
                    goal: None,
                    target: crate::StepUpTarget::GoalChange {
                        version: input.version,
                        edit_hash: review.and_then(|r| r.edit_hash.as_deref()),
                    },
                },
            )
            .await
            .map_err(goal_relay_error)?;
        if !spent {
            let mut wait = change_wait(write, caller, request).await?;
            wait.review = review
                .filter(|r| r.edit_hash.is_some())
                .cloned()
                .map(Box::new);
            write.finish_without_record();
            return Ok(Some(wait));
        }
    }
    Ok(None)
}

async fn apply_change(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, locked, answered): (&AuthorizedSpace, &LockedGoal, &space_person_request::Model),
    (version, approved): (space_goal_proposal_version::Model, bool),
) -> Result<GoalWrite, GoalError> {
    let goal = &locked.goal;
    let saved = if !approved {
        write.record_kind_metadata(
            crate::WriteOperation::DeclineGoal,
            crate::GOAL_CHANGE_DECLINED,
            &caller.tenant_id,
            (
                vec![object_refs("goal", goal.id, Some(goal.space_id))],
                Default::default(),
            ),
        );
        render(
            (write.transaction(), write.state(), caller),
            goal.clone(),
            space,
            None,
        )
        .await?
    } else if let Some(reason) = version.drop_reason {
        let tasks =
            super::finish::lock_open_with_descendants(write, goal.id, &[], &locked.goals).await?;
        let saved = super::finish::end_goal(
            write,
            caller,
            goal,
            (super::finish::Ending::Dropped(reason), tasks),
        )
        .await?;
        confirmation::sync(write, (caller, space), &saved, Touched::Nothing).await?;
        render(
            (write.transaction(), write.state(), caller),
            saved,
            space,
            None,
        )
        .await?
    } else {
        save_approved_change(write, caller, (space, locked, answered), version).await?
    };
    Ok(saved)
}

async fn edited_revision(
    write: &Write<'_>,
    caller: &Caller,
    (space, goal): (&AuthorizedSpace, &space_goal::Model),
    request: &mut space_person_request::Model,
    draft: &super::change::Draft,
) -> Result<(), GoalError> {
    let mut draft = draft.clone();
    draft.terms.edited = true;
    request.target_version += 1;
    let rationale = request
        .values
        .as_ref()
        .and_then(|v| v["rationale"].as_str())
        .unwrap_or_default()
        .to_owned();
    super::revise::store(
        write,
        caller,
        (goal, request),
        (Some(&draft), None, &rationale),
    )
    .await?;
    super::revise::refresh(write, caller, (space, goal), request, Some(&draft)).await
}

async fn save_approved_change(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, locked, answered): (&AuthorizedSpace, &LockedGoal, &space_person_request::Model),
    version: space_goal_proposal_version::Model,
) -> Result<GoalWrite, GoalError> {
    let goal = &locked.goal;
    let mut draft: super::change::Draft =
        serde_json::from_value(version.draft.ok_or(GoalError::NotFound)?)
            .map_err(anyhow::Error::from)?;
    recheck_draft(write, caller, space, (goal, &draft)).await?;
    let edited = draft.terms.edited;
    super::change::next_version(write, caller, goal, &mut draft).await?;
    if edited {
        let mut terms = draft.terms.clone().into_active_model();
        terms.edited = Set(true);
        GoalTermsRepository::builder()
            .connection(write.transaction())
            .build()
            .update(terms)
            .await?;
        draft.terms.edited = true;
    }
    let mut facts = goal.clone();
    facts.terms_version = draft.terms.version;
    record_terms(write, &facts, answered).await?;
    super::change::save_version(
        write,
        (caller, space),
        locked.clone(),
        draft,
        WriteOperation::ApproveGoal,
    )
    .await
}

async fn review_approval(
    write: &Write<'_>,
    caller: &Caller,
    target: (
        &AuthorizedSpace,
        &space_goal::Model,
        &space_person_request::Model,
    ),
    (input, decision): (&GoalApproval, &GoalDecision),
) -> Result<Option<(Option<super::change::Draft>, super::EditReview)>, GoalError> {
    if matches!(decision, GoalDecision::Approve) && input.edit.has_edits() {
        caller.person()?;
        return super::edit_review::review_edits(
            (write.transaction(), write.state(), caller),
            target,
            &input.edit,
        )
        .await
        .map(Some);
    }
    Ok(None)
}

async fn edit_new_proposal(
    write: &Write<'_>,
    caller: &Caller,
    (space, row, request): (
        &AuthorizedSpace,
        &mut space_goal::Model,
        &mut space_person_request::Model,
    ),
    (input, decision): (&GoalApproval, &GoalDecision),
) -> Result<(), GoalError> {
    if let Some((Some(draft), review)) =
        review_approval(write, caller, (space, row, request), (input, decision)).await?
        && review.edit_hash.is_some()
    {
        *row = super::revise::save_proposed(write, caller, row, &draft).await?;
        let saved = super::change::draft(write.transaction(), row).await?;
        edited_revision(write, caller, (space, row), request, &saved).await?;
    }
    Ok(())
}

async fn decision_version(
    write: &Write<'_>,
    request: &space_person_request::Model,
    given: i64,
) -> Result<bool, GoalError> {
    if given == request.target_version {
        return Ok(true);
    }
    if given < 1
        || request.status != "resolved"
        || request.resolution_decision.as_deref() != Some("approve_goal")
        || request.target_version.checked_sub(1) != Some(given)
    {
        return Ok(false);
    }
    let version = super::change_proposal::version(write.transaction(), request).await?;
    Ok(version.author_agent_id.is_none()
        && Some(version.author_person_id) == request.decided_by
        && version
            .draft
            .as_ref()
            .is_some_and(|d| d["terms"]["edited"] == true))
}
