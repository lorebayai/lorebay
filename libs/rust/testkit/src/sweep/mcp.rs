use anyhow::{Context, Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::{OrgHandle, RunningServer, TokenHandle};

use super::routes::{Target, problem, successful_tool};
use super::{Ledger, text};

pub const TOOLS: &[&str] = &[
    "accept_task",
    "address_suggestion",
    "not_me_task",
    "suggest_task",
    "suggest_goal",
    "withdraw_suggestion",
    "read_back_suggestion",
    "correct_suggestion",
    "decline_suggestion",
    "add_checkpoint",
    "add_finding",
    "add_round",
    "add_spend_report",
    "add_goal_update",
    "ask_approval",
    "ask_question",
    "offer_task",
    "cancel_task",
    "change_task",
    "claim_task",
    "approve_goal",
    "decline_goal",
    "propose_goal",
    "propose_goal_change",
    "confirm_goal",
    "propose_knowledge",
    "create_space",
    "create_task",
    "decline_task",
    "approve_knowledge",
    "not_me_knowledge",
    "up_to_date_knowledge",
    "decline_knowledge",
    "not_me_request",
    "answer_request",
    "decline_request",
    "finish_task",
    "get_file",
    "get_file_url",
    "get_goal",
    "get_goal_bearings",
    "get_goal_history",
    "get_goal_outline",
    "get_goal_dead_ends",
    "get_goal_done_condition",
    "get_knowledge",
    "get_link",
    "get_personal_context",
    "get_request",
    "get_session_start",
    "get_space",
    "get_task",
    "get_task_history",
    "get_task_outline",
    "join_org",
    "join_space",
    "link_file",
    "list_arrivals",
    "list_feed",
    "list_files",
    "list_goals",
    "list_knowledge",
    "list_members",
    "list_people",
    "list_requests",
    "list_spaces",
    "list_tasks",
    "propose_personal_context",
    "join_goal",
    "block_goal",
    "ack_goal",
    "answer_goal",
    "accept_goal",
    "offer_goal",
    "not_yet_goal",
    "pursue_goal",
    "release_goal",
    "bind_goal",
    "return_task",
    "review_task",
    "revise_plan",
    "revise_request",
    "set_personal_context",
    "start_task",
    "withdraw_request",
    "upload_file",
    "verify_task",
];

pub async fn rpc(
    server: &RunningServer,
    namespace: &OrgHandle,
    token: &TokenHandle,
    method: &str,
    params: Value,
) -> Result<Value> {
    let mut params = params;
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion":"2026-07-28",
        "io.modelcontextprotocol/clientInfo":{"name":"isolation-sweep", "version":"1"},
        "io.modelcontextprotocol/clientCapabilities":{}
    });
    let mut request = server
        .client
        .post(format!(
            "{}/{}/{}",
            server.mcp, namespace.slug, namespace.id
        ))
        .bearer_auth(&token.bearer)
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if let Some(name) = params["name"].as_str() {
        request = request.header("mcp-name", name);
    }
    let response = request
        .json(&json!({"jsonrpc":"2.0", "id":1, "method":method, "params":params}))
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status.is_success(), "MCP {method}: {status} {body}");
    ensure!(body.get("error").is_none(), "MCP {method}: {body}");
    Ok(body["result"].clone())
}

pub async fn tool(
    server: &RunningServer,
    namespace: &OrgHandle,
    token: &TokenHandle,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    successful_tool(
        rpc(
            server,
            namespace,
            token,
            "tools/call",
            json!({"name":name, "arguments":arguments}),
        )
        .await?,
    )
}

/// Namespace-only joins are checked at the namespace transport boundary.
/// Record tools must refuse foreign IDs on the caller's own authenticated transport.
pub async fn tools(
    server: &RunningServer,
    target: &Target,
    (namespace, space): (&OrgHandle, &str),
    outsider: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let before = target.snapshot(server).await?;
    let org_join =
        super::routes::discovery(server).await?["capabilities"]["org_join_prompt"] == true;
    for name in TOOLS {
        if *name == "join_org" {
            if org_join {
                foreign_org_join(server, target, outsider).await?;
                ledger.insert(format!("tool {name}"));
            }
            continue;
        }
        let result = rpc(
            server,
            namespace,
            outsider,
            "tools/call",
            json!({"name":name, "arguments":arguments(name, target)}),
        )
        .await?;
        check_tool_result(name, target, &result)?;
        ledger.insert(format!("tool {name}"));
    }
    foreign_stores(server, target, (namespace, space), outsider, ledger).await?;
    ensure!(
        target.snapshot(server).await? == before,
        "foreign tools changed target state"
    );
    let path = format!(
        "/v1/namespaces/{}/spaces/{}/files/{}/upload?store={}&offset=0",
        target.namespace.slug,
        text(&target.space, "slug")?,
        text(&target.store, "file_id")?,
        text(&target.store, "id")?
    );
    let live = server
        .request(Method::POST, &path, Some(&target.agent))
        .header("content-type", "application/octet-stream")
        .body(Vec::new())
        .send()
        .await?;
    ensure!(
        live.status() == StatusCode::OK && live.json::<Value>().await?["received"] == 0,
        "owner store progress changed"
    );
    Ok(())
}

