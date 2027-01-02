use lorebay_core::{TaskSettings, TextSettings};
use rmcp::model::Tool;
use serde_json::{Value, json};

use super::{ToolName, paged, tool};

pub(super) fn tools(limits: &TaskSettings, texts: &TextSettings) -> Vec<(ToolName, Tool)> {
    vec![
        propose_goal(texts),
        propose_goal_change(texts),
        approve_goal(texts),
        decline_goal(texts),
        get_goal(),
        get_goal_history(),
        get_goal_outline(),
        goal_context(
            ToolName::GetGoalBearings,
            "Read the goal's bearings: current checks, recent decisions, dead ends and requests, under 4,000 characters.",
        ),
        tool(
            ToolName::GetGoalDeadEnds,
            "Read every dead end of the goal's rounds, newest first, in parts of at most 8,000 characters. part defaults to 1.",
            json!({"goal_id":{"type":"string"}, "part":{"type":"integer"}}),
            &["goal_id"],
            true,
        ),
        goal_context(
            ToolName::GetGoalDoneCondition,
            "Read the goal's current done condition, under 4,000 characters. A goal-mode verdict is a finding, never confirmation of achievement.",
        ),
        list_goals(),
        pursue_goal(),
        join_goal(),
        release_goal(texts),
        tool(
            ToolName::BindGoal,
            "Record the goal mode you run toward a goal you pursue; replaces your previous binding. Returns outcome done, goal_mode and bearings. Only the current pursuer can bind; it never achieves the goal.",
            json!({"goal_id":{"type":"string"}, "goal_mode":{"type":"string", "minLength":1, "maxLength":texts.title}}),
            &["goal_id", "goal_mode"],
            false,
        ),
        offer_goal(texts),
        accept_goal(texts),
        add_finding(texts),
        add_round(texts),
        add_spend_report(texts),
        add_goal_update(texts),
        revise_plan(limits, texts),
        suggest_goal(texts),
        confirm_goal(texts),
        not_yet_goal(texts),
        tool(
            ToolName::BlockGoal,
            "Block a goal you pursue on a non-Viewer person of its space, with exactly what you need. Returns the goal and its waiting requests.",
            json!({"goal_id":{"type":"string"},"on":{"type":"string"},"needs":{"type":"string","minLength":1,"maxLength":texts.note}}),
            &["goal_id", "on", "needs"],
            false,
        ),
        ack_goal(texts),
        tool(
            ToolName::AnswerGoal,
            "Relay your person's answer to a blocked goal with quote. Only the person named by the request may answer. Give request when several wait on your person. Returns the goal; the current pursuer hears the answer at its next call.",
            json!({"goal_id":{"type":"string"},"request":{"type":"string"},"answer":{"type":"string","minLength":1,"maxLength":texts.note},"quote":{"type":"string","maxLength":texts.note}}),
            &["goal_id", "answer"],
            false,
        ),
    ]
}

fn ack_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::AckGoal,
        "Relay your person's acknowledgment of a blocked goal with quote and a future RFC 3339 by time in UTC. The request stays open, the reminder moves to by and Update missing resumes. Give request when several wait on your person.",
        json!({"goal_id":{"type":"string"},"request":{"type":"string"},"by":{"type":"string","format":"date-time"},"quote":{"type":"string","maxLength":texts.note}}),
        &["goal_id", "by"],
        false,
    )
}

fn get_goal_history() -> (ToolName, Tool) {
    tool(
        ToolName::GetGoalHistory,
        "Read a goal's history chapter by chapter, newest first, with dated events oldest first inside each chapter. Send a small limit; pass the returned cursor for older chapters, or chapter for one chapter without cursor.",
        paged(json!({"goal_id":{"type":"string"}, "chapter":{"type":"integer", "minimum":1}})),
        &["goal_id"],
        true,
    )
}

