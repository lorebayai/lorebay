use std::mem::take;

use lorebay_core::{
    CallTarget, Caller, ConfirmGoalOutcome, DecisionInput, Goal, GoalAccept, GoalAcknowledgement,
    GoalAnswer, GoalBlock, GoalConfirm, GoalError, GoalNotYetAnswer, GoalOffer, GoalQuery,
    LibraryState, NewFinding, NewPlanItem, NewPlanMilestone, NewPlanRevision, NewRound,
    NewRoundFinding, NewRoundFound, NewRoundReadBack, NewRoundUsed, PursuitTarget, RequestRead,
    TargetKind, Write, WriteOperation, accept_goal, ack_goal, answer_goal, block_goal,
    confirm_goal, get_goal_bearings, get_goal_by_id, get_goal_dead_ends, get_goal_done_condition,
    join_goal, list_goals, list_namespace_goals, not_yet_goal, offer_goal, pursue_goal,
    read_finding, read_plan_revision, read_pursuit, read_round, release_goal,
};
use lorebay_http::{ApiTime, WriteResult};
use rmcp::model::CallToolResult;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Arguments, ToolError, Written, first_id, record_id, recorded, value, write_once};
use crate::arguments::{goal_field_ids, id_only, task_id_only};

pub(super) async fn list(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let query = GoalQuery {
        view: args.optional_string("view"),
        state: args.optional_string("state"),
        health: args.optional_string("health"),
        owner: args.optional_string("owner"),
        pursuer: args.optional_string("pursuer"),
        order: args.optional_string("order"),
    };
    value(if let Some(space) = args.optional_id("space_id") {
        list_goals(state, caller, &space, query, args.page()?).await?
    } else {
        list_namespace_goals(state, caller, None, query, args.page()?).await?
    })
}

pub(super) async fn read(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    value(get_goal_by_id(state, caller, &args.goal_id()?, args.optional_i64("v")).await?)
}

pub(super) async fn pursue(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::PursueGoal, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let pursued = pursue_goal(write, caller, goal).await?;
        let outcome = recorded(pursued.goal.id);
        Ok::<_, ToolError>((pursued, outcome))
    })
    .await?;
    let pursued = match written {
        Written::First(pursued) => pursued,
        Written::Repeated(_) => read_pursuit(state, caller, &goal_id).await?,
    };
    value(WriteResult::done(pursued))
}

pub(super) async fn bearings(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id,
    };
    value(get_goal_bearings(state, caller, target).await?)
}

pub(super) async fn done_condition(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id,
    };
    value(get_goal_done_condition(state, caller, target).await?)
}

pub(super) async fn dead_ends(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id,
    };
    value(get_goal_dead_ends(state, caller, target, args.optional_i64("part")).await?)
}

pub(super) async fn bind(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_mode = args.string("goal_mode")?;
    let goal_id = args.goal_id()?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::BindGoal, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let (pursued, pursuit_id) =
            lorebay_core::bind_goal(write, caller, goal, &goal_mode).await?;
        let outcome = recorded(pursuit_id);
        Ok::<_, ToolError>((pursued, outcome))
    })
    .await?;
    let pursued = match written {
        Written::First(pursued) => pursued,
        Written::Repeated(outcome) => {
            lorebay_core::read_bound_goal(state, caller, &goal_id, first_id(&outcome)?).await?
        }
    };
    value(WriteResult::done(pursued))
}

pub(super) async fn join(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let operation = WriteOperation::JoinGoal;
    write_goal(state, caller, (args, operation), async |write, target| {
        join_goal(write, caller, target).await
    })
    .await
    .map(|(body, _)| body)
}

pub(super) async fn release(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let reason = args.string("reason")?;
    let operation = WriteOperation::ReleaseGoal;
    write_goal(state, caller, (args, operation), async |write, target| {
        release_goal(write, caller, target, &reason).await
    })
    .await
    .map(|(body, _)| body)
}

pub(super) async fn add_finding(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let check_id = args.id("check_id")?;
    let input = args.ask_input::<NewFinding>()?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::AddFinding, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let recorded_finding =
            lorebay_core::add_finding(write, caller, goal, &check_id, input.clone()).await?;
        let outcome = recorded(recorded_finding.finding.id);
        Ok::<_, ToolError>((recorded_finding, outcome))
    })
    .await?;
    let finding = match written {
        Written::First(finding) => finding,
        Written::Repeated(outcome) => {
            read_finding(state, caller, &goal_id, first_id(&outcome)?).await?
        }
    };
    value(WriteResult::done(finding))
}

