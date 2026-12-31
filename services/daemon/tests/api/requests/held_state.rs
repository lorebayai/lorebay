use anyhow::{Context, Result, ensure};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, create_password_session_for, done_result, namespace_space_path,
};
use crate::requests::answers::{HeldEnv, held_env, post_hold};
use crate::requests::request_emails::{authorized_agent, person_id};
use crate::tasks::helpers::create as create_task;

async fn post_with_key(
    server: &Server,
    token: &Value,
    path: &str,
    key: Option<&str>,
    body: Option<&Value>,
) -> Result<Response> {
    let mut req = server
        .internal(Method::POST, path, "127.0.0.1")
        .bearer_auth(token["access_token"].as_str().context("token")?);
    if let Some(key) = key {
        req = req.header("Idempotency-Key", key);
    }
    if let Some(body) = body {
        req = req.json(body);
    }
    Ok(req.send().await?)
}

async fn read_request(server: &Server, token: &Value, slug: &str, id: &str) -> Result<Value> {
    let path = format!("{}/requests/{id}", namespace_space_path(slug));
    let res = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(token["access_token"].as_str().context("token")?)
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::OK,
        "read: {}",
        res.text().await?
    );
    Ok(res.json().await?)
}

async fn ask_outcome(server: &Server, token: &Value, key: &str) -> Result<(StatusCode, Value)> {
    let path = format!("/v1/namespaces/team/write-keys/{key}/outcome");
    let res = post_with_key(server, token, &path, None, None).await?;
    Ok((res.status(), res.json().await?))
}

async fn team_namespace_id(server: &Server, token: &Value) -> Result<String> {
    let bearer = token["access_token"].as_str().context("token")?;
    Ok(server.namespace_id(Some(bearer), "team").await)
}

async fn setup_dismissable_held_question(env: &HeldEnv) -> Result<(String, String)> {
    let harbor = authorized_agent(&env.server, &env.dana, "Harbor").await;
    let task = create_task(&env.server, &harbor, &env.slug, "Done task").await;
    let task_id = task["task_id"].as_str().context("task id")?;
    let space = namespace_space_path(&env.slug);
    let to = person_id(&env.server, &env.dana, "bob").await?;
    let ask = json!({
        "to": to,
        "question": "Dismiss me?",
        "task_id": task_id,
        "options": [{"label": "Yes"}, {"label": "No"}]
    });
    let asked = done_result(
        post_with_key(
            &env.server,
            &env.dana,
            &format!("{space}/requests/ask"),
            None,
            Some(&ask),
        )
        .await?
        .json()
        .await?,
    );
    let req_id = asked["id"].as_str().context("id")?.to_owned();
    let opt = asked["words"]["options"][0]["id"]
        .as_str()
        .context("option")?;
    let finish = json!({"state": "done", "result": {"headline": "All set"}});
    let finished = post_with_key(
        &env.server,
        &harbor,
        &format!("{space}/tasks/{task_id}/finish"),
        None,
        Some(&finish),
    )
    .await?;
    ensure!(
        finished.status() == StatusCode::OK,
        "finish: {}",
        finished.text().await?
    );
    let finished_body: Value = finished.json().await?;
    assert_eq!(finished_body["state"], "done");
    post_hold(
        &env.server,
        &env.slug,
        &env.bob_web,
        &req_id,
        json!({"option": opt, "hold": true}),
    )
    .await?;
    let before = read_request(&env.server, &env.bob_web, &env.slug, &req_id).await?;
    let hold_id = before["hold"]["id"].as_str().context("hold id")?.to_owned();
    Ok((req_id, hold_id))
}

#[tokio::test]
async fn dismiss_without_held_leaves_held_pick() -> Result<()> {
    let env = held_env("Ship it?").await?;
    let (req_id, hold_id) = setup_dismissable_held_question(&env).await?;
    let path = format!(
        "{}/requests/{req_id}/decline",
        namespace_space_path(&env.slug)
    );
    let res = post_with_key(
        &env.server,
        &env.bob_web,
        &path,
        None,
        Some(&json!({"reason": "Not yet"})),
    )
    .await?;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let problem: Value = res.json().await?;
    assert_eq!(problem["code"], "request.held_changed");
    let after = read_request(&env.server, &env.bob_web, &env.slug, &req_id).await?;
    assert_eq!(after["hold"]["state"], "held");
    assert_eq!(after["hold"]["id"], hold_id);
    Ok(())
}

