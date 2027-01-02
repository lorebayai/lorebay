use anyhow::{Context, Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;

use crate::{RunningServer, TwoTenants};

use super::mcp::{arguments, rpc, tool};
use super::routes::{Target, confirmed_write, problem, read};
use super::{AUDIT_WAIT, Ledger, WriteDriver, text};

const SPACE: &str = "/v1/namespaces/{namespace}/spaces/{space}";

pub(super) const PERSON_WRITES: &[(&str, &str, &str)] = &[
    ("ChangeSpace", "PATCH", ""),
    ("AddMember", "POST", "/members"),
    ("ChangeMember", "PATCH", "/members/{member}"),
    ("RemoveMember", "DELETE", "/members/{member}"),
    ("RotateJoinCode", "POST", "/rotate-join-code"),
    ("RemoveAgent", "DELETE", "/agents/{agent}"),
    ("AskSponsor", "POST", "/tasks/{task}/ask-sponsor"),
    ("CancelTask", "POST", "/tasks/{task}/cancel"),
    (
        "RemoveTaskBlocker",
        "DELETE",
        "/tasks/{task}/blockers/{blocker}",
    ),
    ("CreateKnowledgeEntry", "POST", "/knowledge"),
    ("ChangeKnowledgeEntry", "PATCH", "/knowledge/{entry}"),
    ("AttachKnowledge", "POST", "/knowledge/{entry}/attach"),
    (
        "DeleteKnowledgeEntry",
        "DELETE",
        "/knowledge/{entry}?version=1",
    ),
    (
        "RollBackKnowledgeEntry",
        "POST",
        "/knowledge/{entry}/restore",
    ),
    (
        "ReviewDateKnowledge",
        "POST",
        "/knowledge/{entry}/review-date",
    ),
    ("RuleKnowledge", "POST", "/knowledge/{entry}/rule"),
    (
        "ApprovePersonRequest",
        "POST",
        "/knowledge/proposals/{proposal}/approve",
    ),
    (
        "RejectPersonRequest",
        "POST",
        "/knowledge/proposals/{proposal}/decline",
    ),
    ("NotMeKnowledge", "POST", "/knowledge/{entry}/not-me"),
    ("UpToDateKnowledge", "POST", "/knowledge/{entry}/up-to-date"),
    (
        "DismissKnowledge",
        "POST",
        "/knowledge/proposals/{proposal}/dismiss",
    ),
    (
        "ViewKnowledge",
        "POST",
        "/knowledge/proposals/{proposal}/view",
    ),
    ("SubmitPersonRequest", "POST", "/knowledge/propose"),
    ("AddPin", "POST", "/pins"),
    ("MakeGoalStanding", "POST", "/goals/{goal}/make-standing"),
    ("ChangeGoal", "PATCH", "/goals/{goal}"),
    ("ChangeGoalGates", "PATCH", "/goals/{goal}/gates"),
    ("DropGoal", "POST", "/goals/{goal}/drop"),
    ("ApproveGoal", "POST", "/goals/{goal}/approve"),
    ("DeclineGoal", "POST", "/goals/{goal}/decline"),
    ("ConfirmGoal", "POST", "/goals/{goal}/confirm"),
    ("NotYetGoal", "POST", "/goals/{goal}/not-yet"),
    ("BlockGoal", "POST", "/goals/{goal}/block"),
    ("AckGoal", "POST", "/goals/{goal}/ack"),
    ("AnswerGoal", "POST", "/goals/{goal}/answer"),
    ("OfferGoal", "POST", "/goals/{goal}/offer"),
    ("AcceptGoal", "POST", "/goals/{goal}/accept"),
    ("ReopenGoal", "POST", "/goals/{goal}/reopen"),
    (
        "AddFinding",
        "POST",
        "/goals/{goal}/checks/{check}/findings",
    ),
    ("AddRound", "POST", "/goals/{goal}/rounds"),
    ("AddSpendReport", "POST", "/goals/{goal}/spend-reports"),
    ("AddGoalUpdate", "POST", "/goals/{goal}/updates"),
    ("RevisePlan", "POST", "/goals/{goal}/plan/revisions"),
    ("SetGoal", "POST", "/goals"),
    ("MovePin", "POST", "/pins/{record}/move"),
    ("RemovePin", "DELETE", "/pins/{record}"),
    ("ChangeSpaceLayout", "PATCH", "/layout"),
    ("ChangeSpaceTemplate", "PATCH", "/template"),
    ("RestoreSpaceLayout", "POST", "/layout/restore"),
    ("HideSetupCard", "POST", "/setup-card/hide"),
    ("DismissSetupCard", "POST", "/setup-card/hide"),
    ("AddComment", "POST", "/knowledge/{entry}/comments"),
    (
        "EditComment",
        "PATCH",
        "/knowledge/{entry}/comments/{comment}",
    ),
    (
        "DeleteComment",
        "DELETE",
        "/knowledge/{entry}/comments/{comment}",
    ),
    (
        "AddComment",
        "POST",
        "/knowledge/proposals/{proposal}/comments",
    ),
    (
        "EditComment",
        "PATCH",
        "/knowledge/proposals/{proposal}/comments/{comment}",
    ),
    (
        "DeleteComment",
        "DELETE",
        "/knowledge/proposals/{proposal}/comments/{comment}",
    ),
];

const AGENT_WRITES: &[&str] = &[
    "get_task",
    "get_file",
    "get_knowledge",
    "get_request",
    "get_space",
    "accept_task",
    "not_me_task",
    "decline_task",
    "approve_knowledge",
    "not_me_knowledge",
    "up_to_date_knowledge",
    "decline_knowledge",
    "answer_request",
    "decline_request",
    "verify_task",
    "suggest_task",
    "suggest_goal",
    "withdraw_suggestion",
    "read_back_suggestion",
    "correct_suggestion",
    "address_suggestion",
    "decline_suggestion",
    "add_checkpoint",
    "ask_approval",
    "ask_question",
    "offer_task",
    "cancel_task",
    "change_task",
    "claim_task",
    "create_task",
    "finish_task",
    "link_file",
    "propose_knowledge",
    "propose_personal_context",
    "add_finding",
    "add_round",
    "add_spend_report",
    "add_goal_update",
    "revise_plan",
    "approve_goal",
    "decline_goal",
    "propose_goal",
    "propose_goal_change",
    "confirm_goal",
    "join_goal",
    "not_yet_goal",
    "pursue_goal",
    "release_goal",
    "bind_goal",
    "return_task",
    "review_task",
    "revise_request",
    "set_personal_context",
    "start_task",
    "upload_file",
    "withdraw_request",
];

pub async fn run(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    ledger: &mut Ledger,
) -> Result<()> {
    let path = target.path(SPACE)?;
    let pc = format!("{path}/personal-context");
    let saved = save_context(server, target, &pc).await?;
    archived_task_fixtures(server, target).await?;
    let (approval, question, person_request) = prepare_requests(server, target, &path).await?;
    let pending = pending_agent(server, target, &path).await?;
    let proposal = tool(
        server, &target.namespace, &target.agent, "propose_personal_context",
        json!({"space_id":target.space["id"], "revision":saved["revision"], "text":"Prefer examples"}),
    ).await?;
    state_change(server, target, "archive", "archived").await?;
    let before = snapshot(server, target).await?;
    state_change(server, target, "archive", "archived").await?;
    unchanged(server, target, &before, "archive repeat").await?;
    ledger.insert("case archived_ArchiveSpace".into());
    refused_reach_join(server, fixture, target, &before, ledger).await?;
    refused_person_writes(server, fixture, target, &before, ledger).await?;
    refused_decisions(
        server,
        target,
        (&approval, &question, &person_request),
        &before,
        ledger,
    )
    .await?;
    refused_join_decisions(server, target, &pending, &before, ledger).await?;
    refused_agent_writes(server, target, &before, ledger).await?;
    private_writes(server, target, &before, &proposal, ledger).await?;
    remove_seed_comment(server, target).await?;
    ledger.insert("case archived_RemoveComment".into());
    erase_seed_entry(server, target).await?;
    ledger.insert("case archived_EraseKnowledge".into());
    mark_seed_task(server, target).await?;
    ledger.insert("case archived_MarkSeen".into());
    state_change(server, target, "restore", "active").await?;
    ledger.insert("case archived_RestoreSpace".into());
    Ok(())
}

pub(super) async fn mark_seed_task(server: &RunningServer, target: &Target) -> Result<()> {
    let path = target.path(&format!("{SPACE}/mark-seen"))?;
    let result: Value = server.request(Method::POST, &path, Some(&target.owner.browser))
        .json(&json!({"mark":{"kind":"open","object":{"kind":"task","id":target.task["task_id"]},"request":null}}))
        .send().await?.error_for_status()?.json().await?;
    ensure!(result["outcome"] == "done" && result["marked"].is_u64());
    Ok(())
}

pub(super) async fn remove_seed_comment(server: &RunningServer, target: &Target) -> Result<()> {
    let path = target.path(&format!(
        "{SPACE}/knowledge/{{entry}}/comments/{{comment}}/text"
    ))?;
    let result: Value = server
        .request(Method::DELETE, &path, Some(&target.owner.browser))
        .json(&json!({"confirm":true}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    ensure!(result["comment"]["state"] == "text_removed" && result["comment"]["body"].is_null());
    Ok(())
}

pub(super) async fn erase_seed_entry(server: &RunningServer, target: &Target) -> Result<()> {
    let path = target.path(&format!("{SPACE}/knowledge/{{entry}}/history"))?;
    let response = server
        .request(Method::DELETE, &path, Some(&target.owner.browser))
        .json(&json!({"confirm":true,"name":target.entry["name"]}))
        .send()
        .await?;
    let body: Value = response.error_for_status()?.json().await?;
    ensure!(body["outcome"] == "done");
    let read_path = target.path(&format!("{SPACE}/knowledge/{{entry}}"))?;
    problem(
        server
            .request(Method::GET, &read_path, Some(&target.owner.browser))
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    Ok(())
}

async fn refused_reach_join(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    before: &[Value],
    ledger: &mut Ledger,
) -> Result<()> {
    let path = target.path(&format!("{SPACE}/join-as-owner"))?;
    for confirm in [false, true] {
        let mut request = server.request(Method::POST, &path, Some(&fixture.bob.browser));
        if confirm {
            request = request.header("Idempotency-Key", Uuid::now_v7().to_string());
        }
        let response = request.json(&json!({"confirm":confirm})).send().await?;
        problem(response, StatusCode::CONFLICT, "space.archived")
            .await
            .with_context(|| format!("{path} with confirm={confirm}"))?;
        unchanged(server, target, before, "JoinSpaceAsOwner").await?;
    }
    ledger.insert("case archived_JoinSpaceAsOwner".into());
    Ok(())
}

async fn save_context(server: &RunningServer, target: &Target, path: &str) -> Result<Value> {
    let empty = read(server, path, &target.owner.browser).await?;
    Ok(server
        .request(Method::POST, path, Some(&target.owner.browser))
        .json(&json!({"revision":empty["revision"],"text":"Use clear examples"}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

async fn archived_task_fixtures(server: &RunningServer, target: &Target) -> Result<()> {
    tool(server, &target.namespace, &target.agent, "create_task",
        json!({"space_id":target.space["id"],"parent":target.task["task_id"],"title":"Plan the next review"})).await?;
    for (title, ending) in [
        (
            "Record the decision",
            json!({"state":"done","result":{"headline":"Decision recorded"}}),
        ),
        (
            "Check the response",
            json!({"state":"failed","reason":"The sample did not validate"}),
        ),
        (
            "Try an older approach",
            json!({"reason":{"code":"not_needed","words":"The current approach works"}}),
        ),
    ] {
        let task = start_task(server, target, title).await?;
        let mut input = ending;
        input["task_id"] = task["task_id"].clone();
        let name = if input.get("state").is_some() {
            "finish_task"
        } else {
            "cancel_task"
        };
        tool(server, &target.namespace, &target.agent, name, input).await?;
    }
    Ok(())
}

async fn start_task(server: &RunningServer, target: &Target, title: &str) -> Result<Value> {
    tool(
        server,
        &target.namespace,
        &target.agent,
        "start_task",
        json!({"space_id":target.space["id"],"title":title}),
    )
    .await
}

pub(super) async fn ask_approval(
    server: &RunningServer,
    target: &Target,
    to: &str,
) -> Result<Value> {
    tool(
        server,
        &target.namespace,
        &target.agent,
        "ask_approval",
        json!({"space_id":target.space["id"], "to":to, "action":"Continue this work?"}),
    )
    .await
}

async fn prepare_requests(
    server: &RunningServer,
    target: &Target,
    path: &str,
) -> Result<(Value, Value, Value)> {
    let approval = ask_approval(server, target, &target.person_id).await?;
    let waiting = start_task(server, target, "Choose an approach").await?;
    let question = tool(
        server, &target.namespace, &target.agent, "ask_question",
        json!({"space_id":target.space["id"],"task_id":waiting["task_id"],"to":target.person_id,
            "question":"Which direction?","options":[{"label":"North"},{"label":"South"}],"wait":true}),
    ).await?;
    let question_id = super::text(&question, "id")?;
    let answer = server
        .request(
            Method::POST,
            &format!("{path}/requests/{question_id}/answer"),
            Some(&target.owner.browser),
        )
        .json(&json!({"option":question["words"]["options"][0]["id"],"hold":true}))
        .send()
        .await?;
    ensure!(
        answer.status().is_success(),
        "hold choice: {}",
        answer.text().await?
    );
    let response: Value = server.request(Method::POST, &format!("{path}/knowledge/propose"), Some(&target.owner.browser))
        .json(&json!({"proposals":[{"action":"create","path":"notes.md","summary":"A proposal","content":"Add the notes"}]}))
        .send().await?.error_for_status()?.json().await?;
    Ok((approval, question, response["requests"][0].clone()))
}

async fn refused_decisions(
    server: &RunningServer,
    target: &Target,
    (approval, question, person_request): (&Value, &Value, &Value),
    before: &[Value],
    ledger: &mut Ledger,
) -> Result<()> {
    for (operation, action, request, body) in [
        ("ApproveRequest", "approve", approval, json!({})),
        ("DeclineRequest", "decline", approval, json!({})),
        (
            "HandOffRequest",
            "hand-off",
            question,
            json!({"to": target.person_id, "reason": "Someone else"}),
        ),
        (
            "ReassignRequest",
            "reassign",
            question,
            json!({"to": target.person_id, "reason": "Someone else"}),
        ),
        (
            "NotMeRequest",
            "not-me",
            person_request,
            json!({"decision":"01900000-0000-7000-8000-000000000001"}),
        ),
        (
            "AnswerRequest",
            "answer",
            question,
            json!({"option":question["words"]["options"][0]["id"]}),
        ),
        (
            "WithdrawPersonRequest",
            "withdraw",
            person_request,
            json!({}),
        ),
    ] {
        let id = super::text(request, "id")?;
        let path = target.path(&format!("{SPACE}/requests/{id}/{action}"))?;
        let response = server
            .request(Method::POST, &path, Some(&target.owner.browser))
            .json(&body)
            .send()
            .await?;
        problem(response, StatusCode::CONFLICT, "space.archived")
            .await
            .with_context(|| path)?;
        unchanged(server, target, before, operation).await?;
        ledger.insert(format!("case archived_{operation}"));
    }
    Ok(())
}

async fn pending_agent(server: &RunningServer, target: &Target, path: &str) -> Result<Value> {
    server
        .request(Method::PATCH, path, Some(&target.owner.browser))
        .json(&json!({"agent_ok":true}))
        .send()
        .await?
        .error_for_status()?;
    let token = server
        .host
        .mint_token(
            &target.owner,
            &target.namespace,
            crate::AuthKind::AgentSignIn,
        )
        .await?;
    let joined = tool(
        server,
        &target.namespace,
        &token,
        "join_space",
        json!({"name":"Waiting tool","code":target.join_code}),
    )
    .await?;
    ensure!(joined["outcome"] == "waiting", "pending join: {joined}");
    Ok(joined)
}

async fn refused_join_decisions(
    server: &RunningServer,
    target: &Target,
    pending: &Value,
    before: &[Value],
    ledger: &mut Ledger,
) -> Result<()> {
    let agent = super::text(&pending["agent"], "id")?;
    for (op, action) in [("OkAgent", "ok"), ("DeclineAgent", "decline")] {
        let path = target.path(&format!(
            "/v1/namespaces/{{namespace}}/agents/{agent}/{action}"
        ))?;
        let response = server
            .request(Method::POST, &path, Some(&target.owner.browser))
            .json(&json!({"space":target.space["id"]}))
            .send()
            .await?;
        problem(response, StatusCode::CONFLICT, "space.archived")
            .await
            .with_context(|| path)?;
        unchanged(server, target, before, op).await?;
        ledger.insert(format!("case archived_{op}"));
    }
    Ok(())
}

async fn refused_person_writes(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    before: &[Value],
    ledger: &mut Ledger,
) -> Result<()> {
    for &(operation, method, suffix) in PERSON_WRITES {
        let template = format!("{SPACE}{suffix}").replace("{member}", &fixture.bob.username);
        let path = target.path(&template)?;
        let response = server
            .request(
                Method::from_bytes(method.as_bytes())?,
                &path,
                Some(&target.owner.browser),
            )
            .json(&person_body(operation, fixture, target))
            .send()
            .await?;
        problem(response, StatusCode::CONFLICT, "space.archived")
            .await
            .with_context(|| format!("{method} {path}"))?;
        unchanged(server, target, before, operation).await?;
        ledger.insert(format!("case archived_{operation}"));
    }
    Ok(())
}

pub(super) fn person_body(operation: &str, fixture: &TwoTenants, target: &Target) -> Value {
    match operation {
        "ChangeSpace" => json!({"name":"New name"}),
        "AddMember" => json!({"person":fixture.bob.username,"role":"viewer"}),
        "ChangeMember" => json!({"role":"contributor"}),
        "RemoveAgent" => json!({"confirm":true}),
        "SuggestTask" => json!({"words":"Consider a smaller change"}),
        "AskSponsor" => json!({"words":"Is work continuing?"}),
        "CancelTask" => json!({"confirm":true,"reason":"Changed direction"}),
        "SubmitPersonRequest" => {
            json!({"proposals":[{"action":"create","path":"new-guide.md","summary":"A guide","content":"Read first"}]})
        }
        "CreateKnowledgeEntry" => {
            json!({"path":"guide.md","summary":"A guide","content":"Read first"})
        }
        "ChangeKnowledgeEntry" => json!({"version":1,"summary":"Read second"}),
        "AttachKnowledge" => json!({"version":1,"name":"evidence.txt","size":1}),
        "RollBackKnowledgeEntry" => json!({"from":1,"version":1}),
        "NotMeKnowledge" => json!({"version":1}),
        "UpToDateKnowledge" => json!({"version":1}),
        "ReviewDateKnowledge" => json!({"on":"2026-12-31"}),
        "RuleKnowledge" => json!({"version":1,"rule":true}),
        "AddComment" | "EditComment" => json!({"body":"Review the guide."}),
        "MakeGoalStanding" => json!({"period":"week"}),
        "ChangeGoal" => json!({"version":1,"due":"2099-12-30"}),
        "ChangeGoalGates" => json!({"add":{"wording":"Ask first","person":target.owner.username}}),
        "DropGoal" => json!({"reason":"Not needed","confirm":true}),
        "ApproveGoal" => json!({"version":1}),
        "DeclineGoal" => json!({"version":1,"reason":"Not needed"}),
        "ConfirmGoal" => json!({"revision":1,"confirm":true}),
        "BlockGoal" => json!({"on":target.goal["owner"]["id"],"needs":"Vendor login"}),
        "AckGoal" => json!({"by":"2099-12-31T12:00:00.000Z"}),
        "OfferGoal" => json!({"to":"bob"}),
        "AcceptGoal" => json!({}),
        "AnswerGoal" => json!({"answer":"Use the team vault"}),
        "NotYetGoal" => json!({"reason":"Not live yet"}),
        "ReopenGoal" => json!({}),
        "SetGoal" => super::routes::goal_body(),
        "AddFinding" => super::routes::finding_body(),
        "AddRound" => super::routes::round_body(),
        "AddGoalUpdate" => super::routes::update_body(),
        "AddSpendReport" => super::routes::spend_body(),
        "RevisePlan" => super::routes::plan_body(),
        "AddPin" => json!({"target":target.entry["key"]}),
        "MovePin" => json!({"place":1}),
        "ChangeSpaceLayout" => json!({"revision":0,"widgets":[]}),
        "ChangeSpaceTemplate" => json!({"template":"balanced","revision":0}),
        "RestoreSpaceLayout" => json!({"page":"overview","revision":0}),
        "DismissSetupCard" => json!({"for_everyone":true}),
        "ApprovePersonRequest" => json!({"hash":target.request["proposals"][0]["hash"]}),
        "RejectPersonRequest" => {
            json!({"hash":target.request["proposals"][0]["hash"],"reason":"not_needed"})
        }
        "ViewKnowledge" => json!({"hash":target.request["proposals"][0]["hash"]}),
        _ => json!({}),
    }
}

async fn refused_agent_writes(
    server: &RunningServer,
    target: &Target,
    before: &[Value],
    ledger: &mut Ledger,
) -> Result<()> {
    for &name in AGENT_WRITES.iter().chain(&["get_session_start"]) {
        let mut args = arguments(name, target);
        if name == "get_session_start" {
            args["space_id"] = target.space["id"].clone();
        }
        let result = rpc(
            server,
            &target.namespace,
            &target.agent,
            "tools/call",
            json!({"name":name,"arguments":args}),
        )
        .await?;
        ensure!(
            result["isError"] == true && result["structuredContent"]["code"] == "space.archived",
            "{name} on archived space: {result}"
        );
        unchanged(server, target, before, name).await?;
        ledger.insert(format!("case archived_{name}"));
    }
    let result = rpc(
        server,
        &target.namespace,
        &target.agent,
        "tools/call",
        json!({"name":"get_session_start","arguments":{"space_id":target.space["id"]}}),
    )
    .await?;
    ensure!(
        result["isError"] == true && result["structuredContent"]["code"] == "space.archived",
        "session delivery on archived space: {result}"
    );
    unchanged(server, target, before, "session delivery").await?;
    ledger.insert("case archived_RecordSpaceContextDelivery".into());
    Ok(())
}

async fn private_writes(
    server: &RunningServer,
    target: &Target,
    before: &[Value],
    proposal: &Value,
    ledger: &mut Ledger,
) -> Result<()> {
    let pc = target.path(&format!("{SPACE}/personal-context"))?;
    let token = Some(&target.owner.browser);
    let id = proposal["proposal"]["id"]
        .as_str()
        .context("Personal context proposal ID")?;
    let approve = server
        .request(Method::POST, &format!("{pc}/proposals/{id}/approve"), token)
        .json(&json!({"revision":proposal["revision"]}))
        .send()
        .await?;
    problem(approve, StatusCode::CONFLICT, "space.archived").await?;
    unchanged(server, target, before, "approve suggestion").await?;
    ledger.insert("case archived_ApprovePersonalContextProposal".into());
    let decline = server
        .request(Method::POST, &format!("{pc}/proposals/{id}/decline"), token)
        .json(&json!({"revision":proposal["revision"]}))
        .send()
        .await?;
    ensure!(
        decline.status().is_success(),
        "decline suggestion: {}",
        decline.text().await?
    );
    let declined = read(server, &pc, &target.owner.browser).await?;
    ensure!(declined["proposals"] == json!([]));
    let deletion = server
        .request(Method::DELETE, &pc, token)
        .json(&json!({"revision":declined["revision"],"confirm":true}))
        .send()
        .await?;
    ensure!(
        deletion.status().is_success(),
        "delete context: {}",
        deletion.text().await?
    );
    ensure!(read(server, &pc, &target.owner.browser).await?["text"].is_null());
    ledger.insert("case archived_DeletePersonalContext".into());
    ledger.insert("case archived_DeclinePersonalContextProposal".into());
    Ok(())
}

pub(super) async fn state_change(
    server: &RunningServer,
    target: &Target,
    action: &str,
    state: &str,
) -> Result<()> {
    let path = target.path(&format!("{SPACE}/{action}"))?;
    let response = if action == "archive" {
        confirmed_write(
            server,
            &target.owner.browser,
            Method::POST,
            &path,
            json!({}),
        )
        .await?
    } else {
        server
            .request(Method::POST, &path, Some(&target.owner.browser))
            .send()
            .await?
    };
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(
        status == StatusCode::OK && body["state"] == state,
        "{action}: {status} {body}"
    );
    let expected_archiver = if state == "archived" {
        &target.space["caller_person"]
    } else {
        &Value::Null
    };
    ensure!(
        body["archived_by"] == *expected_archiver
            && body["archived_at"].is_string() == (state == "archived"),
        "{action} archive mark: {body}"
    );
    assert_space_link(server, target, &body).await
}

async fn assert_space_link(server: &RunningServer, target: &Target, space: &Value) -> Result<()> {
    let short_link = text(&target.space, "short_link")?;
    let (_, token) = short_link.rsplit_once("/s/").context("space link token")?;
    let path = format!("/v1/namespaces/{}/links/{token}", target.namespace.slug);
    let link = read(server, &path, &target.owner.browser).await?;
    ensure!(
        space["short_link"] == short_link
            && link["kind"] == "space"
            && link["short_link"] == short_link
            && link["space"]
                == json!({
                    "id": space["id"],
                    "slug": space["slug"],
                    "name": space["name"],
                    "state": space["state"],
                    "archived_by": space["archived_by"],
                    "archived_at": space["archived_at"],
                    "hold": space["hold"],
                }),
        "{} space link: {link}",
        space["state"]
    );
    Ok(())
}

async fn snapshot(server: &RunningServer, target: &Target) -> Result<Vec<Value>> {
    let mut values = target.space_snapshot(server).await?;
    for response in &mut values {
        for item in response
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(hold) = item.get_mut("hold").and_then(Value::as_object_mut) {
                // A hold's server time describes this read, so it changes without a write.
                hold.remove("server_time");
            }
        }
    }
    let pc = target.path(&format!("{SPACE}/personal-context"))?;
    values.push(read(server, &pc, &target.owner.browser).await?);
    let discovery = super::routes::discovery(server).await?;
    if discovery["surfaces"]
        .as_array()
        .is_some_and(|surfaces| surfaces.iter().any(|name| name == "audit_log"))
    {
        let path = target.path("/v1/namespaces/{namespace}/audit-events")?;
        values.push(archived_audit_page(server, target, &path).await?);
    }
    Ok(values)
}

async fn archived_audit_page(server: &RunningServer, target: &Target, path: &str) -> Result<Value> {
    timeout(AUDIT_WAIT, async {
        loop {
            let page = read(server, path, &target.owner.browser).await?;
            // The archive event follows its cascade in the log consumed by the audit projection.
            if page["items"].as_array().into_iter().flatten().any(|item| {
                item["kind"] == "space.archived" && item["target"]["id"] == target.space["id"]
            }) {
                return Ok(page);
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("audit projection did not reach the archive")?
}

async fn unchanged(
    server: &RunningServer,
    target: &Target,
    before: &[Value],
    operation: &str,
) -> Result<()> {
    let after = snapshot(server, target).await?;
    for (index, (previous, current)) in before.iter().zip(&after).enumerate() {
        ensure!(
            previous == current,
            "{operation} changed snapshot item {index}"
        );
    }
    ensure!(
        before.len() == after.len(),
        "{operation} changed the snapshot length"
    );
    Ok(())
}

pub enum ArchivedWriteCase {
    Allowed(WriteDriver),
    Refused(WriteDriver),
    Unscoped(&'static str),
}

impl ArchivedWriteCase {
    pub fn check(self, operation: &'static str, ledger: &Ledger) -> Result<()> {
        match self {
            Self::Refused(driver) | Self::Allowed(driver) => {
                driver.result(operation, ledger)?;
            }
            Self::Unscoped(reason) => {
                ensure!(!reason.is_empty(), "missing scope reason for {operation}")
            }
        }
        Ok(())
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! __archived_write_cases {
    () => {
        $crate::__archived_write_cases! {
            AcceptTask => Refused(Case("archived_accept_task")),
            AddAccountEvent => Unscoped("operates outside a single space"),
            SuggestTask => Refused(Case("archived_suggest_task")); held,
            SuggestGoal => Refused(Case("archived_suggest_goal")); held,
            WithdrawSuggestion => Refused(Case("archived_withdraw_suggestion")); held,
            ReadBackSuggestion => Refused(Case("archived_read_back_suggestion")); held,
            CorrectSuggestion => Refused(Case("archived_correct_suggestion")); held,
            AddressSuggestion => Refused(Case("archived_address_suggestion")); held,
            DeclineSuggestion => Refused(Case("archived_decline_suggestion")); held,
            AddCheckpoint => Refused(Case("archived_add_checkpoint")),
            AddComment => Refused(Case("archived_AddComment")),
            AddExportContents => Allowed(Library("create_export_saves_space_zip_for_owner")),
            AddFinding => Refused(Case("archived_AddFinding")); held,
            AddRound => Refused(Case("archived_AddRound")); held,
            AddGoalUpdate => Refused(Case("archived_AddGoalUpdate")); held,
            AddSpendReport => Refused(Case("archived_AddSpendReport")); held,
            RevisePlan => Refused(Case("archived_RevisePlan")); held,
            AddMember => Refused(Case("archived_AddMember")),
            AddPerson => Unscoped("operates outside a single space"),
            AddFileTexts => Allowed(Library("file search scenario")),
            AddRenditions => Allowed(Library("previews dispatch scenario")),
            AddPin => Refused(Case("archived_AddPin")); held,
            MakeGoalStanding => Refused(Case("archived_MakeGoalStanding")); held,
            AddGoalPeriods => Refused(Library("goals health job scenario")),
            ChangeGoal => Refused(Case("archived_ChangeGoal")); held,
            ChangeGoalGates => Refused(Case("archived_ChangeGoalGates")); held,
            DropGoal => Refused(Case("archived_DropGoal")); held,
            ApproveGoal => Refused(Case("archived_ApproveGoal")); held,
            DeclineGoal => Refused(Case("archived_DeclineGoal")); held,
            ProposeGoal => Refused(Case("archived_propose_goal")); held,
            ProposeGoalChange => Refused(Case("archived_propose_goal_change")); held,
            ConfirmGoal => Refused(Case("archived_ConfirmGoal")); held,
            BlockGoal => Refused(Case("archived_BlockGoal")); held,
            AckGoal => Refused(Case("archived_AckGoal")); held,
            OfferGoal => Refused(Case("archived_OfferGoal")); held,
            AcceptGoal => Refused(Case("archived_AcceptGoal")); held,
            AnswerGoal => Refused(Case("archived_AnswerGoal")); held,
            NotYetGoal => Refused(Case("archived_NotYetGoal")); held,
            PursueGoal => Refused(Case("archived_pursue_goal")); held,
            JoinGoal => Refused(Case("archived_join_goal")); held,
            BindGoal => Refused(Case("archived_bind_goal")); held,
            ReleaseGoal => Refused(Case("archived_release_goal")); held,
            ReopenGoal => Refused(Case("archived_ReopenGoal")); held,
            ChangeGoalHealth => Refused(Library("goals health job scenario")),
            SetGoal => Refused(Case("archived_SetGoal")); held,
            AddRequestReminders => Refused(Library("tenants archive scenario")),
            AnswerRequest => Refused(Case("archived_AnswerRequest")),
            ApprovePersonRequest => Refused(Case("archived_ApprovePersonRequest")),
            ApprovePersonalContextProposal => Refused(Case("archived_ApprovePersonalContextProposal")),
            ApproveRequest => Refused(Case("archived_ApproveRequest")); held,
            ArchiveSpace => Allowed(Case("archived_ArchiveSpace")); held,
            AskApproval => Refused(Case("archived_ask_approval")),
            AskQuestion => Refused(Case("archived_ask_question")),
            AskSponsor => Refused(Case("archived_AskSponsor")); held,
            AttachKnowledge => Refused(Case("archived_AttachKnowledge")); held,
            BindAgentSession => Refused(Case("archived_get_session_start")); held,
            CancelTask => Refused(Case("archived_CancelTask")),
            ChangeAccountStop => Unscoped("operates outside a single space"),
            ChangeAppearance => Unscoped("operates outside a single space"),
            ChangeKnowledgeEntry => Refused(Case("archived_ChangeKnowledgeEntry")),
            ChangeLapsedClaims => Refused(Library("tenants archive scenario")),
            ChangeMember => Refused(Case("archived_ChangeMember")),
            ChangeNotificationSettings => Unscoped("operates outside a single space"),
            ChangePassword => Unscoped("operates outside a single space"),
            ChangePerson => Unscoped("operates outside a single space"),
            ChangePersonGrants => Unscoped("operates outside a single space"),
            ChangeProfile => Unscoped("operates outside a single space"),
            ChangeQuietFlags => Refused(Library("tenants archive scenario")),
            ChangeSpace => Refused(Case("archived_ChangeSpace")); held,
            ChangeSpaceHold => Allowed(Library("space_hold")),
            ChangeSpaceRoleCap => Allowed(Library("change_space_role_cap_updates_archived_memberships")),
            ChangeTask => Refused(Case("archived_change_task")); held,
            ChangeTenant => Unscoped("operates outside a single space"),
            ClaimTask => Refused(Case("archived_claim_task")),
            CompleteAgentFile => Refused(Library("agent_file_stores archive scenario")),
            RemoveFile => Refused(Library("check_file_remove_refuses_archived_space")),
            ReportFile => Refused(Library("report_file_link_refuses_archived_space")),
            RestoreFile => Refused(Library("restore_refuses_archived_space")),
            CreateAccount => Unscoped("operates outside a single space"),
            AddRun => Unscoped("operates outside a single space"),
            CreateAgentSignIn => Unscoped("operates outside a single space"),
            CreateCliSignIn => Unscoped("operates outside a single space"),
            DeleteCliSignIn => Unscoped("operates outside a single space"),
            CreateExport => Allowed(Library("create_export_saves_space_zip_for_owner")),
            CreateKnowledgeEntry => Refused(Case("archived_CreateKnowledgeEntry")),
            CreateSession => Unscoped("operates outside a single space"),
            CreateSetupLink => Unscoped("operates outside a single space"),
            CreateConfirmLink => Unscoped("operates outside a single space"),
            CreateSpace => Unscoped("creates a new space"),
            CreateStepUp => Refused(Library("tenants archive scenario")),
            CreateTask => Refused(Case("archived_create_task")),
            CreateTenant => Unscoped("operates outside a single space"),
            CreateToken => Unscoped("operates outside a single space"),
            DeclineAgent => Refused(Case("archived_DeclineAgent")),
            DeclinePersonalContextProposal => Allowed(Case("archived_DeclinePersonalContextProposal")),
            DeclineRequest => Refused(Case("archived_DeclineRequest")),
            DeclineTask => Refused(Case("archived_decline_task")),
            DeleteAccount => Unscoped("operates outside a single space"),
            DeleteFile => Allowed(Library("services/daemon/tests/api/agents/agent_files/deletion.rs::archived_space_allows_only_owner_deletion")),
            DeleteComment => Refused(Case("archived_DeleteComment")),
            DeleteExpiredAccountLinks => Unscoped("operates outside a single space"),
            DeleteExpiredAuthorizationCodes => Unscoped("operates outside a single space"),
            DeleteExpiredHandOffs => Unscoped("operates outside a single space"),
            DeleteExpiredDeviceSignInRequests => Unscoped("operates outside a single space"),
            DeleteExpiredSignIns => Unscoped("operates outside a single space"),
            DeleteKnowledgeEntry => Refused(Case("archived_DeleteKnowledgeEntry")),
            DeletePersonalContext => Allowed(Case("archived_DeletePersonalContext")),
            DeleteReadyExports => Unscoped("expires exports across spaces and namespaces"),
            DeleteReplacedRefreshTokens => Unscoped("operates outside a single space"),
            ChangeSession => Unscoped("operates outside a single space"),
            DeleteSession => Unscoped("operates outside a single space"),
            DeleteTask => Refused(Library("tenants archive scenario")),
            DeleteTenant => Unscoped("operates outside a single space"),
            DeleteUnusedClients => Unscoped("operates outside a single space"),
            DisconnectAgent => Unscoped("operates outside a single space"),
            DisconnectSignIn => Unscoped("operates outside a single space"),
            EditComment => Refused(Case("archived_EditComment")),
            EndAbandonedStores => Allowed(Library("agent_file_stores archive scenario")),
            FinishTask => Refused(Case("archived_finish_task")),
            HandOffRequest => Refused(Case("archived_HandOffRequest")); held,
            ReassignRequest => Refused(Case("archived_ReassignRequest")); held,
            JoinOrg => Unscoped("org joins name no space"),
            JoinSpace => Refused(Library("named_agents archive scenario")); held,
            JoinSpaceAsOwner => Refused(Case("archived_JoinSpaceAsOwner")),
            LeaveSpace => Refused(Library("members leave scenario")),
            LinkFile => Refused(Case("archived_link_file")),
            MarkInboxRead => Unscoped("operates outside a single space"),
            AddHomeOpen => Unscoped("operates outside a single space"),
            ChangeHomeLayout => Unscoped("operates outside a single space"),
            ChangeViewChoice => Unscoped("operates outside a single space"),
            ChangeConnectTool => Unscoped("operates outside a single space"),
            ChangeHomePins => Unscoped("operates outside a single space"),
            ChangeHomeTemplate => Unscoped("operates outside a single space"),
            CreateHomeLayout => Unscoped("operates outside a single space"),
            HideHomeSuggestion => Unscoped("operates outside a single space"),
            RestoreHomeLayout => Unscoped("operates outside a single space"),
            MarkSeen => Allowed(Case("archived_MarkSeen")); held,
            MarkUnusedAgentSignIn => Unscoped("operates outside a single space"),
            MovePin => Refused(Case("archived_MovePin")); held,
            OkAgent => Refused(Case("archived_OkAgent")),
            PassPersonRequest => Refused(Library("tenants archive scenario")),
            ProposePersonalContext => Refused(Case("archived_propose_personal_context")),
            RecordKeyOutcome => Unscoped("operates outside a single space"),
            RecordSuggestionPickup => Allowed(Library("suggestions::suggest_task_delivers_in_order_and_records_pickup")),
            RecordRequestPickup => Refused(Library("tenants archive scenario")),
            RecordKnowledgeReads => Refused(Library("knowledge_health archive scenario")),
            MarkRequestOpened => Refused(Library("tenants archive scenario")),
            RecordSpaceContextDelivery => Refused(Case("archived_RecordSpaceContextDelivery")); held,
            RecordStepUpOpener => Refused(Library("tenants archive scenario")),
            RefuseAgentFile => Refused(Library("agent_file_stores archive scenario")),
            RegisterAgentFile => Refused(Case("archived_upload_file")),
            NotMeKnowledge => Refused(Case("archived_NotMeKnowledge")); held,
            UpToDateKnowledge => Refused(Case("archived_UpToDateKnowledge")); held,
            DismissKnowledge => Refused(Case("archived_DismissKnowledge")); held,
            ViewKnowledge => Refused(Case("archived_ViewKnowledge")); held,
            NotMeRequest => Refused(Case("archived_NotMeRequest")); held,
            NotMeTask => Refused(Case("archived_not_me_task")); held,
            RejectPersonRequest => Refused(Case("archived_RejectPersonRequest")); held,
            RemoveAgent => Refused(Case("archived_RemoveAgent")),
            EraseKnowledge => Allowed(Case("archived_EraseKnowledge")); held,
            RemoveComment => Allowed(Case("archived_RemoveComment")); held,
            RemoveMember => Refused(Case("archived_RemoveMember")); held,
            RemovePerson => Unscoped("operates outside a single space"),
            RemovePin => Refused(Case("archived_RemovePin")); held,
            RemoveTaskBlocker => Refused(Case("archived_RemoveTaskBlocker")),
            ChangeSpaceLayout => Refused(Case("archived_ChangeSpaceLayout")); held,
            ChangeSpaceTemplate => Refused(Case("archived_ChangeSpaceTemplate")); held,
            RestoreSpaceLayout => Refused(Case("archived_RestoreSpaceLayout")); held,
            HideSetupCard => Refused(Case("archived_HideSetupCard")); held,
            DismissSetupCard => Refused(Case("archived_DismissSetupCard")); held,
            DeleteSpace => Allowed(Library("delete_space_deletes_archived_space_and_answers_generic_after")),
            RestoreSpace => Allowed(Case("archived_RestoreSpace")),
            ReturnTask => Refused(Case("archived_return_task")),
            ReviewDateKnowledge => Refused(Case("archived_ReviewDateKnowledge")),
            ReviewTask => Refused(Case("archived_review_task")),
            RevokeExports => Unscoped("revokes exports across spaces and namespaces"),
            RevokeToken => Unscoped("operates outside a single space"),
            RevisePersonRequest => Refused(Case("archived_revise_request")),
            RollBackKnowledgeEntry => Refused(Case("archived_RollBackKnowledgeEntry")),
            RotateJoinCode => Refused(Case("archived_RotateJoinCode")); held,
            RuleKnowledge => Refused(Case("archived_RuleKnowledge")),
            SetPersonalContext => Refused(Case("archived_set_personal_context")); held,
            StartTask => Refused(Case("archived_start_task")),
            SubmitPersonRequest => Refused(Case("archived_propose_knowledge")),
            VerifyTask => Refused(Case("archived_verify_task")),
            WithdrawPersonRequest => Refused(Case("archived_WithdrawPersonRequest")),
            WithdrawReport => Refused(Library("withdraw_file_report_refuses_archived_space")),
            WithdrawRequest => Refused(Case("archived_withdraw_request")),
        }
    };
    ($($operation:ident => $driver:expr $(; $held:ident)?),+ $(,)?) => {
        fn archived_write_results(ledger: &$crate::IsolationLedger) -> ::anyhow::Result<()> {
            fn case(operation: ::lorebay_core::WriteOperation) -> $crate::ArchivedWriteCase {
                use $crate::ArchivedWriteCase::{Allowed, Refused, Unscoped};
                use $crate::IsolationWriteDriver::{Case, Library};
                match operation {
                    $(::lorebay_core::WriteOperation::$operation => $driver),+
                }
            }
            $(
                let name = stringify!($operation);
                case(::lorebay_core::WriteOperation::$operation).check(name, ledger)?;
                $($crate::__archived_write_cases!($held ledger, name);)?
            )+
            Ok(())
        }
    };
    (held $ledger:ident, $name:ident) => {
        ::anyhow::ensure!($ledger.contains(&format!("case held_{}", $name)), "unexecuted hold case: {}", $name);
    };
}
