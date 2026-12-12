use axum::response::Response;
use futures_util::future::BoxFuture;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallTarget, Caller, CallerPolicy, NewSpace, PageOptions,
    SpaceJoinPrompt, SpaceRole, WaitingRequestFilters, WriteOperation, create_space_as_owner,
    get_space_join_prompt, list_waiting_requests, read_person_request_by_id, read_space,
    rotate_space_join_code,
};
use serde_json::{Value, json};

use super::helpers::{
    AuthHarness, auth_request, cli_sign_in, create_browser_session, past_org_id,
    register_and_authorize, response_json, token, with_database,
};
use super::tokens::{exchange_code_response, token_caller};

#[tokio::test]
async fn named_agents_join_through_confirmed_connections_and_keep_history() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Team".into(), "Named work".into(), None)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first = connection(&auth, token(&person)?, "Workbench").await?;
        let zero = start(&auth, token(&first)?, "").await?;
        assert!(zero.get("agent").is_none());
        assert!(
            zero["next_step"]
                .as_str()
                .context("zero-agent next step")?
                .contains("join_space")
        );
        let joined = join(
            &auth,
            token(&first)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::OK,
        )
        .await?;
        assert_eq!(joined["join"], "joined");
        let alpha = joined["agent"]["id"].as_str().context("alpha ID")?;
        let again = join(
            &auth,
            token(&first)?,
            (&prompt.space.id, &prompt.join_code),
            "alpha",
            StatusCode::OK,
        )
        .await?;
        assert_eq!(again["agent"]["id"], alpha);
        let second = connection(&auth, token(&person)?, "Workbench").await?;
        assert_collision_and_confirmation(&auth, (&person, &browser), (&second, &prompt), alpha)
            .await?;
        assert_multiple_agents(&auth, (&person, &browser), (&first, &prompt), alpha).await?;
        assert_connection_controls(&auth, &person, (&first, &second), alpha).await?;
        vendor_continuations(&auth, (&person, &browser), &prompt).await?;
        Ok(())
    })
    .await
}

async fn connection(auth: &lorebay_auth::AuthState, bearer: &str, tool: &str) -> Result<Value> {
    let (client, code) = register_and_authorize(auth, bearer, tool).await?;
    response_json(
        exchange_code_response(auth, &client, &code).await?,
        StatusCode::OK,
    )
    .await
}

async fn join(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    target: (&str, &str),
    name: &str,
    status: StatusCode,
) -> Result<Value> {
    let (space, code) = target;
    response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/spaces/{space}/join"),
            json!({"name":name,"code":code}),
            Some(bearer),
        )
        .await?,
        status,
    )
    .await
}

async fn start(auth: &lorebay_auth::AuthState, bearer: &str, agent_path: &str) -> Result<Value> {
    response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a{agent_path}/session-start"),
            Value::Null,
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

async fn confirm(
    auth: &lorebay_auth::AuthState,
    browser: &str,
    waiting: &Value,
    decision: &str,
) -> Result<Value> {
    let link = waiting["short_link"]
        .as_str()
        .context("consent short link")?;
    let token = link.rsplit('/').next().context("consent token")?;
    let resolved = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/links/{token}"),
            Value::Null,
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(resolved["kind"], "consent_hand_off");
    assert_eq!(resolved.as_object().context("resolved link")?.len(), 2);
    let request = resolved["request"].as_str().context("consent request")?;
    let details = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/me/sign-in-requests/{request}"),
            Value::Null,
            Some(browser),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert!(matches!(
        details["kind"].as_str(),
        Some("second_agent" | "second_sign_in")
    ));
    let answer = response_json(auth_request(auth, Method::POST, "/namespaces/org-a/sign-ins", json!({"request":request,"decision":decision,"agent":details["agent"]["id"],"name":details["name"],"posts":false}), Some(browser)).await?, StatusCode::OK).await?;
    assert!(answer.get("redirect").is_none());
    response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/links/{token}"),
            Value::Null,
            Some(browser),
        )
        .await?,
        StatusCode::NOT_FOUND,
    )
    .await?;
    Ok(answer)
}

