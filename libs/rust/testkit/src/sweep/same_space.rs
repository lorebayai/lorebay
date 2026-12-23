use std::time::Duration;

use anyhow::{Result, ensure};
use futures_util::future::join_all;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::{OrgHandle, PersonHandle, RunningServer, TokenHandle, TwoTenants};

use super::routes::{Target, problem, provision_agent, read};
use super::text;
use super::{AUDIT_WAIT, Ledger};

pub async fn run(
    server: &RunningServer,
    fixture: &TwoTenants,
    org: &OrgHandle,
    target: &Target,
    ledger: &mut Ledger,
) -> Result<()> {
    let base = format!(
        "/v1/namespaces/{}/spaces/{}",
        org.slug,
        text(&target.space, "slug")?
    );
    let pc = format!("{base}/personal-context");
    let members = format!("{base}/members");
    promote(server, &fixture.alice, &members, &fixture.bob, "owner").await?;
    let (ben_agent, _, _) =
        provision_agent(server, &fixture.bob, org, &target.space, "ben-agent").await?;
    invisible(server, fixture, target, &pc, &ben_agent).await?;
    record(ledger, "invisible");
    identical_refusals(server, fixture, target, &pc, &ben_agent).await?;
    record(ledger, "identical_refusals");
    super::same_space_mcp::run(server, fixture, org, (target, &pc), &ben_agent).await?;
    record(ledger, "mcp");
    decide_race(server, fixture, target, &pc).await?;
    record(ledger, "decide_race");
    share_line((server, fixture, org, target), &pc, &ben_agent).await?;
    record(ledger, "share_line");
    viewer(server, fixture, &pc, &members).await?;
    record(ledger, "viewer");
    rejoin_retry(server, fixture, org, target).await?;
    record(ledger, "rejoin_retry");
    Ok(())
}

fn record(ledger: &mut Ledger, step: &str) {
    ledger.insert(format!("case same_space_{step}"));
}

async fn promote(
    server: &RunningServer,
    actor: &PersonHandle,
    members: &str,
    person: &PersonHandle,
    role: &str,
) -> Result<()> {
    let response = server
        .request(
            Method::PATCH,
            &format!("{members}/{}", person.username),
            Some(&actor.browser),
        )
        .json(&json!({"role": role, "confirm": true}))
        .send()
        .await?;
    ensure!(
        response.status() == StatusCode::OK,
        "change member role: {}",
        response.text().await?
    );
    Ok(())
}