pub async fn complete(
    server: &RunningServer,
    namespace: &OrgHandle,
    token: &TokenHandle,
    ledger: &Ledger,
) -> Result<()> {
    let listed = rpc(server, namespace, token, "tools/list", json!({})).await?;
    for tool in listed["tools"].as_array().context("MCP tools/list")? {
        let name = text(tool, "name")?;
        ensure!(
            ledger.contains(&format!("tool {name}")),
            "unexecuted MCP tool: {name}"
        );
    }
    Ok(())
}

pub(super) fn arguments(name: &str, target: &Target) -> Value {
    if let Some(arguments) =
        request_arguments(name, target).or_else(|| goal_arguments(name, target))
    {
        return arguments;
    }
    match name {
        "list_spaces" => json!({}),
        "list_people" => json!({"person_id":[target.goal["owner"]["id"]]}),
        "create_space" => {
            json!({"agent_id":target.agent_id, "name":"foreign space", "slug":"foreign-space"})
        }
        "start_task" | "create_task" | "change_task" | "finish_task" | "cancel_task"
        | "link_file" => task_arguments(name, target),
        "get_personal_context"
        | "get_space"
        | "list_feed"
        | "list_members"
        | "list_goals"
        | "list_tasks"
        | "list_files"
        | "list_knowledge"
        | "list_requests" => json!({"space_id":target.space["id"]}),
        "set_personal_context" | "propose_personal_context" => personal_context_arguments(target),
        "suggest_task"
        | "suggest_goal"
        | "withdraw_suggestion"
        | "read_back_suggestion"
        | "correct_suggestion"
        | "address_suggestion"
        | "decline_suggestion" => suggestion_arguments(name, target),
        "add_checkpoint" => {
            json!({"task_id":target.task["task_id"], "headline":"foreign checkpoint","body":"foreign details"})
        }
        "get_knowledge" => json!({"entry_id":target.entry["id"]}),
        "get_file" | "get_file_url" => json!({"file_id":target.file["id"]}),
        "upload_file" => json!({"task_id":target.task["task_id"], "name":"foreign.txt",
            "description":"foreign file", "size":1, "content":"x", "encoding":"utf-8"}),
        "review_task" => {
            json!({"task_id":target.task["task_id"], "reviewer":target.goal["owner"]["id"]})
        }
        "not_me_task" => {
            json!({"task_id":target.task["task_id"], "decision":"01900000-0000-7000-8000-000000000001"})
        }
        "accept_task" => {
            json!({"task_id":target.task["task_id"], "version":1})
        }
        "return_task" => {
            json!({"task_id":target.task["task_id"], "version":1, "reason":"foreign return", "tag":"needs_evidence"})
        }
        "decline_task" => {
            json!({"task_id":target.task["task_id"], "version":1, "reason":"not_needed"})
        }
        "verify_task" => {
            json!({"task_id":target.task["task_id"], "item":"V-1", "pass":true, "note":"foreign verify"})
        }
        _ => json!({"task_id":target.task["task_id"]}),
    }
}

fn suggestion_arguments(name: &str, target: &Target) -> Value {
    match name {
        "suggest_task" => {
            json!({"task_id":target.task["task_id"],"words":"Consider a smaller change"})
        }
        "suggest_goal" => {
            json!({"goal_id":target.goal["id"],"words":"Consider a smaller change"})
        }
        "withdraw_suggestion" => json!({"suggestion_id":target.suggestion["id"]}),
        "read_back_suggestion" => {
            json!({"suggestion_id":target.suggestion["id"],"as":"Consider a smaller change"})
        }
        "correct_suggestion" => {
            json!({"suggestion_id":target.suggestion["id"],"words":"Clarify the first step"})
        }
        "address_suggestion" => {
            json!({"suggestion_id":target.suggestion["id"],"by":"01900000-0000-7000-8000-000000000001"})
        }
        "decline_suggestion" => {
            json!({"suggestion_id":target.suggestion["id"],"reason":"Not needed"})
        }
        _ => json!({}),
    }
}