#[expect(
    clippy::too_many_lines,
    reason = "one collision, ownership and consent continuation"
)]
async fn assert_collision_and_confirmation(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    (second, prompt): (&Value, &SpaceJoinPrompt),
    alpha: &str,
) -> Result<()> {
    let refused = join(
        auth,
        token(second)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(refused["code"], "agent.name_taken");
    let waiting = join(
        auth,
        token(second)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::ACCEPTED,
    )
    .await?;
    assert_eq!(waiting["join"], "waiting");
    assert!(
        start(auth, token(second)?, "")
            .await?
            .get("agent")
            .is_none()
    );
    let bob = cli_sign_in(auth, "bob").await?;
    let token = waiting["short_link"]
        .as_str()
        .context("short link")?
        .rsplit('/')
        .next()
        .context("token")?;
    response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/links/{token}"),
            Value::Null,
            Some(super::helpers::token(&bob)?),
        )
        .await?,
        StatusCode::NOT_FOUND,
    )
    .await?;
    confirm(auth, super::helpers::token(browser)?, &waiting, "connect").await?;
    assert_eq!(
        start(auth, super::helpers::token(second)?, "").await?["agent"]["id"],
        alpha
    );
    let list = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/org-a/agents",
            Value::Null,
            Some(super::helpers::token(person)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(list["items"].as_array().context("agent list")?.len(), 1);
    Ok(())
}

