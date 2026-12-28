use crate::messages;
use sea_orm::{IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::change::goal_key;
use super::confirm::{
    decided, goal_relay_error, lock_decided_goal, reject_person_quote, stale_request_error,
    withdrawn,
};
use super::requests::resolve;
use std::collections::{BTreeMap, BTreeSet};

use super::DeciderRefusal;
use super::pursuit::{PursuitTarget, apply_health, latest_row};
use super::read::render;
use super::write::enum_text;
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
    TaskRepository,
};
use crate::{Caller, GOAL_APPROVED, GOAL_DECLINED, Write, WriteOperation};

/// The exact proposal version the owner approves.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalApproval {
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
    pub version: i64,
    #[serde(default)]
    pub reason: String,
    pub quote: Option<String>,
}

/// Approves a proposed goal, activating its existing terms.
pub async fn approve_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalApproval,
) -> Result<GoalWrite, GoalError> {
    decide(write, caller, target, (input, GoalDecision::Approve)).await
}

/// Declines a proposed goal without discarding its terms.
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
    let approval = GoalApproval {
        from_step_up_page: input.from_step_up_page,
        request: input.request,
        version: input.version,
        quote: input.quote,
    };
    decide(
        write,
        caller,
        target,
        (approval, GoalDecision::Decline(reason)),
    )
    .await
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
    (mut input, decision): (GoalApproval, GoalDecision),
) -> Result<GoalWrite, GoalError> {
    let (space, row) = lock_decided_goal(write, caller, target, decision.operation()).await?;
    reject_person_quote(caller, input.quote.as_deref())?;
    if matches!(decision, GoalDecision::Approve) {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_open_under_goal(row.id)
            .await?;
    }
    let request = request(
        write,
        caller,
        (&space, &row),
        (&input, decision.name(), decision.text()),
    )
    .await?;
    if input.version != request.target_version {
        return Err(GoalError::ProposalVersionChanged {
            goal: goal_key(&row),
            given: input.version,
            current: request.target_version,
        });
    }
    let target = RelayTarget::Goal {
        goal: &row,
        request: Some(&request),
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
        kept_from_proposal_relay(write, caller, (&row, &request), sign_in.as_ref()).await?;
    }
    let relay = relay_words(
        write,
        caller,
        target,
        (sign_in, input.quote.take(), decision.act()),
    )
    .await
    .map_err(goal_relay_error)?;
    if request.status == "resolved" {
        return repeated(write, caller, row, &space).await;
    }
    commit_decision(
        write,
        caller,
        (&space, &row, request),
        (input, decision),
        relay.as_ref(),
    )
    .await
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
    queue_answer_arrival(write, &answered, super::health::now(write)?);
    if approved {
        record_terms(write, row, &answered).await?;
    }
    write.record_kind_metadata(
        operation,
        event,
        &caller.tenant_id,
        (
            vec![object_refs("goal", row.id, Some(row.space_id))],
            [("version".into(), json!(input.version))].into(),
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
    let row = selected_request(write, caller, (space, goal), input.request.as_deref()).await?;
    match row.status.as_str() {
        "pending" if goal.state == "proposed" => Ok(row),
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
    repo.locked(
        &goal.space_id.to_string(),
        ItemRef::parse(KeyKind::Request, &selected),
    )
    .await?
    .filter(|row| row.kind == "goal_proposal" && row.goal_id == Some(goal.id))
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
            .by_ids(&request.decision_id.into_iter().collect::<Vec<_>>())
            .await?;
        if relay.first().is_some_and(|relay| relay.via_chat) {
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
