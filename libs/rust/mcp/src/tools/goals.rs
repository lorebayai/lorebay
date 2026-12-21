use lorebay_core::{
    Caller, GoalQuery, LibraryState, get_goal_by_id, list_goals, list_namespace_goals,
};
use serde_json::Value;

use super::{Arguments, ToolError, value};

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