#[tokio::test]
async fn undo_naming_earlier_pick_leaves_newer_pick() -> Result<()> {
    let env = held_env("Pick again?").await?;
    let first = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    let first_hold = first["hold"]["id"].as_str().context("first hold id")?;
    let second_opt = first["words"]["options"][1]["id"]
        .as_str()
        .context("second option id")?;
    post_hold(
        &env.server,
        &env.slug,
        &env.bob_web,
        &env.id,
        json!({"undo": true, "held": first_hold}),
    )
    .await?;
    post_hold(
        &env.server,
        &env.slug,
        &env.bob_web,
        &env.id,
        json!({"option": second_opt, "hold": true}),
    )
    .await?;
    let path = format!(
        "{}/requests/{}/answer",
        namespace_space_path(&env.slug),
        env.id
    );
    let stale = json!({"undo": true, "held": first_hold});
    let res = post_with_key(&env.server, &env.bob_web, &path, None, Some(&stale)).await?;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let problem: Value = res.json().await?;
    assert_eq!(problem["code"], "request.held_changed");
    assert!(
        problem["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("Wait"),
        "expected newer option in detail, got {problem}"
    );
    let after = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    assert_eq!(after["hold"]["state"], "held");
    assert_eq!(after["hold"]["option"]["id"], second_opt);
    Ok(())
}

#[tokio::test]
async fn outcome_after_accepted_hold_and_replay() -> Result<()> {
    let env = held_env("Confirm?").await?;
    let space = namespace_space_path(&env.slug);
    let to = person_id(&env.server, &env.dana, "bob").await?;
    let ask = json!({
        "to": to,
        "question": "Replay hold?",
        "options": [{"label": "Go"}, {"label": "Stop"}]
    });
    let asked = done_result(
        post_with_key(
            &env.server,
            &env.dana,
            &format!("{space}/requests/ask"),
            None,
            Some(&ask),
        )
        .await?
        .json()
        .await?,
    );
    let req_id = asked["id"].as_str().context("id")?;
    let opt = asked["words"]["options"][0]["id"]
        .as_str()
        .context("option")?;
    let key = Uuid::now_v7().to_string();
    let path = format!("{space}/requests/{req_id}/answer");
    let body = json!({"option": opt, "hold": true});
    let first = post_with_key(&env.server, &env.bob_web, &path, Some(&key), Some(&body)).await?;
    assert_eq!(first.status(), StatusCode::OK);
    let first_hold = done_result(first.json().await?)["hold"]["id"]
        .as_str()
        .context("first hold id")?
        .to_owned();
    assert!(!first_hold.is_empty());
    let ns_id = team_namespace_id(&env.server, &env.bob_web).await?;
    let (status, outcome) = ask_outcome(&env.server, &env.bob_web, &key).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        outcome,
        json!({"outcome": "done", "namespace_id": ns_id, "key": key, "state": "accepted"})
    );
    let replay = post_with_key(&env.server, &env.bob_web, &path, Some(&key), Some(&body)).await?;
    assert_eq!(replay.status(), StatusCode::OK);
    let replay_hold = done_result(replay.json().await?)["hold"]["id"]
        .as_str()
        .context("replay hold id")?
        .to_owned();
    assert_eq!(replay_hold, first_hold);
    Ok(())
}