async fn invisible(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    pc: &str,
    ben_agent: &TokenHandle,
) -> Result<()> {
    let initial = read(server, pc, &fixture.alice.browser).await?;
    let revision = text(&initial, "revision")?;
    let saved = server
        .request(Method::POST, pc, Some(&fixture.alice.browser))
        .json(&json!({"revision": revision, "text": "ana-private-marker"}))
        .send()
        .await?;
    ensure!(saved.status() == StatusCode::OK, "Ana save");
    let saved: Value = saved.json().await?;
    let proposal = server
        .request(
            Method::POST,
            &format!("{pc}/proposals"),
            Some(&target.agent),
        )
        .json(&json!({
            "revision": text(&saved, "revision")?,
            "text": "ana-proposal-marker"
        }))
        .send()
        .await?;
    ensure!(proposal.status() == StatusCode::CREATED, "Ana proposal");
    let proposal: Value = proposal.json().await?;
    let proposal_id = text(&proposal["proposal"], "id")?;
    for token in [&fixture.bob.browser, ben_agent] {
        let body = read(server, pc, token).await?;
        ensure!(body["text"].is_null(), "Ben read leaked text: {body}");
        ensure!(
            body.get("proposals")
                .is_none_or(|value| value.as_array().is_some_and(Vec::is_empty)),
            "Ben read leaked proposals: {body}"
        );
        let rendered = body.to_string();
        for marker in ["ana-private-marker", "ana-proposal-marker", proposal_id] {
            ensure!(!rendered.contains(marker), "Ben read leaked {marker}");
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one refusal sweep compares each paired problem body and selector boundary"
)]
async fn identical_refusals(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    pc: &str,
    ben_agent: &TokenHandle,
) -> Result<()> {
    let ben = read(server, pc, &fixture.bob.browser).await?;
    let ben_revision = text(&ben, "revision")?;
    let ana_before = read(server, pc, &fixture.alice.browser).await?;
    let ana_revision = text(&ana_before, "revision")?;
    let proposal_id = ana_before["proposals"][0]["id"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Ana proposal id"))?;
    let fresh = Uuid::now_v7();
    let first = problem(
        server
            .request(
                Method::POST,
                &format!("{pc}/proposals/{proposal_id}/approve"),
                Some(&fixture.bob.browser),
            )
            .json(&json!({"revision": ben_revision}))
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    let second = problem(
        server
            .request(
                Method::POST,
                &format!("{pc}/proposals/{fresh}/approve"),
                Some(&fixture.bob.browser),
            )
            .json(&json!({"revision": ben_revision}))
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    ensure!(first == second, "foreign proposal refusals differ");
    let stale = problem(
        server
            .request(Method::POST, pc, Some(&fixture.bob.browser))
            .json(&json!({"revision": ana_revision, "text": "probe"}))
            .send()
            .await?,
        StatusCode::CONFLICT,
        "knowledge.context_changed",
    )
    .await?;
    let zero = problem(
        server
            .request(Method::POST, pc, Some(&fixture.bob.browser))
            .json(&json!({"revision": "0", "text": "probe"}))
            .send()
            .await?,
        StatusCode::CONFLICT,
        "knowledge.context_changed",
    )
    .await?;
    ensure!(stale == zero, "stale revision refusals differ");
    let selector = "Choose a space. Personal context always belongs to you.";
    let first = problem(
        server
            .request(Method::POST, pc, Some(&fixture.bob.browser))
            .json(&json!({
                "revision": ben_revision,
                "text": "probe",
                "person_id": target.person_id
            }))
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    let second = problem(
        server
            .request(Method::POST, pc, Some(&fixture.bob.browser))
            .json(&json!({
                "revision": ben_revision,
                "text": "probe",
                "person_id": Uuid::now_v7().to_string()
            }))
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    ensure!(first == second, "selector refusals differ");
    ensure!(first["detail"] == selector, "selector detail");
    let query = problem(
        server
            .request(
                Method::GET,
                &format!("{pc}?owner=alice"),
                Some(&fixture.bob.browser),
            )
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    ensure!(query["detail"] == selector, "query selector detail");
    let ben_agent_read = read(server, pc, ben_agent).await?;
    let ben_agent_revision = text(&ben_agent_read, "revision")?;
    let first = problem(
        server
            .request(Method::POST, pc, Some(ben_agent))
            .json(&json!({
                "revision": ben_agent_revision,
                "text": "probe",
                "proposal_id": proposal_id
            }))
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    let second = problem(
        server
            .request(Method::POST, pc, Some(ben_agent))
            .json(&json!({
                "revision": ben_agent_revision,
                "text": "probe",
                "proposal_id": Uuid::now_v7().to_string()
            }))
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    ensure!(first == second, "agent proposal refusals differ");
    ensure!(
        read(server, pc, &fixture.alice.browser).await? == ana_before,
        "foreign refusals changed Ana's Personal context"
    );
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one concurrency scenario sends three decided actions together"
)]
async fn decide_race(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    pc: &str,
) -> Result<()> {
    let before = read(server, pc, &fixture.alice.browser).await?;
    let revision = text(&before, "revision")?.to_owned();
    let existing = before["proposals"][0]["id"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Ana proposal id"))?
        .to_owned();
    let response = server
        .request(
            Method::POST,
            &format!("{pc}/proposals"),
            Some(&target.agent),
        )
        .json(&json!({"revision": revision, "text": "ana-proposal-marker-2"}))
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    let proposal = if status == StatusCode::CREATED {
        text(&body["proposal"], "id")?.to_owned()
    } else {
        ensure!(
            status == StatusCode::CONFLICT && body["code"] == "knowledge.context_proposal_pending",
            "second proposal: {status} {body}"
        );
        existing
    };
    let approve = server
        .request(
            Method::POST,
            &format!("{pc}/proposals/{proposal}/approve"),
            Some(&fixture.alice.browser),
        )
        .json(&json!({"revision": revision}))
        .send();
    let decline = server
        .request(
            Method::POST,
            &format!("{pc}/proposals/{proposal}/decline"),
            Some(&fixture.alice.browser),
        )
        .json(&json!({"revision": revision}))
        .send();
    let set = server
        .request(Method::POST, pc, Some(&fixture.alice.browser))
        .json(&json!({"revision": revision, "text": "ana-race-marker"}))
        .send();
    let responses = join_all([approve, decline, set]).await;
    let mut statuses = Vec::new();
    for response in responses {
        statuses.push(response?.status());
    }
    ensure!(
        !(statuses[0].is_success() && statuses[1].is_success()),
        "approve and decline both succeeded: {statuses:?}"
    );
    ensure!(
        !(statuses[0].is_success() && statuses[2].is_success()),
        "approve and set both succeeded: {statuses:?}"
    );
    for status in statuses {
        ensure!(
            status.is_success()
                || status == StatusCode::NOT_FOUND
                || status == StatusCode::CONFLICT,
            "decide race status: {status}"
        );
    }
    Ok(())
}

async fn share_line(
    (server, fixture, org, target): (&RunningServer, &TwoTenants, &OrgHandle, &Target),
    pc: &str,
    ben_agent: &TokenHandle,
) -> Result<()> {
    let initial = read(server, pc, &fixture.alice.browser).await?;
    let saved = server
        .request(Method::POST, pc, Some(&fixture.alice.browser))
        .json(&json!({
            "revision": text(&initial, "revision")?,
            "text": "ana-shared-line\nana-still-private-marker"
        }))
        .send()
        .await?;
    ensure!(saved.status() == StatusCode::OK, "Ana save before share");
    let saved: Value = saved.json().await?;
    let ana_rev = text(&saved, "revision")?;
    share_line_refusals((server, fixture, target), pc, ben_agent, ana_rev).await?;
    let propose_url = format!("{pc}/propose");
    let body = json!({
        "revision": ana_rev, "first_line": 1, "last_line": 1,
        "path": "notes/ana-shared", "summary": "Shared note", "confirm": false
    });
    let preview = problem(
        server
            .request(Method::POST, &propose_url, Some(&fixture.alice.browser))
            .json(&body)
            .send()
            .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    ensure!(
        preview["preview"][0]["body"] == "ana-shared-line"
            && !preview.to_string().contains("ana-still-private-marker"),
        "share preview body: {preview}"
    );
    let mut commit_body = body;
    commit_body["confirm"] = json!(true);
    let created = server
        .request(Method::POST, &propose_url, Some(&fixture.alice.browser))
        .json(&commit_body)
        .send()
        .await?;
    ensure!(created.status() == StatusCode::CREATED, "share commit");
    let created: Value = created.json().await?;
    let req_id = text(&created["requests"][0], "id")?;
    let req_key = text(&created["requests"][0], "key")?;
    verify_shared_request((server, fixture, pc), req_key, ana_rev).await?;
    verify_shared_events((server, fixture, org), req_id, req_key).await
}

async fn share_line_refusals(
    (server, fixture, target): (&RunningServer, &TwoTenants, &Target),
    pc: &str,
    ben_agent: &TokenHandle,
    ana_rev: &str,
) -> Result<()> {
    let propose_url = format!("{pc}/propose");
    let ben = read(server, pc, &fixture.bob.browser).await?;
    let ben_rev = text(&ben, "revision")?;
    let mut rev_results = Vec::new();
    for rev in [ana_rev, "0"] {
        let resp = server.request(Method::POST, &propose_url, Some(&fixture.bob.browser)).json(&json!({
            "revision": rev, "first_line": 1, "last_line": 1, "path": "notes/ben-probe", "summary": "Probe"
        })).send().await?;
        rev_results.push(problem(resp, StatusCode::CONFLICT, "knowledge.context_changed").await?);
    }
    ensure!(
        rev_results[0] == rev_results[1],
        "share stale revision refusals differ"
    );
    let mut sel_results = Vec::new();
    for pid in [target.person_id.clone(), Uuid::now_v7().to_string()] {
        let resp = server.request(Method::POST, &propose_url, Some(&fixture.bob.browser)).json(&json!({
            "revision": ben_rev, "first_line": 1, "last_line": 1, "path": "notes/ben-probe", "summary": "Probe", "person_id": pid
        })).send().await?;
        sel_results
            .push(problem(resp, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await?);
    }
    ensure!(
        sel_results[0] == sel_results[1],
        "share selector refusals differ"
    );
    let agent_resp = server
        .request(Method::POST, &propose_url, Some(ben_agent))
        .json(&json!({"first_line": 1}))
        .send()
        .await?;
    problem(agent_resp, StatusCode::FORBIDDEN, "caller.person_only").await?;
    Ok(())
}

async fn verify_shared_request(
    (server, fixture, pc): (&RunningServer, &TwoTenants, &str),
    req_key: &str,
    ana_rev: &str,
) -> Result<()> {
    let base = pc.trim_end_matches("/personal-context");
    let shared_req = read(
        server,
        &format!("{base}/requests/{req_key}"),
        &fixture.bob.browser,
    )
    .await?;
    ensure!(
        shared_req["proposals"][0]["new_content"] == "ana-shared-line",
        "shared proposal content mismatch: {shared_req}"
    );
    let rendered = shared_req.to_string();
    for forbidden in [
        "ana-still-private-marker",
        "personal-context",
        "personal_context",
    ] {
        ensure!(
            !rendered.contains(forbidden),
            "shared request leaked {forbidden}"
        );
    }
    let after = read(server, pc, &fixture.alice.browser).await?;
    ensure!(
        after["revision"] == ana_rev
            && after["text"] == "ana-shared-line\nana-still-private-marker",
        "Ana's Personal context changed on share: {after}"
    );
    Ok(())
}

async fn verify_shared_events(
    (server, fixture, org): (&RunningServer, &TwoTenants, &OrgHandle),
    req_id: &str,
    req_key: &str,
) -> Result<()> {
    let audit_path = format!(
        "/v1/namespaces/{}/audit-events?kind=knowledge.proposed&kind=request.created&limit=100",
        org.slug
    );
    let mut last_page = Value::Null;
    let matched = timeout(AUDIT_WAIT, async {
        loop {
            let page = read(server, &audit_path, &fixture.alice.browser)
                .await
                .map_err(|err| {
                    if err.to_string().contains("501 Not Implemented") {
                        err.context("audit: true is required for isolation_sweep!")
                    } else {
                        err
                    }
                })?;
            let items: Vec<Value> = page["items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|item| item["target"]["id"] == req_id)
                .collect();
            if items.len() >= 2 {
                break Ok::<Vec<Value>, anyhow::Error>(items);
            }
            last_page = page;
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|err| {
        anyhow::anyhow!(
            "audit-events poll timed out for {req_id} ({req_key}): {err}; last={last_page}"
        )
    })??;
    let mut kinds: Vec<&str> = matched
        .iter()
        .filter_map(|item| item["kind"].as_str())
        .collect();
    kinds.sort_unstable();
    ensure!(
        kinds == ["knowledge.proposed", "request.created"],
        "unexpected audit events: {matched:?}"
    );
    let events_text = Value::Array(matched).to_string();
    for forbidden in [
        "ana-still-private-marker",
        "personal-context",
        "personal_context",
    ] {
        ensure!(
            !events_text.contains(forbidden),
            "audit events leaked {forbidden}"
        );
    }
    Ok(())
}

async fn viewer(
    server: &RunningServer,
    fixture: &TwoTenants,
    pc: &str,
    members: &str,
) -> Result<()> {
    let ben = read(server, pc, &fixture.bob.browser).await?;
    let key = Uuid::now_v7().to_string();
    let body = json!({
        "revision": text(&ben, "revision")?,
        "text": "viewer-keyed-marker"
    });
    let saved = server
        .request(Method::POST, pc, Some(&fixture.bob.browser))
        .header("Idempotency-Key", &key)
        .json(&body)
        .send()
        .await?;
    ensure!(saved.status() == StatusCode::OK, "keyed owner save");
    promote(server, &fixture.alice, members, &fixture.bob, "viewer").await?;
    let refused = problem(
        server
            .request(Method::POST, pc, Some(&fixture.bob.browser))
            .header("Idempotency-Key", &key)
            .json(&body)
            .send()
            .await?,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await?;
    ensure!(
        refused["code"] == "access.role_not_allowed",
        "viewer repeat refusal"
    );
    let problem = problem(
        server
            .request(Method::POST, pc, Some(&fixture.bob.browser))
            .json(&json!({
                "revision": text(&ben, "revision")?,
                "text": "viewer-write"
            }))
            .send()
            .await?,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await?;
    ensure!(
        problem["code"] == "access.role_not_allowed",
        "viewer refusal"
    );
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one rejoin flow covers keyed save, removal, re-add, and replay"
)]
async fn rejoin_retry(
    server: &RunningServer,
    fixture: &TwoTenants,
    org: &OrgHandle,
    target: &Target,
) -> Result<()> {
    let base = format!(
        "/v1/namespaces/{}/spaces/{}",
        org.slug,
        text(&target.space, "slug")?
    );
    let pc = format!("{base}/personal-context");
    let members = format!("{base}/members");
    promote(server, &fixture.alice, &members, &fixture.bob, "owner").await?;
    let ben = read(server, &pc, &fixture.bob.browser).await?;
    let key = Uuid::now_v7().to_string();
    let save_body = json!({
        "revision": text(&ben, "revision")?,
        "text": "ben-private-marker"
    });
    let saved = server
        .request(Method::POST, &pc, Some(&fixture.bob.browser))
        .header("Idempotency-Key", &key)
        .json(&save_body)
        .send()
        .await?;
    ensure!(saved.status() == StatusCode::OK, "Ben keyed save");
    let agents_path = format!("/v1/namespaces/{}/agents", org.slug);
    let agents = read(server, &agents_path, &fixture.bob.browser).await?;
    let agent_id = agents["items"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("agents"))?
        .iter()
        .find(|agent| agent["name"] == "ben-agent")
        .and_then(|agent| agent["id"].as_str())
        .ok_or_else(|| anyhow::anyhow!("ben-agent not listed"))?;
    let removed_agent = server
        .request(
            Method::DELETE,
            &format!("{base}/agents/{agent_id}"),
            Some(&fixture.bob.browser),
        )
        .json(&json!({"confirm":true}))
        .send()
        .await?;
    ensure!(
        removed_agent.status() == StatusCode::OK,
        "remove Ben's agent"
    );
    let removed = server
        .request(
            Method::DELETE,
            &format!("{members}/{}", fixture.bob.username),
            Some(&fixture.alice.browser),
        )
        .json(&json!({"confirm":true}))
        .send()
        .await?;
    ensure!(removed.status() == StatusCode::OK, "remove Ben");
    problem(
        server
            .request(Method::POST, &pc, Some(&fixture.bob.browser))
            .header("Idempotency-Key", &key)
            .json(&save_body)
            .send()
            .await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    let added = server
        .request(Method::POST, &members, Some(&fixture.alice.browser))
        .json(&json!({"person": fixture.bob.username, "role": "owner"}))
        .send()
        .await?;
    ensure!(added.status() == StatusCode::CREATED, "re-add Ben");
    let repeated = server
        .request(Method::POST, &pc, Some(&fixture.bob.browser))
        .header("Idempotency-Key", &key)
        .json(&save_body)
        .send()
        .await?;
    ensure!(repeated.status() == StatusCode::OK, "repeat after rejoin");
    let body: Value = repeated.json().await?;
    ensure!(
        body == json!({"outcome":"done","replayed":true}),
        "repeat receipt: {body}"
    );
    let after = read(server, &pc, &fixture.bob.browser).await?;
    ensure!(
        after["text"].is_null(),
        "repeat reapplied Ben's text: {after}"
    );
    ensure!(
        !after.to_string().contains("ben-private-marker"),
        "Ben's text leaked after removal"
    );
    Ok(())
}