async fn assert_multiple_agents(
    auth: &lorebay_auth::AuthState,
    (_person, browser): (&Value, &Value),
    (first, prompt): (&Value, &SpaceJoinPrompt),
    alpha: &str,
) -> Result<()> {
    let waiting = join(
        auth,
        token(first)?,
        (&prompt.space.id, &prompt.join_code),
        "Beta",
        StatusCode::ACCEPTED,
    )
    .await?;
    confirm(auth, token(browser)?, &waiting, "cancel").await?;
    let waiting = join(
        auth,
        token(first)?,
        (&prompt.space.id, &prompt.join_code),
        "Beta",
        StatusCode::ACCEPTED,
    )
    .await?;
    let answer = confirm(auth, token(browser)?, &waiting, "connect").await?;
    let beta = answer["join"]["agent"]["id"].as_str().context("beta ID")?;
    let unbound = start(auth, token(first)?, "").await?;
    assert_eq!(
        unbound["agents"]
            .as_array()
            .context("agent selection")?
            .len(),
        2
    );
    assert!(unbound.get("work").is_none());
    for id in [alpha, beta] {
        let selected = start(auth, token(first)?, &format!("/agents/{id}")).await?;
        assert_eq!(selected["agent"]["id"], id);
        assert_eq!(selected["binding"]["agent"], id);
        assert!(selected.get("work").is_some());
        for future in ["goals", "bearings", "rules", "map"] {
            assert!(selected.get(future).is_none());
        }
    }
    assert_eq!(start(auth, token(first)?, "").await?["agent"]["id"], beta);
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one preview, retained ending and sole connection scenario"
)]
async fn assert_connection_controls(
    auth: &lorebay_auth::AuthState,
    person: &Value,
    (first, second): (&Value, &Value),
    alpha: &str,
) -> Result<()> {
    let sid = super::helpers::token_sid(first)?;
    let path = format!("/namespaces/org-a/sign-ins/{sid}/disconnect");
    let preview = response_json(
        auth_request(auth, Method::POST, &path, json!({}), Some(token(person)?)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(preview["outcome"], "preview");
    assert_eq!(
        preview["agents"]
            .as_array()
            .context("carried agents")?
            .len(),
        2
    );
    assert!(start(auth, token(first)?, "").await?.get("agent").is_some());
    for _ in 0..2 {
        let ended = response_json(
            auth_request(
                auth,
                Method::POST,
                &path,
                json!({"confirm":true}),
                Some(token(person)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(ended["outcome"], "done");
    }
    response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/org-a/session-start",
            Value::Null,
            Some(token(first)?),
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(start(auth, token(second)?, "").await?["agent"]["id"], alpha);
    let history = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/agents/{alpha}"),
            Value::Null,
            Some(token(person)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(
        history["sign_ins"]
            .as_array()
            .context("retained connections")?
            .len(),
        2
    );
    let protected = format!(
        "/namespaces/org-a/sign-ins/{}/disconnect",
        super::helpers::token_sid(second)?
    );
    let refusal = response_json(
        auth_request(
            auth,
            Method::POST,
            &protected,
            json!({"confirm":true}),
            Some(token(person)?),
        )
        .await?,
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(refusal["code"], "agent_sign_in.only_one");
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one ordered all-required approval scenario"
)]
async fn space_join_waits_for_lead_and_host_without_granting_pending_access() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (mut auth, _) = harness
            .apply_org(org, "org-a", &["alice", "bob", "carol", "dana", "eve"])
            .await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let approver = token_caller(&auth, token(&bob)?, "org-a").await?;
        auth.library = harness
            .state_with_policy(Arc::new(JoinHold(approver.person_id.clone(), None)))?
            .library;
        create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Team".into(), "Approvals".into(), None)?
                .agent_joining(true, SpaceRole::Viewer)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let tool = connection(&auth, token(&person)?, "Workbench").await?;
        let pending = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let alpha = pending["agent"]["id"].as_str().context("pending agent")?;
        let request = pending["admission"]["request"]
            .as_str()
            .context("join request")?;
        let starting = start(&auth, token(&tool)?, "").await?;
        assert_eq!(starting["status"], "pending");
        assert!(starting.get("work").is_none());
        let inbox = list_waiting_requests(
            &auth.library,
            &approver,
            PageOptions::new(None, None)?,
            WaitingRequestFilters::default(),
            None,
        )
        .await?;
        assert_eq!(inbox.items.len(), 1);
        assert_eq!(inbox.items[0].kind, "agent_join");
        assert_eq!(inbox.items[0].decisions, ["ok_agent", "decline_agent"]);
        let (read, _) = read_person_request_by_id(&auth.library, &approver, request).await?;
        assert_eq!(
            read.details
                .agent_join
                .context("join projection")?
                .waiting_on
                .len(),
            2
        );
        assert!(read_space(&auth.library, &approver, "team").await.is_err());
        let approved = decide(&auth, token(&person)?, alpha, &prompt.space.id, "ok").await?;
        assert_eq!(approved["state"], "pending");
        assert_eq!(approved["waiting_on"], json!([approver.person_id]));
        let approved = decide(&auth, token(&bob)?, alpha, &prompt.space.id, "ok").await?;
        assert_eq!(approved["state"], "active");
        let selected = start(&auth, token(&tool)?, "").await?;
        assert_eq!(selected["spaces"][0]["role"], "viewer");
        let again = decide(&auth, token(&bob)?, alpha, &prompt.space.id, "ok").await?;
        assert_eq!(again["state"], "active");
        approval_departures(&harness, &mut auth, (&person, &tool), &prompt).await?;
        Ok(())
    })
    .await
}

async fn decide(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    agent: &str,
    space: &str,
    decision: &str,
) -> Result<Value> {
    response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/agents/{agent}/{decision}"),
            json!({"space":space}),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

struct JoinHold(String, Option<String>);

impl CallerPolicy for JoinHold {
    fn permissions<'a>(
        &'a self,
        tx: &'a sea_orm::DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        _tx: &'a sea_orm::DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            Ok(
                if matches!(call.target, CallTarget::AgentJoin { space, .. } if self.1.as_deref().is_none_or(|target| target == space))
                {
                    Allowance::Hold(vec![self.0.clone()])
                } else {
                    Allowance::Allowed
                },
            )
        })
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one ordered expiry and rotation scenario"
)]
async fn consent_expiry_and_rotation_require_a_fresh_current_join() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Team".into(), "Rotation".into(), None)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let tool = connection(&auth, token(&person)?, "Workbench").await?;
        let first = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::OK,
        )
        .await?;
        let other = connection(&auth, token(&person)?, "Workbench").await?;
        join(
            &auth,
            token(&other)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::CONFLICT,
        )
        .await?;
        let waiting = join(
            &auth,
            token(&other)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let old_token = waiting["short_link"]
            .as_str()
            .context("link")?
            .rsplit('/')
            .next()
            .context("token")?;
        harness
            .clock
            .set(auth.clock.now() + Duration::from_secs(601));
        response_json(
            auth_request(
                &auth,
                Method::GET,
                &format!("/namespaces/org-a/links/{old_token}"),
                Value::Null,
                Some(token(&browser)?),
            )
            .await?,
            StatusCode::NOT_FOUND,
        )
        .await?;
        let waiting = join(
            &auth,
            token(&other)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        assert_ne!(
            waiting["short_link"],
            format!(
                "{}/c/{old_token}",
                auth.bases.web.as_str().trim_end_matches('/')
            )
        );
        confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        let rotated = rotate_space_join_code(&auth.library, &owner, "team").await?;
        let bad = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(bad["code"], "space.join_code_invalid");
        let repeat = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &rotated.join_code),
            "Alpha",
            StatusCode::OK,
        )
        .await?;
        assert_eq!(repeat["agent"]["id"], first["agent"]["id"]);
        Ok(())
    })
    .await
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one observed first join and last connection race"
)]
async fn concurrent_first_joins_and_last_connections_preserve_one_identity() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Team".into(), "Races".into(), None)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first = connection(&auth, token(&person)?, "Workbench").await?;
        let second = connection(&auth, token(&person)?, "Workbench").await?;
        let body = json!({"name":"Alpha","code":prompt.join_code});
        let path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
        let (a, b) = raced_posts(
            db,
            &auth,
            &person,
            [
                (&first, path.clone(), body.clone()),
                (&second, path.clone(), body),
            ],
        )
        .await?;
        let (winner, loser, accepted, refused) = if a.status() == StatusCode::OK {
            (&first, &second, a, b)
        } else {
            (&second, &first, b, a)
        };
        let named = response_json(accepted, StatusCode::OK).await?;
        assert_eq!(
            response_json(refused, StatusCode::CONFLICT).await?["code"],
            "agent.name_taken"
        );
        assert!(
            start(&auth, token(loser)?, "")
                .await?
                .get("agent")
                .is_none()
        );
        let waiting = join(
            &auth,
            token(loser)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        assert_eq!(
            start(&auth, token(loser)?, "").await?["agent"]["id"],
            named["agent"]["id"]
        );
        assert_last_two_race(db, &auth, &person, (winner, loser)).await?;
        Ok(())
    })
    .await
}

