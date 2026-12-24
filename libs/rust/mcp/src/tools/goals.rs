use lorebay_core::{
    CallTarget, Caller, Goal, GoalError, GoalQuery, LibraryState, NewFinding, PursuitTarget,
    TargetKind, Write, WriteOperation, get_goal_by_id, join_goal, list_goals, list_namespace_goals,
    pursue_goal, read_finding, release_goal,
};
use lorebay_http::WriteResult;
use serde_json::Value;

use super::{Arguments, ToolError, Written, first_id, recorded, value, write_once};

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
