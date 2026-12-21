use rmcp::model::Tool;
use serde_json::json;

use super::{ToolName, paged, space_id, tool};

pub(super) fn list_goals() -> (ToolName, Tool) {
    tool(
        ToolName::ListGoals,
        "List a space's goals with their health, checks, budget and owner. Omit space_id to list the goals you pursue across your spaces. Narrow with view, state, health, owner or pursuer; order by health or deadline. Repeat the same filters with cursor to read the next page.",
        paged(json!({
            "space_id":space_id(),
            "view":{"type":"string","enum":["active","waiting","mine","repeating","finished"]},
            "state":{"type":"string","enum":["proposed","active","achieved","dropped","declined"]},
            "health":{"type":"string","enum":["off_track","blocked_goal","at_risk","update_missing","on_track","proposed"]},
            "owner":{"type":"string","format":"uuid"}, "pursuer":{"type":"string","format":"uuid"},
            "order":{"type":"string","enum":["health","deadline"]}
        })),
        &[],
        true,
    )
}

pub(super) fn get_goal() -> (ToolName, Tool) {
    tool(
        ToolName::GetGoal,
        "Read a goal's terms, checks, health and ownership by goal_id. Pass v to read an earlier terms version. Use the goal ID returned by list_goals; a space-local G key is not an ID.",
        json!({"goal_id":{"type":"string"}, "v":{"type":"integer","minimum":1}}),
        &["goal_id"],
        true,
    )
}