#[tokio::test]
async fn outcome_before_call_closes_key() -> Result<()> {
    let env = held_env("Close first?").await?;
    let current = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    let hold_id = current["hold"]["id"].as_str().context("hold id")?;
    let key = Uuid::now_v7().to_string();
    let ns_id = team_namespace_id(&env.server, &env.bob_web).await?;
    let (status, outcome) = ask_outcome(&env.server, &env.bob_web, &key).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        outcome,
        json!({"outcome": "done", "namespace_id": ns_id, "key": key, "state": "not_received"})
    );
    let path = format!(
        "{}/requests/{}/answer",
        namespace_space_path(&env.slug),
        env.id
    );
    let body = json!({"text": "Late", "held": hold_id});
    let late = post_with_key(&env.server, &env.bob_web, &path, Some(&key), Some(&body)).await?;
    assert_eq!(late.status(), StatusCode::CONFLICT);
    let problem: Value = late.json().await?;
    assert_eq!(problem["code"], "idempotency.not_recorded");
    let after = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    assert_eq!(after["state"], "open");
    Ok(())
}

#[tokio::test]
async fn outcome_after_refused_call_returns_refused() -> Result<()> {
    let env = held_env("Refused?").await?;
    let key = Uuid::now_v7().to_string();
    let path = format!(
        "{}/requests/{}/answer",
        namespace_space_path(&env.slug),
        env.id
    );
    let body = json!({"text": "Stale answer"});
    let first = post_with_key(&env.server, &env.bob_web, &path, Some(&key), Some(&body)).await?;
    assert_eq!(first.status(), StatusCode::CONFLICT);
    let problem: Value = first.json().await?;
    assert_eq!(problem["code"], "request.held_changed");
    let ns_id = team_namespace_id(&env.server, &env.bob_web).await?;
    let (status, outcome) = ask_outcome(&env.server, &env.bob_web, &key).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        outcome,
        json!({"outcome": "done", "namespace_id": ns_id, "key": key, "state": "refused"})
    );
    let resend = post_with_key(&env.server, &env.bob_web, &path, Some(&key), Some(&body)).await?;
    assert_eq!(resend.status(), StatusCode::CONFLICT);
    let problem: Value = resend.json().await?;
    assert_eq!(problem["code"], "idempotency.not_recorded");
    Ok(())
}

#[tokio::test]
async fn outcome_of_other_person_key_returns_not_received() -> Result<()> {
    let env = held_env("Private key?").await?;
    let current = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    let hold_id = current["hold"]["id"].as_str().context("hold id")?;
    let key = Uuid::now_v7().to_string();
    let path = format!(
        "{}/requests/{}/answer",
        namespace_space_path(&env.slug),
        env.id
    );
    let body = json!({"text": "Mine", "held": hold_id});
    let res = post_with_key(&env.server, &env.bob_web, &path, Some(&key), Some(&body)).await?;
    assert_eq!(res.status(), StatusCode::OK);
    let (other_status, other_outcome) = ask_outcome(&env.server, &env.dana, &key).await?;
    assert_eq!(other_status, StatusCode::OK);
    assert_eq!(other_outcome["state"], "not_received");
    let (owner_status, owner_outcome) = ask_outcome(&env.server, &env.bob_web, &key).await?;
    assert_eq!(owner_status, StatusCode::OK);
    assert_eq!(owner_outcome["state"], "accepted");
    Ok(())
}

#[tokio::test]
async fn refused_undo_by_other_person_leaves_held_pick() -> Result<()> {
    let env = held_env("Hands off?").await?;
    let dana_web = create_password_session_for(&env.server, TEST_USERNAME, DEVICE_A).await;
    let before = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    let hold_id = before["hold"]["id"].as_str().context("hold id")?;
    let path = format!(
        "{}/requests/{}/answer",
        namespace_space_path(&env.slug),
        env.id
    );
    let key = Uuid::now_v7().to_string();
    let res = post_with_key(
        &env.server,
        &dana_web,
        &path,
        Some(&key),
        Some(&json!({"undo": true})),
    )
    .await?;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let problem: Value = res.json().await?;
    assert_eq!(problem["code"], "request.not_decider");
    let (status, outcome) = ask_outcome(&env.server, &dana_web, &key).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(outcome["state"], "refused");
    let after = read_request(&env.server, &env.bob_web, &env.slug, &env.id).await?;
    assert_eq!(after["hold"]["state"], "held");
    assert_eq!(after["hold"]["id"], hold_id);
    Ok(())
}