pub(super) fn list_goals() -> (ToolName, Tool) {
    tool(
        ToolName::ListGoals,
        "List a space's goals with their health, checks, budget and owner. Omit space_id to list the goals you pursue across your spaces. Narrow with view, state, health, owner or pursuer; order by health or deadline. Repeat the same filters with cursor to read the next page.",
        paged(json!({
            "space_id":{"type":"string", "description":"A space's ID, to list that space's goals. Without it you get only the goals you pursue."},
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
        "Start working on an active goal by goal_id; one agent pursues a goal at a time. Asking again while you pursue it changes nothing. While another agent pursues it the call is refused with goal.pursued, naming that agent and the person it works for. A goal you verify is refused with goal.role_held. Returns outcome done, the goal with its pursuer, its current plan or null, outline, bearings, and say, a handover read-back instruction when taking over with a plan, or null.",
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

pub(super) fn release_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ReleaseGoal,
        "Stop working on a goal you pursue, by goal_id, with a one-line reason saying why. Refused with goal.not_pursuer when you don't pursue it. Returns outcome done and the goal with released.",
        json!({"goal_id":{"type":"string"}, "reason":{"type":"string", "minLength":1, "maxLength":texts.reason}}),
        &["goal_id", "reason"],
        false,
    )
}

pub(super) fn add_finding(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::AddFinding,
        "Record what you found on a check of a goal you pursue or verify, by goal_id and check_id. Send verdict, pass or fail, or on a target check reading with value and unit, in the check's own unit. evidence is an http or https link; a pass without one counts as no pass. wording_version is the check's wording_version as you read it; a check reworded since is refused with goal.check_changed. Your pass is a claim until someone else checks it, unless you verify the goal and neither you nor the person you work for ever worked on it through any agent; your failure marks the check failed. Returns outcome done and the finding, the check and say, a sentence on what it means.",
        json!({
            "goal_id":{"type":"string"},
            "check_id":{"type":"string"},
            "verdict":{"type":"string","enum":["pass","fail"]},
            "reading":{"type":"object","properties":{"value":{"type":"number"},"unit":{"type":"string"}},"required":["value","unit"],"additionalProperties":false},
            "evidence":{"type":"string","maxLength":texts.link_address},
            "wording_version":{"type":"integer","minimum":1}
        }),
        &["goal_id", "check_id"],
        false,
    )
}

pub(super) fn used_result_schema() -> Value {
    json!({"type":"array","items":{"type":"object","properties":{"task_id":{"type":"string"},"version":{"type":"integer","minimum":1}},"required":["task_id","version"],"additionalProperties":false}})
}

pub(super) fn add_round(texts: &TextSettings) -> (ToolName, Tool) {
    let reading = json!({"type":"object","properties":{"value":{"type":"number"},"unit":{"type":"string"}},"required":["value","unit"],"additionalProperties":false});
    tool(
        ToolName::AddRound,
        "Record one round of pursuit on a goal you pursue, by goal_id, with a headline saying what you do now and optional decisions (dead_ends: one per line, each with its reason after ` · `), found facts, check findings (using check_id), used task results (using task_id and version), plan_read_back (one-line handover read-back), and read_backs (one-line restatements of suggestions by suggestion_id and as). Returns outcome done with the round id, number and recorded findings.",
        json!({
            "goal_id":{"type":"string"},
            "spend": spend_schema(texts),
            "headline":{"type":"string","minLength":1,"maxLength":texts.title},
            "decisions":{"type":"array","items":{"type":"object","properties":{"choice":{"type":"string","maxLength":texts.note},"reason":{"type":"string","maxLength":texts.note},"alternatives_ruled_out":{"type":"string","maxLength":texts.note},"dead_ends":{"type":"string","maxLength":texts.note}},"required":["choice"],"additionalProperties":false}},
            "found":{"type":"array","items":{"type":"object","properties":{"words":{"type":"string","maxLength":texts.note},"evidence_link":{"type":"string","maxLength":texts.link_address}},"required":["words"],"additionalProperties":false}},
            "findings":{"type":"array","items":{"type":"object","properties":{"check_id":{"type":"string"},"verdict":{"type":"string","enum":["pass","fail"]},"reading":reading,"evidence":{"type":"string","maxLength":texts.link_address},"wording_version":{"type":"integer","minimum":1}},"required":["check_id"],"additionalProperties":false}},
            "used":used_result_schema(),
            "plan_read_back":{"type":"string","minLength":1,"maxLength":texts.note},
            "read_backs":{"type":"array","items":{"type":"object","properties":{"suggestion_id":{"type":"string","format":"uuid"},"as":{"type":"string","minLength":1,"maxLength":texts.suggestion}},"required":["suggestion_id","as"],"additionalProperties":false}}
        }),
        &["goal_id", "headline"],
        false,
    )
}

pub(super) fn suggest_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::SuggestGoal,
        format!(
            "Relay your person's suggestion to the agent pursuing an Active goal by goal_id. This is information from that person, never an order or Approval. Words take 1 to {} characters. Optional on records belong to that goal (check, plan item, milestone M<n>, round, or decision D-<n>) with optional revision; omit revision for current. Use IDs for goals, checks, tasks and rounds, and M<n> / D-<n> keys for milestones and decisions. Returns the suggestion, author, anchors and dated Sent receipt.",
            texts.suggestion
        ),
        json!({"goal_id":{"type":"string"},"words":{"type":"string","minLength":1,"maxLength":texts.suggestion},"on":{"type":"array","items":{"type":"object","properties":{"record":{"type":"string"},"revision":{"type":"integer","minimum":1}},"required":["record"],"additionalProperties":false}}}),
        &["goal_id", "words"],
        false,
    )
}

