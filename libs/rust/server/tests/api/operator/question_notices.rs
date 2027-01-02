use std::net::SocketAddr;

use anyhow::{Context, Result, ensure};
use lorebay_auth::{NewOrg, create_org};
use lorebay_core::{ActorChannel, TenantDetails, TenantSlug};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use super::record::Test;
use super::session_caller;
use crate::auth_boundary::{CREDENTIAL_REDIRECT, mounted_body};
use crate::helpers::{
    PKCE_CHALLENGE, browser_session, exchange_oauth_code, join_space_agent, json_call,
    mcp_tool_call,
};
use crate::notifications::{agent_in_space, tool};

fn expected_sentence(key: &str) -> String {
    format!("{key}'s words were removed by the server's operator. Withdraw {key} and ask again.")
}

async fn mcp_call_raw(public: SocketAddr, token: &str, name: &str, arguments: Value) -> Value {
    let response = mcp_tool_call(public, token, name, arguments).await;
    mounted_body(&response, 200)["result"].clone()
}

fn readable_text(result: &Value) -> String {
    result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| block["text"].as_str())
        .filter(|text| serde_json::from_str::<Value>(text).is_err())
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_has_notice_once(result: &Value, sentence: &str) -> Result<()> {
    let structured = result["structuredContent"]["notice"]
        .as_str()
        .context("missing structuredContent.notice")?;
    ensure!(
        structured.matches(sentence).count() == 1,
        "expected structured notice to contain `{sentence}` once, got: {structured}"
    );
    let text = readable_text(result);
    ensure!(
        text.matches(sentence).count() == 1,
        "expected readable text to contain `{sentence}` once, got: {text}"
    );
    Ok(())
}

fn assert_no_notice(result: &Value, sentence: &str) -> Result<()> {
    let structured = result["structuredContent"]["notice"]
        .as_str()
        .unwrap_or_default();
    ensure!(
        !structured.contains(sentence),
        "unexpected structured notice `{sentence}` in: {structured}"
    );
    let text = readable_text(result);
    ensure!(
        !text.contains(sentence),
        "unexpected readable notice `{sentence}` in: {text}"
    );
    Ok(())
}

async fn ask_with_options(
    t: &Test,
    agent: &str,
    space: &str,
    question: &str,
) -> Result<(String, String, String)> {
    let asked = tool(
        t.public,
        agent,
        "ask_question",
        json!({
            "space_id": space,
            "question": question,
            "options": [{"label": "Staging"}, {"label": "Production"}],
        }),
    )
    .await?;
    let id = asked["id"].as_str().context("question id")?.to_owned();
    let key = asked["key"].as_str().context("question key")?.to_owned();
    let sentence = expected_sentence(&key);
    Ok((id, key, sentence))
}

async fn oauth_connection_with_posts(
    t: &Test,
    namespace: &str,
    person: &str,
    resource: &str,
    (name, posts): (&str, bool),
) -> Result<String> {
    let registered = json_call(
        t.public,
        ("POST", "/api/oauth/register"),
        "",
        json!({
            "client_name": name,
            "redirect_uris": [CREDENTIAL_REDIRECT],
            "token_endpoint_auth_method": "none",
            "posts": posts,
        }),
        201,
    )
    .await;
    let client = registered["client_id"]
        .as_str()
        .context("client_id")?
        .to_owned();
    let consent = json_call(
        t.internal,
        ("POST", &format!("/v1/namespaces/{namespace}/sign-ins")),
        person,
        json!({
            "request": {
                "client_id": client,
                "redirect_uri": CREDENTIAL_REDIRECT,
                "response_type": "code",
                "code_challenge": PKCE_CHALLENGE,
                "code_challenge_method": "S256",
                "resource": resource,
            },
            "decision": "connect",
            "posts": posts,
        }),
        201,
    )
    .await;
    let redirect = Url::parse(consent["redirect"].as_str().context("redirect")?)?;
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .context("auth code")?
        .1
        .into_owned();
    Ok(exchange_oauth_code(t.public, &client, &code).await)
}

