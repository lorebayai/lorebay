use lorebay_core::{
    CallTarget, Caller, ConfirmGoalOutcome, DecisionInput, Goal, GoalConfirm, GoalError,
    GoalNotYetAnswer, GoalQuery, LibraryState, NewFinding, NewRound, NewRoundFinding,
    NewRoundFound, NewRoundUsed, PursuitTarget, TargetKind, Write, WriteOperation, confirm_goal,
    get_goal_by_id, join_goal, list_goals, list_namespace_goals, not_yet_goal, pursue_goal,
    read_finding, read_round, release_goal,
};
use lorebay_http::{WriteOutcome, WriteResult};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Arguments, ToolError, Written, first_id, recorded, value, write_once};
use crate::arguments::{id_only, task_id_only};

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
    value(get_goal_by_id(state, caller, &args.id("goal_id")?, args.optional_i64("v")).await?)
}

pub(super) async fn pursue(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let operation = WriteOperation::PursueGoal;
    write_goal(state, caller, (args, operation), async |write, target| {
        pursue_goal(write, caller, target).await
    })
    .await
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
}

pub(super) async fn add_finding(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.id("goal_id")?;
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
    headline: String,
    #[serde(default)]
    decisions: Vec<DecisionInput>,
    #[serde(default)]
    found: Vec<NewRoundFound>,
    #[serde(default)]
    findings: Vec<RoundFindingArguments>,
    #[serde(default)]
    used: Vec<RoundUsedArguments>,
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
    let goal_id = args.id("goal_id")?;
    let parsed = args.ask_input::<RoundArguments>()?;
    let input = NewRound {
        headline: parsed.headline,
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

pub(super) async fn not_yet(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let input = GoalNotYetAnswer {
        request: args.optional_string("request"),
        reason: args.string("reason")?,
        quote: args.optional_string("quote"),
    };
    let operation = WriteOperation::NotYetGoal;
    write_goal(state, caller, (args, operation), async |write, target| {
        not_yet_goal(write, caller, target, input).await
    })
    .await
}

pub(super) async fn confirm(
    state: &LibraryState,
    caller: &Caller,
    args: &Arguments,
) -> Result<Value, ToolError> {
    let goal_id = args.id("goal_id")?;
    let input = GoalConfirm {
        request: args.optional_string("request"),
        revision: args.optional_i64("revision"),
        passes: args.optional_string_list("passes")?.unwrap_or_default(),
        confirm: args.optional_bool("confirm")?.unwrap_or(false),
        quote: args.optional_string("quote"),
    };
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, WriteOperation::ConfirmGoal, target);
    let written = write_once(state, call, async |write| {
        let target = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        match confirm_goal(write, caller, target, input).await? {
            ConfirmGoalOutcome::Done(goal) => {
                let outcome = recorded(goal.id);
                Ok::<_, ToolError>((Ok(goal), outcome))
            }
            ConfirmGoalOutcome::Waiting(wait) => {
                let id = Uuid::parse_str(&wait.request_id).map_err(|_| ToolError::internal())?;
                Ok((Err(wait), recorded(id)))
            }
        }
    })
    .await?;
    match written {
        Written::First(Ok(goal)) => value(WriteResult::done(*goal)),
        Written::Repeated(_) => {
            let goal = get_goal_by_id(state, caller, &goal_id, None).await?.goal;
            value(WriteResult::done(goal))
        }
        Written::First(Err(wait)) => Ok(json!({
            "outcome": WriteOutcome::Waiting,
            "waiting_on": wait.waiting_on,
            "request_id": wait.request_id,
            "short_link": wait.short_link,
            "say": wait.detail,
        })),
    }
}

async fn write_goal(
    state: &LibraryState,
    caller: &Caller,
    (args, operation): (&Arguments, WriteOperation),
    write: impl AsyncFnOnce(&mut Write<'_>, PursuitTarget<'_>) -> Result<Goal, GoalError> + Clone,
) -> Result<Value, ToolError> {
    let goal_id = args.id("goal_id")?;
    let target = CallTarget::Object(TargetKind::Goal, &goal_id);
    let call = args.write_call(caller, operation, target);
    let written = write_once(state, call, async |context| {
        let target = PursuitTarget {
            path_space: None,
            goal_id: &goal_id,
        };
        let goal = write(context, target).await?;
        let outcome = recorded(goal.id);
        Ok::<_, ToolError>((goal, outcome))
    })
    .await?;
    let goal = match written {
        Written::First(goal) => goal,
        Written::Repeated(_) => get_goal_by_id(state, caller, &goal_id, None).await?.goal,
    };
    value(WriteResult::done(goal))
}