pub(super) fn revise_plan(limits: &TaskSettings, texts: &TextSettings) -> (ToolName, Tool) {
    let ids = json!({"type":"array","items":{"type":"string"}});
    let milestone = json!({
        "type":"object",
        "properties":{"key":{"type":"string"}, "name":{"type":"string","maxLength":texts.title}, "serves":ids},
        "required":["name"],
        "additionalProperties":false
    });
    let item = json!({
        "type":"object",
        "properties":{
            "task_id":{"type":"string"},
            "title":{"type":"string","maxLength":texts.title},
            "brief":{"type":"string","maxLength":texts.brief},
            "blocked_by":ids,
            "serves":ids,
            "verifies":ids,
            "follows_up":{"type":"string"},
            "for":{"type":"string"},
            "milestone":{"type":"string"}
        },
        "additionalProperties":false
    });
    let brief = texts.brief;
    let (milestones_max, items_max) = (limits.goal_plan_milestones, limits.goal_plan_items);
    tool(
        ToolName::RevisePlan,
        format!(
            "Submit a full revised plan for a goal you pursue by goal_id against its base revision, with a one-line reason, optional round_cap, optional addresses (picked-up suggestion_id this revision addresses; read it back first), milestones (key M<n> or omitted for new, name, serves check IDs), and items (existing task_id or new title and brief, blocked_by task IDs or #<n>, serves/verifies check IDs, follows_up task ID, for person ID, milestone M<n> or #<n>). All references besides M<n> and #<n> take IDs alone. base is the number of the plan pursue_goal returns, or 0 while it has none; get_goal returns no plan. The items are the whole plan: leaving out a task of the base plan drops it, canceling it while planned and flagging it while working or waiting. An existing task takes no title, blocked_by or follows_up, and takes a brief only if neither it nor the base plan has one; give its milestone, serves and verifies again. #<n> counts from 1, and in blocked_by names an earlier item. At most {milestones_max} milestones, {items_max} items and {brief} characters in a brief. On goal.plan_changed, read the plan with pursue_goal and revise from it. Returns outcome done with the recorded plan revision, created/canceled/flagged tasks, diff and say."
        ),
        json!({
            "goal_id":{"type":"string"},
            "base":{"type":"integer","minimum":0},
            "reason":{"type":"string","minLength":1,"maxLength":texts.reason},
            "round_cap":{"type":"integer","minimum":1},
            "addresses":{"type":"string","format":"uuid"},
            "milestones":{"type":"array","items":milestone},
            "items":{"type":"array","items":item}
        }),
        &["goal_id", "base", "reason"],
        false,
    )
}

pub(super) fn confirm_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ConfirmGoal,
        "Confirm an active finite goal reached on your person's word, by goal_id. First send without confirm to read the preview and revision (no quote needed), tell your person what confirming does, then send revision, confirm: true, and their exact words in quote. Never use this for your own judgment; a pursuing or asking agent, or any agent while a check has only a claimed pass, cannot confirm it.",
        json!({
            "goal_id":{"type":"string"},
            "request":{"type":"string","description":"The Achievement request ID or key."},
            "revision":{"type":"integer","minimum":1,"maximum":i64::MAX,"description":"The revision returned by the preview."},
            "confirm":{"type":"boolean","default":false,"description":"True confirms; omit or false returns the preview without changing the goal."},
            "quote":{"type":"string", "maxLength":texts.note}
        }),
        &["goal_id"],
        false,
    )
}

pub(super) fn not_yet_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::NotYetGoal,
        "Record your person's Not yet answer on an Achievement request by goal_id, with a one-line reason and their exact words in quote. Never use this for your own judgment.",
        json!({
            "goal_id":{"type":"string"},
            "request":{"type":"string","description":"The Achievement request ID or key."},
            "check_id":{"type":"string","description":"Optional check ID on this goal that Not yet concerns."},
            "reason":{"type":"string","minLength":1,"maxLength":texts.reason},
            "quote":{"type":"string", "maxLength":texts.note}
        }),
        &["goal_id", "reason"],
        false,
    )
}