async fn connect_second_sign_in(
    t: &Test,
    (space, join_code, resource, planner_id): (&str, &str, &str, &str),
    posts: bool,
) -> Result<String> {
    let token =
        oauth_connection_with_posts(t, "team", &t.alice, resource, ("Planner", posts)).await?;
    let waiting = join_space_agent(t.public, &token, space, ("Planner", join_code, 202)).await;
    let short_tok = waiting["short_link"]
        .as_str()
        .context("short_link")?
        .rsplit('/')
        .next()
        .context("short_tok")?;
    let link = t
        .api(
            ("GET", &format!("/v1/namespaces/team/links/{short_tok}")),
            Value::Null,
            200,
        )
        .await;
    let req_id = link["request"].as_str().context("hand_off request")?;
    t.api(
        ("POST", "/v1/namespaces/team/sign-ins"),
        json!({
            "request": req_id,
            "decision": "connect",
            "agent": planner_id,
            "name": "Planner",
            "posts": posts,
        }),
        201,
    )
    .await;
    Ok(token)
}

#[tokio::test]
async fn operator_erase_open_question_notifies_asking_agent_once() -> Result<()> {
    let t = Test::new(&["alice"], None).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    let (first_id, _, first_sentence) =
        ask_with_options(&t, &agent, &space, "Which environment?").await?;

    t.cli(&first_id, "prompt", Some(&first_id)).await?;

    let start = mcp_call_raw(t.public, &agent, "get_session_start", json!({})).await;
    ensure!(start["isError"] != true, "{start}");
    assert_has_notice_once(&start, &first_sentence)?;

    t.cli(&first_id, "options.1.label", Some(&first_id)).await?;
    for call in ["list_arrivals", "get_session_start"] {
        let reply = mcp_call_raw(t.public, &agent, call, json!({})).await;
        ensure!(reply["isError"] != true, "{call}: {reply}");
        assert_no_notice(&reply, &first_sentence)?;
    }

    let (second_id, second_key, second_sentence) =
        ask_with_options(&t, &agent, &space, "Which region?").await?;
    t.cli(&second_id, "options.1.label", Some(&second_id))
        .await?;
    t.cli(&second_id, "prompt", Some(&second_id)).await?;

    let arrivals = mcp_call_raw(t.public, &agent, "list_arrivals", json!({})).await;
    ensure!(arrivals["isError"] != true, "{arrivals}");
    assert_has_notice_once(&arrivals, &second_sentence)?;

    let again = mcp_call_raw(t.public, &agent, "list_arrivals", json!({})).await;
    ensure!(again["isError"] != true, "{again}");
    assert_no_notice(&again, &second_sentence)?;

    tool(
        t.public,
        &agent,
        "withdraw_request",
        json!({"request_id": second_id}),
    )
    .await?;
    let (replacement_id, replacement_key, _) =
        ask_with_options(&t, &agent, &space, "Which backup region?").await?;
    ensure!(replacement_id != second_id);
    ensure!(replacement_key != second_key);

    t.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_erase_closed_or_withdrawn_question_emits_no_notice() -> Result<()> {
    let t = Test::new(&["alice"], None).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;

    let (resolved_id, _, resolved_sentence) =
        ask_with_options(&t, &agent, &space, "Resolved first?").await?;
    t.api(
        (
            "POST",
            &format!("/v1/namespaces/team/spaces/team/requests/{resolved_id}/answer"),
        ),
        json!({"text": "Staging"}),
        200,
    )
    .await;

    let (withdrawn_id, _, withdrawn_sentence) =
        ask_with_options(&t, &agent, &space, "Withdrawn first?").await?;
    tool(
        t.public,
        &agent,
        "withdraw_request",
        json!({"request_id": withdrawn_id}),
    )
    .await?;

    for (id, sentence) in [
        (&resolved_id, &resolved_sentence),
        (&withdrawn_id, &withdrawn_sentence),
    ] {
        t.cli(id, "prompt", Some(id)).await?;
        let reply = mcp_call_raw(t.public, &agent, "get_session_start", json!({})).await;
        ensure!(reply["isError"] != true, "{reply}");
        assert_no_notice(&reply, sentence)?;
    }

    let (late_id, _, late_sentence) =
        ask_with_options(&t, &agent, &space, "Withdrawn before delivery?").await?;
    t.cli(&late_id, "prompt", Some(&late_id)).await?;
    let withdraw_reply = mcp_call_raw(
        t.public,
        &agent,
        "withdraw_request",
        json!({"request_id": late_id}),
    )
    .await;
    ensure!(withdraw_reply["isError"] != true, "{withdraw_reply}");
    assert_no_notice(&withdraw_reply, &late_sentence)?;

    let after = mcp_call_raw(t.public, &agent, "list_arrivals", json!({})).await;
    ensure!(after["isError"] != true, "{after}");
    assert_no_notice(&after, &late_sentence)?;

    t.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_erase_question_notifies_once_across_sessions_and_feed() -> Result<()> {
    let t = Test::new(&["alice"], None).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    let planner_start = mcp_call_raw(t.public, &agent, "get_session_start", json!({})).await;
    let planner_id = planner_start["structuredContent"]["agent"]["id"]
        .as_str()
        .context("planner id")?
        .to_owned();
    let (req_id, _, sentence) = ask_with_options(&t, &agent, &space, "Which lane?").await?;
    t.cli(&req_id, "prompt", Some(&req_id)).await?;

    let feed = json_call(
        t.public,
        ("GET", "/api/v1/namespaces/team/feed?space=team"),
        &agent,
        Value::Null,
        200,
    )
    .await;
    ensure!(
        feed["notice"].as_str() == Some(sentence.as_str()),
        "expected feed notice `{sentence}`, got: {feed}"
    );
    ensure!(
        feed.get("session_start").is_none() && feed.get("space_context").is_none(),
        "feed must not attach session/context delivery: {feed}"
    );

    let second_session = mcp_call_raw(
        t.public,
        &agent,
        "get_session_start",
        json!({"session_id": "second-session"}),
    )
    .await;
    ensure!(second_session["isError"] != true, "{second_session}");
    assert_no_notice(&second_session, &sentence)?;

    let prompt = t
        .api(
            (
                "GET",
                "/v1/namespaces/team/spaces/team/join-prompt?tool=other",
            ),
            Value::Null,
            200,
        )
        .await;
    let resource = prompt["mcp_address"].as_str().context("mcp_address")?;
    let join_code = prompt["join_code"].as_str().context("join_code")?;
    let fresh =
        connect_second_sign_in(&t, (&space, join_code, resource, &planner_id), false).await?;
    let fresh_arrivals = mcp_call_raw(
        t.public,
        &fresh,
        "list_arrivals",
        json!({"session_id": "fresh-session"}),
    )
    .await;
    ensure!(fresh_arrivals["isError"] != true, "{fresh_arrivals}");
    assert_no_notice(&fresh_arrivals, &sentence)?;

    t.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_erase_question_respects_concealed_sign_in_and_tenant_agent_scope() -> Result<()> {
    let t = Test::new(&["alice", "bob"], None).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    let (bob_agent, mcp_address, join_code) = join_bob_reviewer(&t, &space).await?;
    let (other_org_agent, _) = create_second_org_agent(&t).await?;

    let planner_start = mcp_call_raw(t.public, &agent, "get_session_start", json!({})).await;
    let planner_id = planner_start["structuredContent"]["agent"]["id"]
        .as_str()
        .context("planner id")?
        .to_owned();

    let (req_id, req_key, sentence) =
        ask_with_options(&t, &agent, &space, "Concealed check?").await?;
    t.cli(&req_id, "prompt", Some(&req_id)).await?;

    let shared =
        connect_second_sign_in(&t, (&space, &join_code, &mcp_address, &planner_id), true).await?;
    let shared_requests = mcp_call_raw(
        t.public,
        &shared,
        "list_requests",
        json!({"space_id": space}),
    )
    .await;
    ensure!(shared_requests["isError"] != true, "{shared_requests}");
    ensure!(
        shared_requests.to_string().contains("A request is waiting"),
        "expected generic waiting presentation for shared sign-in: {shared_requests}"
    );
    ensure!(
        !shared_requests.to_string().contains(&req_key),
        "shared sign-in leaked request key {req_key}: {shared_requests}"
    );
    assert_no_notice(&shared_requests, &sentence)?;

    let shared_arrivals = mcp_call_raw(t.public, &shared, "list_arrivals", json!({})).await;
    ensure!(shared_arrivals["isError"] != true, "{shared_arrivals}");
    assert_no_notice(&shared_arrivals, &sentence)?;
    ensure!(
        !shared_arrivals.to_string().contains(&req_key),
        "shared sign-in leaked request key {req_key}: {shared_arrivals}"
    );

    for other in [&bob_agent, &other_org_agent] {
        let reply = mcp_call_raw(t.public, other, "list_arrivals", json!({})).await;
        ensure!(reply["isError"] != true, "{reply}");
        assert_no_notice(&reply, &sentence)?;
    }

    let asker_arrivals = mcp_call_raw(t.public, &agent, "list_arrivals", json!({})).await;
    ensure!(asker_arrivals["isError"] != true, "{asker_arrivals}");
    assert_has_notice_once(&asker_arrivals, &sentence)?;

    let asker_again = mcp_call_raw(t.public, &agent, "list_arrivals", json!({})).await;
    ensure!(asker_again["isError"] != true, "{asker_again}");
    assert_no_notice(&asker_again, &sentence)?;

    t.close().await;
    Ok(())
}

async fn join_bob_reviewer(t: &Test, space: &str) -> Result<(String, String, String)> {
    t.api(
        ("POST", "/v1/namespaces/team/spaces/team/members"),
        json!({"person": "bob", "role": "contributor"}),
        201,
    )
    .await;
    let bob_cookie = browser_session(t.internal, "bob@example.com").await;
    let prompt = t
        .api(
            (
                "GET",
                "/v1/namespaces/team/spaces/team/join-prompt?tool=other",
            ),
            Value::Null,
            200,
        )
        .await;
    let mcp_address = prompt["mcp_address"]
        .as_str()
        .context("mcp_address")?
        .to_owned();
    let bob_agent =
        oauth_connection_with_posts(t, "team", &bob_cookie, &mcp_address, ("Reviewer", false))
            .await?;
    let join_code = prompt["join_code"]
        .as_str()
        .context("join_code")?
        .to_owned();
    join_space_agent(t.public, &bob_agent, space, ("Reviewer", &join_code, 200)).await;
    Ok((bob_agent, mcp_address, join_code))
}

async fn create_second_org_agent(t: &Test) -> Result<(String, String)> {
    let caller = session_caller(&t.auth, &t.alice, "team").await?;
    let account: Uuid = caller.account_id.context("alice account")?.parse()?;
    create_org(
        &t.auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Other org".into(),
                TenantSlug::try_from("other".to_owned())?,
            )?)
            .creator(account)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    json_call(
        t.internal,
        ("POST", "/v1/namespaces/other/spaces"),
        &t.alice,
        json!({"name": "Other"}),
        201,
    )
    .await;
    let prompt = json_call(
        t.internal,
        (
            "GET",
            "/v1/namespaces/other/spaces/other/join-prompt?tool=other",
        ),
        &t.alice,
        Value::Null,
        200,
    )
    .await;
    let agent = oauth_connection_with_posts(
        t,
        "other",
        &t.alice,
        prompt["mcp_address"].as_str().context("other mcp")?,
        ("OtherAgent", false),
    )
    .await?;
    let space = prompt["space"]["id"].as_str().context("other space")?;
    let code = prompt["join_code"].as_str().context("other code")?;
    json_call(
        t.public,
        (
            "POST",
            &format!("/api/v1/namespaces/other/spaces/{space}/join"),
        ),
        &agent,
        json!({"name": "OtherAgent", "code": code}),
        200,
    )
    .await;
    Ok((agent, space.to_owned()))
}

#[tokio::test]
async fn operator_erase_question_attaches_notice_to_eligible_http_refusal() -> Result<()> {
    let t = Test::new(&["alice"], None).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    let (req_id, _, sentence) =
        ask_with_options(&t, &agent, &space, "Refusal boundary check?").await?;
    t.cli(&req_id, "prompt", Some(&req_id)).await?;

    let missing_task = Uuid::now_v7();
    let problem = json_call(
        t.public,
        (
            "GET",
            &format!("/api/v1/namespaces/team/spaces/team/tasks/{missing_task}"),
        ),
        &agent,
        Value::Null,
        404,
    )
    .await;
    ensure!(problem["status"] == 404, "{problem}");
    ensure!(problem["code"] == "not_found.generic", "{problem}");
    let detail = problem["detail"].as_str().context("problem detail")?;
    ensure!(
        detail.contains(&sentence) && detail.contains("doesn't exist or you don't have access"),
        "expected refusal detail to keep original detail and recovery sentence, got: {detail}"
    );

    let after = mcp_call_raw(t.public, &agent, "list_arrivals", json!({})).await;
    ensure!(after["isError"] != true, "{after}");
    assert_no_notice(&after, &sentence)?;

    t.close().await;
    Ok(())
}