async fn raced_posts(
    db: &super::helpers::TestDatabase,
    auth: &lorebay_auth::AuthState,
    person: &Value,
    inputs: [(&Value, String, Value); 2],
) -> Result<(Response, Response)> {
    let [(first, path1, body1), (second, path2, body2)] = inputs;
    let (a, b) = (auth.clone(), auth.clone());
    let (t1, t2) = (token(first)?.to_owned(), token(second)?.to_owned());
    super::tokens::race_with_parent_lock(
        db,
        auth,
        ("account", super::helpers::token_sub(person)?),
        move || async move { auth_request(&a, Method::POST, &path1, body1, Some(&t1)).await },
        move || async move { auth_request(&b, Method::POST, &path2, body2, Some(&t2)).await },
    )
    .await
}

async fn assert_last_two_race(
    db: &super::helpers::TestDatabase,
    auth: &lorebay_auth::AuthState,
    person: &Value,
    (first, second): (&Value, &Value),
) -> Result<()> {
    let p1 = format!(
        "/namespaces/org-a/sign-ins/{}/disconnect",
        super::helpers::token_sid(first)?
    );
    let p2 = format!(
        "/namespaces/org-a/sign-ins/{}/disconnect",
        super::helpers::token_sid(second)?
    );
    let (a, b) = raced_posts(
        db,
        auth,
        person,
        [
            (person, p1, json!({"confirm":true})),
            (person, p2, json!({"confirm":true})),
        ],
    )
    .await?;
    let (ended, live, accepted, refused) = if a.status() == StatusCode::OK {
        (first, second, a, b)
    } else {
        (second, first, b, a)
    };
    response_json(accepted, StatusCode::OK).await?;
    assert_eq!(
        response_json(refused, StatusCode::CONFLICT).await?["code"],
        "agent_sign_in.only_one"
    );
    response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/org-a/session-start",
            Value::Null,
            Some(token(ended)?),
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(
        start(auth, token(live)?, "").await?["agent"]["name"],
        "Alpha"
    );
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one observed consent and disconnect race"
)]
async fn confirming_a_link_and_disconnecting_the_agent_cannot_restore_old_consent() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Team".into(), "Races".into(), None)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first = connection(&auth, token(&person)?, "Workbench").await?;
        let named = join(
            &auth,
            token(&first)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::OK,
        )
        .await?;
        let alpha = named["agent"]["id"].as_str().context("agent")?;
        let second = connection(&auth, token(&person)?, "Workbench").await?;
        join(
            &auth,
            token(&second)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::CONFLICT,
        )
        .await?;
        let waiting = join(
            &auth,
            token(&second)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let code = waiting["short_link"]
            .as_str()
            .context("link")?
            .rsplit('/')
            .next()
            .context("token")?;
        let link = response_json(
            auth_request(
                &auth,
                Method::GET,
                &format!("/namespaces/org-a/links/{code}"),
                Value::Null,
                Some(token(&browser)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let (disconnected, confirmation) = raced_posts(
            db,
            &auth,
            &person,
            [
                (
                    &person,
                    format!("/namespaces/org-a/agents/{alpha}/disconnect"),
                    json!({"confirm":true}),
                ),
                (
                    &browser,
                    "/namespaces/org-a/sign-ins".into(),
                    json!({"request":link["request"],"decision":"connect","posts":false}),
                ),
            ],
        )
        .await?;
        response_json(disconnected, StatusCode::OK).await?;
        assert!(matches!(
            confirmation.status(),
            StatusCode::OK | StatusCode::NOT_FOUND
        ));
        let status = confirmation.status();
        response_json(confirmation, status).await?;
        let result = auth_request(
            &auth,
            Method::GET,
            "/namespaces/org-a/session-start",
            Value::Null,
            Some(token(&second)?),
        )
        .await?;
        let status = result.status();
        assert!(matches!(status, StatusCode::OK | StatusCode::UNAUTHORIZED));
        let result = response_json(result, status).await?;
        if status == StatusCode::OK {
            assert!(result.get("agent").is_none());
        }
        let row = response_json(
            auth_request(
                &auth,
                Method::GET,
                &format!("/namespaces/org-a/agents/{alpha}"),
                Value::Null,
                Some(token(&person)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(row["state"], "disconnected");
        response_json(
            auth_request(
                &auth,
                Method::GET,
                &format!("/namespaces/org-a/links/{code}"),
                Value::Null,
                Some(token(&browser)?),
            )
            .await?,
            StatusCode::NOT_FOUND,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one configured lifecycle and renewed unused cycle"
)]
async fn unused_connections_return_to_use_and_end_once_after_a_later_cycle() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let mut person = cli_sign_in(&auth, "alice").await?;
        let (client, code) = register_and_authorize(&auth, token(&person)?, "Workbench").await?;
        let mut tool = response_json(
            exchange_code_response(&auth, &client, &code).await?,
            StatusCode::OK,
        )
        .await?;
        let sid = super::helpers::token_sid(&tool)?;
        let t0 = auth.clock.now();
        let initial = connection_history(&auth, &person, sid).await?;
        assert_eq!(initial["first_used_at"], Value::Null);
        harness.take_records();
        advance_person(
            &harness,
            &auth,
            &mut person,
            t0 + Duration::from_secs(45 * 86_400),
        )
        .await?;
        assert_eq!(super::tokens::run_cleanup(&auth).await?.agent_sign_ins, 0);
        assert_eq!(
            connection_history(&auth, &person, sid).await?["state"],
            "unused"
        );
        assert_unused_record(&harness, 1);
        super::tokens::run_cleanup(&auth).await?;
        assert_unused_record(&harness, 0);
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let first_use = auth.clock.now();
        tool = response_json(
            super::tokens::refresh_oauth_response(
                &auth,
                &client,
                tool["refresh_token"].as_str().context("refresh")?,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        let active = connection_history(&auth, &person, sid).await?;
        let expected = serde_json::to_value(lorebay_http::ApiTime(
            chrono::DateTime::<chrono::Utc>::from(first_use),
        ))?;
        assert_eq!(active["first_used_at"], expected);
        assert_eq!(active["last_used_at"], expected);
        assert_eq!(active["state"], "live");
        advance_person(
            &harness,
            &auth,
            &mut person,
            first_use + Duration::from_secs(45 * 86_400),
        )
        .await?;
        super::tokens::run_cleanup(&auth).await?;
        assert_unused_record(&harness, 1);
        advance_person(
            &harness,
            &auth,
            &mut person,
            first_use + Duration::from_secs(90 * 86_400),
        )
        .await?;
        assert_eq!(super::tokens::run_cleanup(&auth).await?.agent_sign_ins, 1);
        let ended = connection_history(&auth, &person, sid).await?;
        assert_eq!(ended["ending"]["reason"], "unused");
        assert_eq!(ended["ending"]["actor"], Value::Null);
        assert_eq!(super::tokens::run_cleanup(&auth).await?.agent_sign_ins, 0);
        assert_eq!(
            connection_history(&auth, &person, sid).await?["ending"],
            ended["ending"]
        );
        let refused = super::tokens::refresh_oauth_response(
            &auth,
            &client,
            tool["refresh_token"].as_str().context("refresh")?,
        )
        .await?;
        response_json(refused, StatusCode::BAD_REQUEST).await?;
        activity_cleanup_races(db, &harness, &auth, &person).await?;
        Ok(())
    })
    .await
}

async fn connection_history(
    auth: &lorebay_auth::AuthState,
    person: &Value,
    id: uuid::Uuid,
) -> Result<Value> {
    response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/sign-ins/{id}"),
            Value::Null,
            Some(token(person)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

fn assert_unused_record(harness: &AuthHarness, expected: usize) {
    assert_eq!(
        harness
            .take_records()
            .into_iter()
            .flatten()
            .filter(|row| row.operation == WriteOperation::MarkUnusedAgentSignIn)
            .count(),
        expected
    );
}

async fn advance_person(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    person: &mut Value,
    target: SystemTime,
) -> Result<()> {
    while auth.clock.now() < target {
        harness
            .clock
            .set((auth.clock.now() + Duration::from_secs(20 * 86_400)).min(target));
        *person = response_json(
            super::tokens::refresh_oauth_response(
                auth,
                "lorebay-cli",
                person["refresh_token"].as_str().context("CLI refresh")?,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "Host approval departure, other-space isolation and fresh policy evaluation"
)]
async fn approval_departures(
    harness: &AuthHarness,
    auth: &mut lorebay_auth::AuthState,
    (person, original): (&Value, &Value),
    team: &lorebay_core::SpaceJoinPrompt,
) -> Result<()> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    create_space_as_owner(
        &auth.library,
        &owner,
        NewSpace::new("Other".into(), "Unaffected work".into(), None)?,
    )
    .await?;
    let other = get_space_join_prompt(&auth.library, &owner, "other").await?;
    let bob = cli_sign_in(auth, "bob").await?;
    let bob_caller = token_caller(auth, token(&bob)?, "org-a").await?;
    auth.library = harness
        .state_with_policy(Arc::new(JoinHold(
            bob_caller.person_id,
            Some(team.space.id.clone()),
        )))?
        .library;
    let tool = connection(auth, token(person)?, "Another workbench").await?;
    let pending = join(
        auth,
        token(&tool)?,
        (&team.space.id, &team.join_code),
        "Delta",
        StatusCode::ACCEPTED,
    )
    .await?;
    let agent = pending["agent"]["id"].as_str().context("held agent")?;
    let request = pending["admission"]["request"]
        .as_str()
        .context("held request")?;
    join(
        auth,
        token(&tool)?,
        (&other.space.id, &other.join_code),
        "Delta",
        StatusCode::OK,
    )
    .await?;
    harness
        .apply_users(
            uuid::Uuid::parse_str(&owner.tenant_id)?,
            "org-a",
            &["alice", "carol", "dana", "eve"],
        )
        .await?;
    let (withdrawn, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
    assert_eq!(
        withdrawn.details.status,
        lorebay_core::PersonRequestStatus::Withdrawn
    );
    assert_eq!(withdrawn.details.cause.as_deref(), Some("person_removed"));
    assert!(withdrawn.decided_at.is_some());
    assert!(withdrawn.decided_by.is_none());
    let admission = withdrawn.details.agent_join.context("withdrawn join")?;
    assert_eq!(admission.state, "removed");
    assert!(admission.waiting_on.is_empty());
    let started = start(auth, token(&tool)?, "").await?;
    assert_eq!(started["agent"]["id"], agent);
    assert_eq!(
        started["spaces"]
            .as_array()
            .context("surviving spaces")?
            .len(),
        1
    );
    assert_eq!(started["spaces"][0]["id"], other.space.id);
    assert_eq!(
        start(auth, token(original)?, "").await?["spaces"][0]["id"],
        team.space.id
    );
    let carol = cli_sign_in(auth, "carol").await?;
    let carol_caller = token_caller(auth, token(&carol)?, "org-a").await?;
    auth.library = harness
        .state_with_policy(Arc::new(JoinHold(
            carol_caller.person_id.clone(),
            Some(team.space.id.clone()),
        )))?
        .library;
    let retried = join(
        auth,
        token(&tool)?,
        (&team.space.id, &team.join_code),
        "Delta",
        StatusCode::ACCEPTED,
    )
    .await?;
    assert_eq!(retried["agent"]["id"], agent);
    assert_ne!(retried["admission"]["request"], request);
    assert_eq!(
        decide(auth, token(&carol)?, agent, &team.space.id, "ok").await?["state"],
        "pending"
    );
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    response_json(
        auth_request(
            &accounts,
            Method::DELETE,
            &format!("/namespaces/org-a/people/{}", carol_caller.person_id),
            json!({}),
            Some(token(&carol)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let current = retried["admission"]["request"]
        .as_str()
        .context("new request")?;
    let (still_pending, _) = read_person_request_by_id(&auth.library, &owner, current).await?;
    assert_eq!(
        still_pending.details.status,
        lorebay_core::PersonRequestStatus::Pending
    );
    assert_eq!(
        decide(auth, token(person)?, agent, &team.space.id, "ok").await?["state"],
        "active"
    );
    pending_host_self_departure(harness, auth, person, team).await?;
    lead_approval_departure(harness, auth, person, team).await
}

async fn pending_host_self_departure(
    harness: &AuthHarness,
    auth: &mut lorebay_auth::AuthState,
    person: &Value,
    team: &lorebay_core::SpaceJoinPrompt,
) -> Result<()> {
    let dana = cli_sign_in(auth, "dana").await?;
    let caller = token_caller(auth, token(&dana)?, "org-a").await?;
    auth.library = harness
        .state_with_policy(Arc::new(JoinHold(
            caller.person_id.clone(),
            Some(team.space.id.clone()),
        )))?
        .library;
    let tool = connection(auth, token(person)?, "Self-departure tool").await?;
    let waiting = join(
        auth,
        token(&tool)?,
        (&team.space.id, &team.join_code),
        "Epsilon",
        StatusCode::ACCEPTED,
    )
    .await?;
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    response_json(
        auth_request(
            &accounts,
            Method::DELETE,
            &format!("/namespaces/org-a/people/{}", caller.person_id),
            json!({}),
            Some(token(&dana)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let (request, _) = read_person_request_by_id(
        &auth.library,
        &owner,
        waiting["admission"]["request"]
            .as_str()
            .context("request")?,
    )
    .await?;
    assert_eq!(
        request.details.status,
        lorebay_core::PersonRequestStatus::Withdrawn
    );
    assert_eq!(request.details.cause.as_deref(), Some("person_left"));
    assert_eq!(request.decided_by.as_deref(), Some("dana"));
    assert!(request.details.waits_on.is_none());
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "lead departure passes to the longest-serving Owner and merges their pending Host OK"
)]
async fn lead_approval_departure(
    harness: &AuthHarness,
    auth: &mut lorebay_auth::AuthState,
    person: &Value,
    team: &lorebay_core::SpaceJoinPrompt,
) -> Result<()> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let eve = cli_sign_in(auth, "eve").await?;
    let sponsor = token_caller(auth, token(&eve)?, "org-a").await?;
    lorebay_core::add_space_member(
        &auth.library,
        &owner,
        &team.space.id,
        "eve",
        SpaceRole::Contributor,
    )
    .await?;
    let host =
        super::helpers::person_id_in(harness, uuid::Uuid::parse_str(&owner.tenant_id)?, "dana")
            .await?;
    harness
        .apply_users(
            uuid::Uuid::parse_str(&owner.tenant_id)?,
            "org-a",
            &["alice", "dana", "eve"],
        )
        .await?;
    lorebay_core::add_space_member(
        &auth.library,
        &owner,
        &team.space.id,
        "dana",
        SpaceRole::Contributor,
    )
    .await?;
    lorebay_core::change_space_member_role(
        &auth.library,
        &owner,
        &team.space.id,
        "dana",
        SpaceRole::Owner,
    )
    .await?;
    auth.library = harness
        .state_with_policy(Arc::new(JoinHold(
            owner.person_id.clone(),
            Some(team.space.id.clone()),
        )))?
        .library;
    let tool = connection(auth, token(&eve)?, "Lead approval tool").await?;
    let pending = join(
        auth,
        token(&tool)?,
        (&team.space.id, &team.join_code),
        "Lead-checked agent",
        StatusCode::ACCEPTED,
    )
    .await?;
    let waiters = pending["admission"]["waiting_on"]
        .as_array()
        .context("lead and Host waiters")?;
    assert!(waiters.contains(&json!(host.to_string())));
    assert!(waiters.contains(&json!(owner.person_id)));
    lorebay_core::remove_space_member(&auth.library, &owner, &team.space.id, "dana").await?;
    let (passed, _) = read_person_request_by_id(
        &auth.library,
        &owner,
        pending["admission"]["request"]
            .as_str()
            .context("pending request")?,
    )
    .await?;
    assert_eq!(
        passed.details.status,
        lorebay_core::PersonRequestStatus::Pending
    );
    let join = passed.details.agent_join.context("pending join")?;
    assert_eq!(join.waiting_on.as_slice(), from_ref(&owner.person_id));
    assert_eq!(
        passed
            .details
            .assignments
            .last()
            .context("passing assignment")?
            .to
            .as_ref()
            .context("successor")?
            .id,
        owner.person_id
    );
    assert_eq!(
        passed
            .details
            .assignments
            .last()
            .context("passing assignment")?
            .cause,
        "member_removed"
    );
    assert_eq!(
        decide(
            auth,
            token(person)?,
            pending["agent"]["id"].as_str().context("agent")?,
            &team.space.id,
            "ok"
        )
        .await?["state"],
        "active"
    );
    assert!(sponsor.person_id != owner.person_id);
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "exact unknown names and known vendor consent share one join scenario"
)]
async fn vendor_continuations(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    prompt: &SpaceJoinPrompt,
) -> Result<()> {
    let different_case = connection(auth, token(person)?, "workbench").await?;
    let refused = join(
        auth,
        token(&different_case)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(refused["code"], "agent.name_other_vendor");
    let known = declared_connection(auth, token(person)?, "First tool", "claude-code").await?;
    let joined = join(
        auth,
        token(&known)?,
        (&prompt.space.id, &prompt.join_code),
        "Known agent",
        StatusCode::OK,
    )
    .await?;
    let unknown = connection(auth, token(person)?, "Claude").await?;
    let refused = join(
        auth,
        token(&unknown)?,
        (&prompt.space.id, &prompt.join_code),
        "Known agent",
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(refused["code"], "agent.name_other_vendor");
    let matching = declared_connection(auth, token(person)?, "Another tool", "claude-app").await?;
    let refused = join(
        auth,
        token(&matching)?,
        (&prompt.space.id, &prompt.join_code),
        "Known agent",
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(refused["code"], "agent.name_taken");
    let waiting = join(
        auth,
        token(&matching)?,
        (&prompt.space.id, &prompt.join_code),
        "Known agent",
        StatusCode::ACCEPTED,
    )
    .await?;
    assert!(
        start(auth, token(&matching)?, "")
            .await?
            .get("agent")
            .is_none()
    );
    confirm(auth, token(browser)?, &waiting, "connect").await?;
    assert_eq!(
        start(auth, token(&matching)?, "").await?["agent"]["id"],
        joined["agent"]["id"]
    );
    Ok(())
}

async fn declared_connection(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    name: &str,
    software: &str,
) -> Result<Value> {
    let (client, code) = super::helpers::register_and_authorize_with(
        auth,
        bearer,
        json!({
            "client_name":name, "software_id":software,
            "redirect_uris":[super::helpers::OAUTH_REDIRECT], "token_endpoint_auth_method":"none"
        }),
    )
    .await?;
    response_json(
        exchange_code_response(auth, &client, &code).await?,
        StatusCode::OK,
    )
    .await
}

#[expect(
    clippy::too_many_lines,
    reason = "activity and refresh each overlap cleanup, followed by terminal cleanup"
)]
async fn activity_cleanup_races(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    original: &lorebay_auth::AuthState,
    person: &Value,
) -> Result<()> {
    let mut auth = original.clone();
    auth.agent_timers = lorebay_auth::AgentSignInTimers {
        unused: Duration::from_secs(1),
        disconnect: Duration::from_secs(20),
    };
    let (client, code) = register_and_authorize(&auth, token(person)?, "Racing workbench").await?;
    let mut tool = response_json(
        exchange_code_response(&auth, &client, &code).await?,
        StatusCode::OK,
    )
    .await?;
    let sid = super::helpers::token_sid(&tool)?;
    for refresh in [false, true] {
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let at = auth.clock.now();
        let (activity, cleanup) = (auth.clone(), auth.clone());
        let credential = if refresh {
            tool["refresh_token"]
                .as_str()
                .context("refresh credential")?
        } else {
            token(&tool)?
        }
        .to_owned();
        let client_id = client.clone();
        let (accepted, cleaned) = super::tokens::race_with_parent_lock(
            db,
            &auth,
            ("account", super::helpers::token_sub(person)?),
            move || async move {
                if refresh {
                    super::tokens::refresh_oauth_response(&activity, &client_id, &credential).await
                } else {
                    auth_request(
                        &activity,
                        Method::GET,
                        "/namespaces/org-a/session-start",
                        Value::Null,
                        Some(&credential),
                    )
                    .await
                }
            },
            move || async move { super::tokens::run_cleanup(&cleanup).await },
        )
        .await?;
        assert_eq!(cleaned.agent_sign_ins, 0);
        let accepted = response_json(accepted, StatusCode::OK).await?;
        if refresh {
            tool = accepted;
        }
        let row = connection_history(&auth, person, sid).await?;
        assert_eq!(row["state"], "live");
        assert_eq!(
            row["last_used_at"],
            serde_json::to_value(lorebay_http::ApiTime(
                chrono::DateTime::<chrono::Utc>::from(at)
            ))?
        );
        super::tokens::run_cleanup(&auth).await?;
        assert_eq!(
            connection_history(&auth, person, sid).await?["state"],
            "live"
        );
    }
    harness
        .clock
        .set(auth.clock.now() + Duration::from_secs(20));
    let (cleanup, activity) = (auth.clone(), auth.clone());
    let bearer = token(&tool)?.to_owned();
    let (ended, refused) = super::tokens::race_with_parent_lock(
        db,
        &auth,
        ("account", super::helpers::token_sub(person)?),
        move || async move { super::tokens::run_cleanup(&cleanup).await },
        move || async move {
            auth_request(
                &activity,
                Method::GET,
                "/namespaces/org-a/session-start",
                Value::Null,
                Some(&bearer),
            )
            .await
        },
    )
    .await?;
    assert_eq!(ended.agent_sign_ins, 1);
    response_json(refused, StatusCode::UNAUTHORIZED).await?;
    let ending = connection_history(&auth, person, sid).await?["ending"].clone();
    assert_eq!(ending["reason"], "unused");
    super::tokens::run_cleanup(&auth).await?;
    response_json(
        super::tokens::refresh_oauth_response(
            &auth,
            &client,
            tool["refresh_token"].as_str().context("ended refresh")?,
        )
        .await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(
        connection_history(&auth, person, sid).await?["ending"],
        ending
    );
    Ok(())
}