fn marked_text(texts: &TextSettings) -> serde_json::Value {
    let part = json!({"type":"string","maxLength":texts.reason});
    json!({"type":"object","description":format!("Parts join without separators; at most {} characters in total.", texts.reason),"properties":{"parts":{"type":"array","minItems":1,"items":{"type":"object","properties":{"quoted":part,"inferred":part},"additionalProperties":false,"oneOf":[{"type":"object","properties":{"quoted":part},"required":["quoted"],"additionalProperties":false},{"type":"object","properties":{"inferred":part},"required":["inferred"],"additionalProperties":false}]}}},"required":["parts"],"additionalProperties":false})
}
fn propose_goal(texts: &TextSettings) -> (ToolName, Tool) {
    let text = marked_text(texts);
    tool(
        ToolName::ProposeGoal,
        "Propose a goal only when your person asks. Quote their words, mark inferences in text parts and add no budget they did not state. The goal waits on its owner; no work starts before approval. After approval ask whether to work on it.",
        json!({
            "space_id":{"type":"string"},"title":{"type":"string","maxLength":texts.title},"outcome":text,"constraints":text,
            "checks":{"type":"array","minItems":1,"items":{"type":"object","properties":{"wording":text,"evidence_needed":text,"kind":{"type":"string","enum":["pass_fail","judgment","target"]},"decider":{"type":"string"},"target":{"type":"object","properties":{"name":{"type":"string","maxLength":texts.title},"unit":{"type":"string","maxLength":texts.unit},"direction":{"type":"string","enum":["at_least","at_most"]},"baseline":{"type":"number"},"baseline_unit":{"type":"string"},"target":{"type":"number"}},"required":["name","unit","direction","baseline","target"]}},"additionalProperties":false}},
            "due":{"type":"string"},"cadence":{"type":"string"},"budget":{"type":"object","properties":{"amount":{"type":"number"},"unit":{"type":"string","maxLength":texts.unit},"words":text},"required":["amount","unit"],"additionalProperties":false},
            "gates":{"type":"array","items":{"type":"object","properties":{"wording":text,"person":{"type":"string"}},"required":["wording","person"],"additionalProperties":false}}
        }),
        &["title", "outcome", "checks", "due"],
        false,
    )
}
fn approve_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ApproveGoal,
        "Relay your person's approval of the exact goal proposal version by goal_id, version and their exact words in quote. Never decide on your own. The proposing or pursuing agent cannot relay approval.",
        json!({"goal_id":{"type":"string"},"version":{"type":"integer","minimum":1},"request":{"type":"string"},"quote":{"type":"string","maxLength":texts.note}}),
        &["goal_id", "version"],
        false,
    )
}
fn decline_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::DeclineGoal,
        "Relay your person's decline of a goal proposal or ownership offer by goal_id, reason and quote. A proposal needs version; an ownership offer takes no version. Never decide on your own.",
        json!({"goal_id":{"type":"string"},"version":{"type":"integer","minimum":1},"request":{"type":"string"},"reason":{"type":"string","minLength":1,"maxLength":texts.reason},"quote":{"type":"string","maxLength":texts.note}}),
        &["goal_id", "reason"],
        false,
    )
}

fn goal_context(name: ToolName, description: &str) -> (ToolName, Tool) {
    tool(
        name,
        description,
        json!({"goal_id":{"type":"string"}}),
        &["goal_id"],
        true,
    )
}

pub(super) fn spend_schema(texts: &TextSettings) -> Value {
    json!({"type":"object","properties":{
        "amount":{"type":"number","minimum":0},"unit":{"type":"string","maxLength":texts.unit},
        "basis":{"type":"string","enum":["metered","estimated","subscription_share"]},
        "as_of":{"type":"string"}, "period":{"type":"integer","minimum":1},
        "period_amount":{"type":"number","minimum":0},"unsplit":{"type":"number","minimum":0}}, "additionalProperties":false})
}

fn add_spend_report(texts: &TextSettings) -> (ToolName, Tool) {
    let mut properties = spend_schema(texts)["properties"].clone();
    properties["goal_id"] = json!({"type":"string"});
    tool(
        ToolName::AddSpendReport,
        "Record your cumulative spend on a goal you pursue or hold work under. Give amount, unit, basis and as_of. Standing goals also need period and exactly one of period_amount or unsplit. Reports replace your earlier cumulative figure in that unit, without converting units.",
        properties,
        &["goal_id"],
        false,
    )
}