fn goal_arguments(name: &str, target: &Target) -> Option<Value> {
    Some(match name {
        "get_goal"
        | "get_goal_bearings"
        | "get_goal_outline"
        | "get_goal_history"
        | "get_goal_dead_ends"
        | "get_goal_done_condition"
        | "join_goal"
        | "pursue_goal"
        | "confirm_goal" => json!({"goal_id":target.goal["id"]}),
        "bind_goal" => json!({"goal_id":target.goal["id"], "goal_mode":"Work until done"}),
        "approve_goal" => json!({"goal_id":target.goal["id"],"version":1,"quote":"Approved"}),
        "decline_goal" => {
            json!({"goal_id":target.goal["id"],"version":1,"reason":"Not needed","quote":"Not needed"})
        }
        "propose_goal" => proposal_arguments(target),
        "propose_goal_change" => {
            json!({"goal_id":target.goal["id"],"version":1,"title":"Updated launch","rationale":"The scope changed"})
        }
        "release_goal" => json!({"goal_id":target.goal["id"], "reason":"foreign release"}),
        "block_goal" => {
            json!({"goal_id":target.goal["id"],"on":target.goal["owner"]["id"],"needs":"Vendor login"})
        }
        "ack_goal" => json!({"goal_id":target.goal["id"],"by":"2099-12-31T12:00:00Z"}),
        "accept_goal" => json!({"goal_id":target.goal["id"]}),
        "offer_goal" => json!({"goal_id":target.goal["id"],"to":"bob"}),
        "answer_goal" => json!({"goal_id":target.goal["id"],"answer":"Use the team vault"}),
        "not_yet_goal" => json!({"goal_id":target.goal["id"], "reason":"foreign not yet"}),
        "add_finding" => json!({"goal_id":target.goal["id"],
            "check_id":target.goal["terms"]["checks"][0]["id"], "verdict":"pass"}),
        "add_round" | "add_spend_report" | "add_goal_update" => goal_report_arguments(name, target),
        "revise_plan" => json!({"goal_id":target.goal["id"], "base":0, "reason":"foreign plan"}),
        _ => return None,
    })
}

fn request_arguments(name: &str, target: &Target) -> Option<Value> {
    Some(match name {
        "ask_question" => {
            json!({"space_id":target.space["id"],"task_id":target.task["task_id"],"to":target.goal["owner"]["id"],"question":"Which route?","wait":true})
        }
        "offer_task" => {
            json!({"space_id":target.space["id"],"task_id":target.task["task_id"],"to":target.goal["owner"]["id"]})
        }
        "ask_approval" => {
            json!({"space_id":target.space["id"],"task_id":target.task["task_id"],"to":target.goal["owner"]["id"],"action":"Deploy?"})
        }
        "propose_knowledge" => {
            json!({"rationale":"Improve the guide","task_id":target.task["task_id"], "action":"create",
            "path":"foreign.md", "summary":"foreign proposal", "content":"foreign proposal"})
        }
        "approve_knowledge" | "decline_knowledge" => {
            json!({"space_id":target.space["id"],"proposal_id":target.request["proposals"][0]["id"],
            "hash":target.request["proposals"][0]["hash"],"quote":"Please decline this change."})
        }
        "not_me_knowledge" => {
            json!({"space_id":target.space["id"],"entry_id":target.entry["id"],"version":1})
        }
        "up_to_date_knowledge" => {
            json!({"space_id":target.space["id"],"entry_id":target.entry["id"],"version":1,"quote":"Please mark this up to date."})
        }
        "not_me_request" => {
            json!({"request_id":target.request["id"],"decision":"01900000-0000-7000-8000-000000000001", "quote":"That was not my decision."})
        }
        "answer_request" => {
            json!({"request_id":target.request["id"],"text":"Yes","quote":"Please do that."})
        }
        "decline_request" => {
            json!({"request_id":target.request["id"],"quote":"Please do that."})
        }
        "withdraw_request" | "get_request" => json!({"request_id":target.request["id"]}),
        "get_session_start" | "list_arrivals" => json!({"agent_id":target.agent_id}),
        "get_link" => json!({"link":target.space["short_link"]}),
        "join_space" => json!({"name":"foreign-agent", "code":target.join_code}),
        "revise_request" => json!({"request_id":target.request["id"],
            "proposal_id":target.request["proposals"][0]["id"], "content":"foreign revision"}),
        _ => return None,
    })
}