#[derive(Deserialize)]
struct RoundArguments {
    spend: Option<lorebay_core::SpendInput>,
    headline: String,
    #[serde(default)]
    decisions: Vec<DecisionInput>,
    #[serde(default)]
    found: Vec<NewRoundFound>,
    #[serde(default)]
    findings: Vec<RoundFindingArguments>,
    #[serde(default)]
    used: Vec<RoundUsedArguments>,
    #[serde(default)]
    plan_read_back: Option<String>,
    #[serde(default)]
    read_backs: Vec<RoundReadBackArguments>,
}

#[derive(Deserialize)]
struct RoundReadBackArguments {
    suggestion_id: String,
    #[serde(rename = "as")]
    as_line: String,
}

#[derive(Deserialize)]
struct RoundFindingArguments {
    check_id: String,
    #[serde(flatten)]
    finding: NewFinding,
}

#[derive(Deserialize)]
struct RoundUsedArguments {
    task_id: String,
    version: i64,
}

pub(super) async fn add_round(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let parsed = args.ask_input::<RoundArguments>()?;
    let input = NewRound {
        headline: parsed.headline,
        spend: parsed.spend,
        decisions: parsed.decisions,
        found: parsed.found,
        findings: parsed
            .findings
            .into_iter()
            .map(|item| NewRoundFinding {
                check: id_only(item.check_id),
                finding: item.finding,
            })
            .collect(),
        used: parsed
            .used
            .into_iter()
            .map(|item| NewRoundUsed {
                task: task_id_only(item.task_id),
                version: item.version,
            })
            .collect(),
        plan_read_back: parsed.plan_read_back,
        read_backs: parsed
            .read_backs
            .into_iter()
            .map(|item| NewRoundReadBack {
                suggestion: id_only(item.suggestion_id),
                as_line: item.as_line,
            })
            .collect(),
    };
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::AddRound, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let round = Box::pin(lorebay_core::add_round(write, caller, goal, input.clone())).await?;
        let outcome = recorded(round.id);
        Ok::<_, ToolError>((round, outcome))
    })
    .await?;
    let round = match written {
        Written::First(round) => round,
        Written::Repeated(outcome) => {
            read_round(state, caller, &goal_id, first_id(&outcome)?).await?
        }
    };
    value(WriteResult::done(round))
}

#[derive(Deserialize)]
struct PlanRevisionArguments {
    base: i64,
    reason: String,
    #[serde(default)]
    round_cap: Option<i64>,
    #[serde(default)]
    addresses: Option<String>,
    #[serde(default)]
    milestones: Vec<PlanMilestoneArguments>,
    #[serde(default)]
    items: Vec<PlanItemArguments>,
}

#[derive(Deserialize)]
struct PlanMilestoneArguments {
    #[serde(default)]
    key: Option<String>,
    name: String,
    #[serde(default)]
    serves: Vec<String>,
}

#[derive(Deserialize)]
struct PlanItemArguments {
    #[serde(default)]
    task_id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    brief: Option<String>,
    #[serde(default)]
    blocked_by: Vec<String>,
    #[serde(default)]
    serves: Vec<String>,
    #[serde(default)]
    verifies: Vec<String>,
    #[serde(default)]
    follows_up: Option<String>,
    #[serde(default, rename = "for")]
    for_person: Option<String>,
    #[serde(default)]
    milestone: Option<String>,
}

fn plan_input(args: &Arguments) -> Result<NewPlanRevision, ToolError> {
    let parsed = args.ask_input::<PlanRevisionArguments>()?;
    Ok(NewPlanRevision {
        base: parsed.base,
        reason: parsed.reason,
        round_cap: parsed.round_cap,
        addresses: parsed.addresses.map(id_only),
        milestones: parsed
            .milestones
            .into_iter()
            .map(|milestone| NewPlanMilestone {
                key: milestone.key,
                name: milestone.name,
                serves: milestone.serves.into_iter().map(id_only).collect(),
            })
            .collect(),
        items: parsed
            .items
            .into_iter()
            .map(|item| NewPlanItem {
                task: item.task_id.map(task_id_only),
                title: item.title,
                brief: item.brief,
                blocked_by: item
                    .blocked_by
                    .into_iter()
                    .map(|value| {
                        if value.starts_with('#') {
                            value
                        } else {
                            task_id_only(value)
                        }
                    })
                    .collect(),
                serves: item.serves.into_iter().map(id_only).collect(),
                verifies: item.verifies.into_iter().map(id_only).collect(),
                follows_up: item.follows_up.map(task_id_only),
                for_person: item.for_person.map(id_only),
                milestone: item.milestone,
            })
            .collect(),
    })
}

