use lorebay_core::TASK_REASON_MAX_CHARACTERS;
use rmcp::model::Tool;
use serde_json::json;

use super::{ToolName, paged, space_id, tool};

pub(super) fn tools() -> Vec<(ToolName, Tool)> {
    vec![
        get_goal(),
        list_goals(),
        pursue_goal(),
        join_goal(),
        release_goal(),
        add_finding(),
        add_round(),
        revise_plan(),
    ]
}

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

pub(super) fn pursue_goal() -> (ToolName, Tool) {
    tool(
        ToolName::PursueGoal,
        "Start working on an active goal by goal_id; one agent pursues a goal at a time. Asking again while you pursue it changes nothing. While another agent pursues it the call is refused with goal.pursued, naming that agent and the person it works for. A goal you verify is refused with goal.role_held. Returns outcome done, the goal with its pursuer, its current plan or null, and say, a handover read-back instruction when taking over with a plan, or null.",
        json!({"goal_id":{"type":"string"}}),
        &["goal_id"],
        false,
    )
}

pub(super) fn join_goal() -> (ToolName, Tool) {
    tool(
        ToolName::JoinGoal,
        "Join an active goal by goal_id as one of its verifying agents, so you can record findings on its checks; asking again changes nothing. Your pass counts when neither you nor the person you work for ever worked on the goal through any agent. No agent both pursues and verifies a goal: that is refused with goal.role_held, and you can't stop verifying. Returns outcome done and the goal with its verifiers.",
        json!({"goal_id":{"type":"string"}}),
        &["goal_id"],
        false,
    )
}

pub(super) fn release_goal() -> (ToolName, Tool) {
    tool(
        ToolName::ReleaseGoal,
        "Stop working on a goal you pursue, by goal_id, with a one-line reason saying why. Refused with goal.not_pursuer when you don't pursue it. Returns outcome done and the goal with released.",
        json!({"goal_id":{"type":"string"}, "reason":{"type":"string", "minLength":1, "maxLength":TASK_REASON_MAX_CHARACTERS}}),
        &["goal_id", "reason"],
        false,
    )
}

pub(super) fn add_finding() -> (ToolName, Tool) {
    tool(
        ToolName::AddFinding,
        "Record what you found on a check of a goal you pursue or verify, by goal_id and check_id. Send verdict, pass or fail, or on a target check reading with value and unit, in the check's own unit. evidence is an http or https link; a pass without one counts as no pass. wording_version is the check's wording_version as you read it; a check reworded since is refused with goal.check_changed. Your pass is a claim until someone else checks it, unless you verify the goal and neither you nor the person you work for ever worked on it through any agent; your failure marks the check failed. Returns outcome done and the finding, the check and say, a sentence on what it means.",
        json!({
            "goal_id":{"type":"string"},
            "check_id":{"type":"string"},
            "verdict":{"type":"string","enum":["pass","fail"]},
            "reading":{"type":"object","properties":{"value":{"type":"number"},"unit":{"type":"string"}},"required":["value","unit"],"additionalProperties":false},
            "evidence":{"type":"string"},
            "wording_version":{"type":"integer","minimum":1}
        }),
        &["goal_id", "check_id"],
        false,
    )
}

pub(super) fn add_round() -> (ToolName, Tool) {
    let reading = json!({"type":"object","properties":{"value":{"type":"number"},"unit":{"type":"string"}},"required":["value","unit"],"additionalProperties":false});
    tool(
        ToolName::AddRound,
        "Record one round of pursuit on a goal you pursue, by goal_id, with a headline and optional decisions, found facts, check findings (using check_id), used task results (using task_id and version), and plan_read_back (one-line handover read-back). Returns outcome done with the round id, number and recorded findings.",
        json!({
            "goal_id":{"type":"string"},
            "headline":{"type":"string","minLength":1,"maxLength":200},
            "decisions":{"type":"array","items":{"type":"object","properties":{"choice":{"type":"string"},"reason":{"type":"string"},"alternatives_ruled_out":{"type":"string"},"dead_ends":{"type":"string"}},"required":["choice"],"additionalProperties":false}},
            "found":{"type":"array","items":{"type":"object","properties":{"words":{"type":"string"},"evidence_link":{"type":"string"}},"required":["words"],"additionalProperties":false}},
            "findings":{"type":"array","items":{"type":"object","properties":{"check_id":{"type":"string"},"verdict":{"type":"string","enum":["pass","fail"]},"reading":reading,"evidence":{"type":"string"},"wording_version":{"type":"integer","minimum":1}},"required":["check_id"],"additionalProperties":false}},
            "used":{"type":"array","items":{"type":"object","properties":{"task_id":{"type":"string"},"version":{"type":"integer","minimum":1}},"required":["task_id","version"],"additionalProperties":false}},
            "plan_read_back":{"type":"string","minLength":1,"maxLength":20000}
        }),
        &["goal_id", "headline"],
        false,
    )
}

pub(super) fn revise_plan() -> (ToolName, Tool) {
    let ids = json!({"type":"array","items":{"type":"string"}});
    let milestone = json!({
        "type":"object",
        "properties":{"key":{"type":"string"}, "name":{"type":"string"}, "serves":ids},
        "required":["name"],
        "additionalProperties":false
    });
    let item = json!({
        "type":"object",
        "properties":{
            "task_id":{"type":"string"},
            "title":{"type":"string"},
            "brief":{"type":"string"},
            "blocked_by":ids,
            "serves":ids,
            "verifies":ids,
            "follows_up":{"type":"string"},
            "for":{"type":"string"},
            "milestone":{"type":"string"}
        },
        "additionalProperties":false
    });
    tool(
        ToolName::RevisePlan,
        "Submit a full revised plan for a goal you pursue by goal_id against its base revision (0 for first plan) with a one-line reason, optional round_cap, milestones (key M<n> or omitted for new, name, serves check IDs), and items (existing task_id or new title and brief, blocked_by task IDs or #<n>, serves/verifies check IDs, follows_up task ID, for person ID, milestone M<n> or #<n>). All references besides M<n> and #<n> take IDs alone. Returns outcome done with the recorded plan revision, created/canceled/flagged tasks, diff and say.",
        json!({
            "goal_id":{"type":"string"},
            "base":{"type":"integer","minimum":0},
            "reason":{"type":"string","minLength":1,"maxLength":TASK_REASON_MAX_CHARACTERS},
            "round_cap":{"type":"integer","minimum":1},
            "milestones":{"type":"array","items":milestone},
            "items":{"type":"array","items":item}
        }),
        &["goal_id", "base", "reason"],
        false,
    )
}