fn check_tool_result(name: &str, target: &Target, result: &Value) -> Result<()> {
    if name == "list_spaces" {
        ensure!(result["isError"] == false, "own space list: {result}");
        let rows = result["structuredContent"]["items"]
            .as_array()
            .context("space list")?;
        ensure!(
            rows.iter().all(|row| row["id"] != target.space["id"]),
            "foreign space listed"
        );
    } else if name == "list_people" {
        ensure!(result["isError"] == false, "own people list: {result}");
        ensure!(
            result["structuredContent"] == json!({"items":[], "total":0, "next_cursor":null}),
            "foreign person listed: {result}"
        );
    } else if matches!(
        name,
        "create_space" | "get_session_start" | "join_space" | "list_arrivals"
    ) {
        let expected = if matches!(name, "create_space" | "get_session_start" | "list_arrivals") {
            "not_found.generic"
        } else {
            "space.join_code_invalid"
        };
        ensure!(
            result["isError"] == true && result["structuredContent"]["code"] == expected,
            "foreign {name}: {result}"
        );
    } else {
        ensure!(
            result["isError"] == true,
            "foreign {name} succeeded: {result}"
        );
        let code = result["structuredContent"]["code"]
            .as_str()
            .context("tool error code")?;
        ensure!(code == "not_found.generic", "foreign {name}: {result}");
        ensure!(
            !result.to_string().contains("tenant-private-marker"),
            "private tool content leaked"
        );
    }
    Ok(())
}

async fn foreign_org_join(
    server: &RunningServer,
    target: &Target,
    outsider: &TokenHandle,
) -> Result<()> {
    let response = server
        .client
        .post(format!(
            "{}/{}/{}",
            server.mcp, target.namespace.slug, target.namespace.id
        ))
        .bearer_auth(&outsider.bearer)
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/call")
        .header("mcp-name", "join_org")
        .json(&json!({"jsonrpc":"2.0", "id":1, "method":"tools/call",
            "params":{"name":"join_org", "arguments":{"name":"Harbor"}}}))
        .send()
        .await?;
    super::routes::problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized").await?;
    Ok(())
}

async fn foreign_stores(
    server: &RunningServer,
    target: &Target,
    (namespace, space): (&OrgHandle, &str),
    outsider: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let result = rpc(
        server,
        namespace,
        outsider,
        "tools/call",
        json!({"name":"upload_file",
        "arguments":{"store_id":target.store["id"], "sent":6}}),
    )
    .await?;
    ensure!(
        result["isError"] == true && result["structuredContent"]["code"] == "not_found.generic",
        "foreign completion: {result}"
    );
    ledger.insert("case complete_foreign_store".to_owned());
    let id = text(&target.store, "id")?;
    let file = text(&target.store, "file_id")?;
    let path = format!(
        "/v1/namespaces/{}/spaces/{space}/files/{file}/upload?store={id}&offset=0",
        namespace.slug
    );
    let response = server
        .request(Method::POST, &path, Some(outsider))
        .header("content-type", "application/octet-stream")
        .body(b"1234567".to_vec())
        .send()
        .await?;
    problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
    ledger.insert("case refuse_foreign_store".to_owned());
    Ok(())
}

fn task_arguments(name: &str, target: &Target) -> Value {
    let space_id = &target.space["id"];
    let task_id = &target.task["task_id"];
    match name {
        "link_file" => {
            json!({"task_id":target.task["task_id"], "address":"https://example.com/work"})
        }

        "start_task" => json!({"space_id":space_id, "title":"foreign write"}),
        "create_task" => json!({"space_id":space_id, "parent":task_id, "title":"foreign write"}),
        "change_task" => json!({"task_id":task_id, "title":"foreign write"}),
        "finish_task" => {
            json!({"task_id":task_id, "state":"done", "result":{"headline":"foreign write"}})
        }
        _ => json!({"task_id":task_id, "reason":{"code":"not_needed", "words":"foreign cancel"}}),
    }
}

fn personal_context_arguments(target: &Target) -> Value {
    json!({
        "space_id": target.space["id"],
        "text": "tenant-private-marker",
        "revision": "00000000-0000-0000-0000-000000000000",
    })
}

fn proposal_arguments(target: &Target) -> Value {
    let mut body = super::routes::proposal_body();
    body["space_id"] = target.space["id"].clone();
    body
}

fn goal_report_arguments(name: &str, target: &Target) -> Value {
    let mut body = if name == "add_goal_update" {
        super::routes::update_body()
    } else if name == "add_round" {
        super::routes::round_body()
    } else {
        super::routes::spend_body()
    };
    body["goal_id"] = target.goal["id"].clone();
    body
}