pub(super) async fn revise_plan(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let input = plan_input(args)?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::RevisePlan, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let (_, id) = Box::pin(lorebay_core::revise_plan(
            write,
            caller,
            goal,
            input.clone(),
        ))
        .await?;
        Ok::<_, ToolError>((id, recorded(id)))
    })
    .await?;
    let id = match written {
        Written::First(id) => id,
        Written::Repeated(outcome) => first_id(&outcome)?,
    };
    let revision = read_plan_revision(state, caller, &goal_id, id).await?;
    value(WriteResult::done(revision))
}

pub(super) async fn suggest(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let input = args.goal_suggestion()?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::SuggestGoal, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let sent = lorebay_core::suggest_goal(write, caller, goal, input).await?;
        let id = record_id(&sent.id)?;
        Ok::<_, ToolError>((sent, recorded(id)))
    })
    .await?;
    let sent = match written {
        Written::First(sent) => sent,
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?.to_string();
            match lorebay_core::read_suggestion(
                state,
                caller,
                lorebay_core::SuggestionTarget {
                    path_space: None,
                    suggestion_id: &id,
                },
            )
            .await?
            {
                lorebay_core::RequestRead::Full(sent) => sent,
                lorebay_core::RequestRead::Waiting { .. } => return Err(ToolError::internal()),
            }
        }
    };
    let mut response = value(sent)?;
    response["outcome"] = json!("done");
    Ok(response)
}

pub(super) async fn not_yet(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = GoalNotYetAnswer {
        from_step_up_page: false,
        request: args.optional_string("request"),
        revision: None,
        reason: args.string("reason")?,
        quote: args.optional_string("quote"),
    };
    let operation = WriteOperation::NotYetGoal;
    write_goal(
        state,
        caller,
        (args, operation),
        async |write, target| match not_yet_goal(write, caller, target, input).await? {
            ConfirmGoalOutcome::Done(goal) => Ok(*goal),
            ConfirmGoalOutcome::Waiting(_) => Err(GoalError::Internal(anyhow::anyhow!(
                "Agent decision cannot return waiting"
            ))),
        },
    )
    .await
    .map(|(body, _)| body)
}

pub(super) async fn confirm(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = GoalConfirm {
        request: args.optional_string("request"),
        revision: args.optional_i64("revision"),
        passes: Vec::new(),
        confirm: args.optional_bool("confirm")?.unwrap_or(false),
        quote: args.optional_string("quote"),
    };
    let operation = WriteOperation::ConfirmGoal;
    write_goal(
        state,
        caller,
        (args, operation),
        async |write, target| match confirm_goal(write, caller, target, input).await? {
            ConfirmGoalOutcome::Done(goal) => Ok(*goal),
            ConfirmGoalOutcome::Waiting(_) => Err(GoalError::Internal(anyhow::anyhow!(
                "Agent confirmation cannot return waiting"
            ))),
        },
    )
    .await
    .map(|(body, _)| body)
}