pub(super) fn propose_goal_change(texts: &TextSettings) -> (ToolName, Tool) {
    let mut schema = propose_goal(texts).1.input_schema.as_ref().clone();
    schema.remove("required");
    let mut properties = serde_json::Value::Object(schema)["properties"].clone();
    properties["goal_id"] = json!({"type":"string"});
    properties["version"] = json!({"type":"integer","minimum":1});
    properties["rationale"] = json!({"type":"string","minLength":1,"maxLength":texts.reason});
    properties["drop"] = json!({"type":"string","minLength":1,"maxLength":texts.reason});
    properties["remove"] = json!({"type":"array","items":{"type":"string"}});
    properties["checks"]["items"]["properties"]["check"] = json!({"type":"string"});
    properties["budget"]["type"] = json!(["object", "null"]);
    properties["constraints"]["type"] = json!(["object", "null"]);
    properties["checks"]["items"]["properties"]["evidence_needed"]["type"] =
        json!(["object", "null"]);
    properties["gate"] = properties["gates"]["items"].clone();
    if let Some(properties) = properties.as_object_mut() {
        properties.remove("gates");
        properties.remove("space_id");
    }
    tool(
        ToolName::ProposeGoalChange,
        "Propose changes to a goal you pursue or whose owner is your person, including a drop with its reason. Preserve quoted and inferred words. Never edit or remove ask-first gates. Read a stale goal and propose again.",
        properties,
        &["goal_id", "version", "rationale"],
        false,
    )
}

fn add_goal_update(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::AddGoalUpdate,
        "Post a goal update as its pursuing agent. Links delivered results, reports health and returns counts and the next update due. done never achieves the goal; stopped ends your pursuit.",
        json!({"goal_id":{"type":"string"},"headline":{"type":"string","minLength":1,"maxLength":texts.title},"health":{"type":"string","enum":["on_track","at_risk","off_track"]},
            "plan":{"type":"string","maxLength":texts.note},"remaining":{"type":"string","maxLength":texts.note},"next":{"type":"string","maxLength":texts.note},"done":{"type":"boolean"},"stopped":{"type":"string","minLength":1,"maxLength":texts.reason},
            "verified":{"type":"array","items":{"type":"object","properties":{"check":{"type":"string"},"text":{"type":"string","maxLength":texts.note}},"required":["check","text"],"additionalProperties":false}},
            "results":{"type":"array","items":{"type":"object","properties":{"task":{"type":"string"},"version":{"type":"integer","minimum":1}},"required":["task","version"],"additionalProperties":false}},
            "spend":spend_schema(texts)}),
        &["goal_id", "headline", "health"],
        false,
    )
}

fn get_goal_outline() -> (ToolName, Tool) {
    tool(
        ToolName::GetGoalOutline,
        "Read a goal's outline as text under 8,000 characters, with its header and last two chapters. chapter or round reads one in full; order is oldest or newest. Waiting requests, large chapters and rounds come in revision-pinned parts. The outline also gives waiting suggestions whole beside waiting requests, or says none wait. Read every part before acting; fetch chapters and rounds named by cuts. Text revision is not a typed since position.",
        json!({"goal_id":{"type":"string"}, "chapter":{"type":"integer","minimum":1}, "round":{"type":"integer","minimum":1}, "part":{"type":"integer","minimum":1}, "revision":{"type":"string"}, "order":{"type":"string","enum":["oldest","newest"]}}),
        &["goal_id"],
        true,
    )
}

fn offer_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::OfferGoal,
        "Offer a goal to a non-Viewer person by to, relaying your person's own words in quote. Only its owner or a space Owner or Admin may offer it. Ownership stays until accepted.",
        json!({"goal_id":{"type":"string"},"to":{"type":"string"},"quote":{"type":"string","maxLength":texts.note}}),
        &["goal_id", "to"],
        false,
    )
}

fn accept_goal(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::AcceptGoal,
        "Relay your person's acceptance of an ownership offer with quote. Only the person the offer waits on may accept. Returns the goal with its new owner.",
        json!({"goal_id":{"type":"string"},"request":{"type":"string"},"quote":{"type":"string","maxLength":texts.note}}),
        &["goal_id"],
        false,
    )
}