async fn write_goal(
    state: &LibraryState,
    caller: &Caller,
    (args, operation): (&Arguments, WriteOperation),
    write: impl AsyncFnOnce(&mut Write<'_>, PursuitTarget<'_>) -> Result<Goal, GoalError> + Clone,
) -> Result<(Value, Option<Uuid>), ToolError> {
    let goal_id = args.goal_id()?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, operation, target);
    let written = write_once(state, call, async |context| {
        let target = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let goal = write(context, target).await?;
        let outcome = recorded(goal.id);
        Ok::<_, GoalWriteExit>((goal, outcome))
    })
    .await;
    let written = match written {
        Ok(written) => written,
        Err(error) => {
            let error = match error {
                GoalWriteExit::Goal(error) => error,
                GoalWriteExit::Transport(error) => return Err(error),
            };
            if let GoalError::StepUpRelay {
                request_id,
                tool_name,
                ..
            } = &error
            {
                lorebay_core::record_step_up_opener(
                    state,
                    caller,
                    *request_id,
                    Some(tool_name),
                    None,
                )
                .await?;
            }
            return Err(error.into());
        }
    };
    let mut goal = match written {
        Written::First(goal) => goal,
        Written::Repeated(_) => get_goal_by_id(state, caller, &goal_id, None).await?.goal,
    };
    let raised_request = goal.raised_request.take();
    let say = lorebay_core::relay_copy_say(state, caller, operation, &goal.id.to_string()).await?;
    let mut body = value(WriteResult::done(goal))?;
    if let Some(say) = say {
        body["say"] = serde_json::json!(say);
    }
    Ok((body, raised_request))
}

pub(super) async fn approve(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let mut input = args.ask_input::<lorebay_core::GoalApproval>()?;
    input.request = input.request.map(id_only);
    write_goal(
        state,
        caller,
        (args, WriteOperation::ApproveGoal),
        async |write, target| match lorebay_core::approve_goal(write, caller, target, input).await?
        {
            ConfirmGoalOutcome::Done(goal) => Ok(*goal),
            ConfirmGoalOutcome::Waiting(_) => Err(GoalError::Internal(anyhow::anyhow!(
                "Agent approval cannot return waiting"
            ))),
        },
    )
    .await
    .map(|(body, _)| body)
}
pub(super) async fn decline(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let mut input = args.ask_input::<lorebay_core::GoalDecline>()?;
    input.request = input.request.map(id_only);
    write_goal(
        state,
        caller,
        (args, WriteOperation::DeclineGoal),
        async |write, target| lorebay_core::decline_goal(write, caller, target, input).await,
    )
    .await
    .map(|(body, _)| body)
}
pub(super) async fn propose(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    let space = args.space_id()?;
    let mut input = args.ask_input::<lorebay_core::ProposedGoal>()?;
    for check in &mut input.checks {
        check.decider = check.decider.take().map(id_only);
    }
    for gate in &mut input.gates {
        gate.person = id_only(take(&mut gate.person));
    }
    let call = args.write_call(
        caller,
        WriteOperation::ProposeGoal,
        CallTarget::Space(&space),
    );
    let written = write_once(state, call, async |write| {
        let goal = lorebay_core::propose_goal(write, caller, &space, input).await?;
        let id = goal.id;
        Ok::<_, ToolError>((goal, recorded(id)))
    })
    .await?;
    let goal = match written {
        Written::First(goal) => goal,
        Written::Repeated(outcome) => {
            get_goal_by_id(state, caller, &first_id(&outcome)?.to_string(), None)
                .await?
                .goal
        }
    };
    let request_id = match &goal.proposed {
        Some(RequestRead::Full(proposed)) => Some(proposed.request.id),
        _ => None,
    };
    Ok((
        CallToolResult::structured(value(WriteResult::done(goal))?),
        request_id,
    ))
}

enum GoalWriteExit {
    Goal(GoalError),
    Transport(ToolError),
}
impl From<GoalError> for GoalWriteExit {
    fn from(error: GoalError) -> Self {
        Self::Goal(error)
    }
}
impl From<lorebay_http::IdempotencyError> for GoalWriteExit {
    fn from(error: lorebay_http::IdempotencyError) -> Self {
        Self::Transport(error.into())
    }
}
impl From<lorebay_core::SpaceError> for GoalWriteExit {
    fn from(error: lorebay_core::SpaceError) -> Self {
        Self::Transport(error.into())
    }
}
impl From<anyhow::Error> for GoalWriteExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Transport(error.into())
    }
}
pub(super) async fn add_spend_report(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let parsed = args.ask_input::<SpendArguments>()?;
    let input = lorebay_core::SpendInput {
        period: parsed.period,
        period_amount: parsed.period_amount,
        unsplit: parsed.unsplit,
        amount: parsed.amount,
        unit: parsed.unit,
        basis: parsed.basis,
        as_of: parsed.as_of,
    };
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::AddSpendReport, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let report = Box::pin(lorebay_core::add_spend_report(
            write,
            caller,
            goal,
            input.clone(),
        ))
        .await?;
        let outcome = recorded(report.id);
        Ok::<_, ToolError>((report, outcome))
    })
    .await?;
    let report = match written {
        Written::First(report) => report,
        Written::Repeated(outcome) => {
            lorebay_core::read_spend_report(state, caller, &goal_id, first_id(&outcome)?).await?
        }
    };
    value(WriteResult::done(report))
}

#[derive(Deserialize)]
struct SpendArguments {
    period: Option<i64>,
    period_amount: Option<f64>,
    unsplit: Option<f64>,
    amount: Option<f64>,
    unit: Option<String>,
    basis: Option<String>,
    as_of: Option<String>,
}

pub(super) async fn propose_change(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<(Value, Option<Uuid>), ToolError> {
    let mut input = args.ask_input::<lorebay_core::ProposedGoalChange>()?;
    goal_field_ids(&mut input.fields);
    write_goal(
        state,
        caller,
        (args, WriteOperation::ProposeGoalChange),
        async |write, target| lorebay_core::propose_goal_change(write, caller, target, input).await,
    )
    .await
}

pub(super) async fn add_goal_update(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    let mut input = args.ask_input::<lorebay_core::NewGoalUpdate>()?;
    for check in &mut input.verified {
        check.check = id_only(take(&mut check.check));
    }
    for result in &mut input.results {
        result.task = task_id_only(take(&mut result.task));
    }
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::AddGoalUpdate, target);
    let written = write_once(state, call, async |write| {
        let goal = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let report = Box::pin(lorebay_core::add_goal_update(
            write,
            caller,
            goal,
            input.clone(),
        ))
        .await?;
        let outcome = recorded(report.id);
        Ok::<_, ToolError>((report, outcome))
    })
    .await?;
    let report = match written {
        Written::First(report) => report,
        Written::Repeated(outcome) => {
            lorebay_core::read_goal_update(state, caller, &goal_id, first_id(&outcome)?).await?
        }
    };
    value(WriteResult::done(report))
}

pub(super) async fn history(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.goal_id()?;
    value(
        lorebay_core::get_goal_history(
            state,
            caller,
            PursuitTarget {
                path_space: None,
                goal_id: &goal_id,
            },
            args.goal_history(),
        )
        .await?,
    )
}

pub(super) async fn outline(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.id("goal_id")?;
    let target = PursuitTarget {
        path_space: None,
        goal_id: &goal_id,
    };
    value(
        lorebay_core::read_goal_outline_text(state, caller, target, args.goal_outline_text())
            .await?,
    )
}

pub(super) async fn block(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = GoalBlock {
        on: args.string("on")?,
        needs: args.string("needs")?,
    };
    write_goal(
        state,
        caller,
        (args, WriteOperation::BlockGoal),
        async |write, target| block_goal(write, caller, target, input).await,
    )
    .await
    .map(|(body, _)| body)
}

pub(super) async fn answer(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = GoalAnswer {
        request: args.optional_string("request"),
        answer: args.string("answer")?,
        quote: args.optional_string("quote"),
    };
    write_goal(
        state,
        caller,
        (args, WriteOperation::AnswerGoal),
        async |write, target| answer_goal(write, caller, target, input).await,
    )
    .await
    .map(|(body, _)| body)
}

pub(super) async fn ack(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let by = ApiTime::parse_utc(&args.string("by")?).ok_or_else(|| {
        ToolError::validation_field("by", "invalid", "Give an RFC 3339 time in UTC.")
    })?;
    let input = GoalAcknowledgement {
        request: args.optional_string("request"),
        by,
        quote: args.optional_string("quote"),
    };
    write_goal(
        state,
        caller,
        (args, WriteOperation::AckGoal),
        async |write, target| ack_goal(write, caller, target, input).await,
    )
    .await
    .map(|(body, _)| body)
}

pub(super) async fn accept(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = args.ask_input::<GoalAccept>()?;
    write_goal(
        state,
        caller,
        (args, WriteOperation::AcceptGoal),
        async |write, target| accept_goal(write, caller, target, input).await,
    )
    .await
    .map(|(body, _)| body)
}

pub(super) async fn offer(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = args.ask_input::<GoalOffer>()?;
    write_goal(
        state,
        caller,
        (args, WriteOperation::OfferGoal),
        async |write, target| offer_goal(write, caller, target, input).await,
    )
    .await
    .map(|(body, _)| body)
}
