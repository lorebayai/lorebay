use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, ensure};
use lorebay_auth::TenantDeletionError;
use lorebay_core::lock_tenant_for_deletion;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_testkit::two_tenants;
use lorebay_testkit::{
    AuthKind, NamespaceMode, OrgHandle, PersonHandle, RunningServer, TestConfig, TokenHandle,
};
use lorebay_testkit::{
    IsolationLedger as Ledger, call_isolation_tool, cross_org_isolation, isolation_text as text,
    run_host_cases as host_cases,
};
use lorebay_testkit::{assert_isolation_problem as problem, read_isolation_json as read};
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use self::confirmation::{SlugMismatch, confirmed_org};
use crate::helpers::reference_host::{
    DEVICE, body, foreign_person, namespace, start, start_with_fresh_sign_in, start_with_provider,
    start_with_sign_up,
};

#[path = "../../examples/reference_host/org_deletion/confirmation.rs"]
mod confirmation;

const EXPECTED_HOST_ROUTES: &[&str] = &[
    "DELETE /v1/ref/namespaces/{namespace}",
    "GET /v1/ref/namespaces/{namespace}/deletion-preview",
    "GET /v1/ref/namespaces/{namespace}/facts",
    "POST /v1/ref/orgs",
    "POST /v1/ref/orgs/{org}/people",
    "POST /v1/ref/vendor-keys",
];

lorebay_testkit::isolation_sweep!(start, assert_host_cases_complete);

fn assert_host_cases_complete(ledger: &Ledger) -> Result<()> {
    for key in EXPECTED_HOST_ROUTES {
        ensure!(ledger.contains(*key), "missing host route: {key}");
    }
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one sign-in sequence exercises first writes and replays under the same key"
)]
async fn operation_needing_a_fresh_sign_in_refuses_an_old_one() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::PersonalOnly);
    let (server, sign, _) = start_with_fresh_sign_in(config).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let subject = Uuid::now_v7();
    let original_sid = Uuid::now_v7();
    let old = sign((subject, original_sid), now - 3600)?;
    let register = |token: &TokenHandle| {
        server
            .request(Method::POST, "/v1/me/sessions", Some(token))
            .header("Lorebay-Device", DEVICE)
            .json(&json!({"method":"hosted"}))
            .send()
    };
    let write = |token: &TokenHandle, key: &str, label: &str| {
        server
            .request(Method::POST, "/v1/ref/vendor-keys", Some(token))
            .header("Idempotency-Key", key)
            .json(&json!({"label":label}))
            .send()
    };

    body(register(&old).await?, StatusCode::CREATED).await?;
    let key = Uuid::now_v7().to_string();
    let refusal = body(write(&old, &key, "Reports").await?, StatusCode::FORBIDDEN).await?;
    assert_eq!(refusal["code"], "session.fresh_sign_in_required");
    assert_eq!(refusal["exit_code"], 5);
    let renewed = sign((subject, original_sid), now)?;
    body(register(&renewed).await?, StatusCode::OK).await?;
    problem(
        write(&renewed, &key, "Reports").await?,
        StatusCode::FORBIDDEN,
        "session.fresh_sign_in_required",
    )
    .await?;

    let fresh = sign((subject, Uuid::now_v7()), now)?;
    body(register(&fresh).await?, StatusCode::CREATED).await?;
    let (first, repeat) = tokio::try_join!(
        write(&fresh, &key, "Reports"),
        write(&fresh, &key, "Reports"),
    )?;
    let first = body(first, StatusCode::OK).await?;
    assert_eq!(first["outcome"], "done");
    assert_eq!(body(repeat, StatusCode::OK).await?, first);
    problem(
        write(&fresh, &key, "Exports").await?,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await?;
    assert_eq!(
        body(write(&old, &key, "Reports").await?, StatusCode::OK).await?,
        first
    );

    body(
        server
            .request(Method::DELETE, "/v1/sign-in", Some(&fresh))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    let next_key = Uuid::now_v7().to_string();
    problem(
        write(&fresh, &next_key, "Reports").await?,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await?;
    let replacement = sign((subject, Uuid::now_v7()), now)?;
    body(register(&replacement).await?, StatusCode::CREATED).await?;
    let second = body(
        write(&replacement, &next_key, "Reports").await?,
        StatusCode::OK,
    )
    .await?;
    assert_ne!(text(&second, "id")?, text(&first, "id")?);
    server.finish().await
}

#[tokio::test]
async fn delete_org_repeat_answers_first_outcome_and_spares_new_org_at_address() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::PersonalOnly);
    let (server, sign, database_url) = start_with_fresh_sign_in(config).await?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let token = sign((Uuid::now_v7(), Uuid::now_v7()), now)?;
    let session = server
        .request(Method::POST, "/v1/me/sessions", Some(&token))
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"hosted"}));
    body(session.send().await?, StatusCode::CREATED).await?;

    let slug = "deletable-org";
    let path = format!("/v1/ref/namespaces/{slug}");
    let create = |slug: &str| {
        server
            .request(Method::POST, "/v1/ref/orgs", Some(&token))
            .json(&json!({"name":"Deletable org","slug":slug}))
            .send()
    };
    let original = body(create(slug).await?, StatusCode::CREATED).await?;
    read(&server, &format!("{path}/deletion-preview"), &token).await?;

    let key = Uuid::now_v7().to_string();
    let delete = |confirm: &str| {
        server
            .request(Method::DELETE, &path, Some(&token))
            .header("Idempotency-Key", &key)
            .json(&json!({"confirm_slug":confirm}))
            .send()
    };
    let first = body(delete(slug).await?, StatusCode::OK).await?;
    assert_eq!(first["outcome"], "done");
    assert_eq!(first["id"], original["tenant"]["id"]);
    assert_eq!(body(delete(slug).await?, StatusCode::OK).await?, first);
    let (status, reused) = (StatusCode::UNPROCESSABLE_ENTITY, "idempotency.key_reused");
    problem(delete("other").await?, status, reused).await?;

    let database = Database::connect(&DatabaseOptions::from_url(database_url.into())?).await?;
    let tx = database.begin_write().await?;
    let claim = Query::delete()
        .from_table(Alias::new("space_tenant_slug"))
        .and_where(Expr::col(Alias::new("slug")).eq(slug))
        .to_owned();
    assert_eq!(tx.execute(&claim).await?.rows_affected(), 1);
    database.commit_write(tx).await?;
    let replacement = body(create(slug).await?, StatusCode::CREATED).await?;
    problem(delete(slug).await?, status, reused).await?;
    read(&server, &format!("{path}/facts"), &token).await?;

    body(create("other-org").await?, StatusCode::CREATED).await?;
    let tx = database.begin_write().await?;
    let id = text(&replacement["tenant"], "id")?.to_owned();
    lock_tenant_for_deletion(&tx, &id).await?;
    for stale in ["old-org", "other-org"] {
        let error = confirmed_org(&tx, &id, stale).await.unwrap_err();
        assert!(
            matches!(error, TenantDeletionError::Unavailable(error) if error.is::<SlugMismatch>())
        );
    }
    assert_eq!(confirmed_org(&tx, &id, slug).await?.id, id);
    tx.rollback().await?;
    database.connection().clone().close().await?;
    server.finish().await
}

#[tokio::test]
async fn namespace_routes_answer_by_id_as_by_slug() -> Result<()> {
    let server = start(TestConfig::from_environment(NamespaceMode::OrgAndPersonal)).await?;
    let fixture = two_tenants(&server).await?;
    let org = fixture.org_a.as_ref().unwrap();
    let owner = &fixture.alice.browser;
    // A consumer writes the audit log after the commit; bob's addition is the fixture's last event.
    let log = format!("/v1/namespaces/{}/audit-events", org.slug);
    timeout(Duration::from_secs(5), async {
        while read(&server, &log, owner).await?["items"][0]["target"]["name"] != "bob" {
            sleep(Duration::from_millis(25)).await;
        }
        anyhow::Ok(())
    })
    .await??;
    // One route each of the auth, audit, notifications and Web API crates.
    for route in ["people", "audit-events", "inbox", "spaces"] {
        let by_slug = format!("/v1/namespaces/{}/{route}", org.slug);
        let by_id = format!("/v1/namespaces/{}/{route}", org.id);
        let answer = read(&server, &by_id, owner).await?;
        assert_eq!(answer, read(&server, &by_slug, owner).await?, "{route}");
    }
    // The live crate's route is a stream, so only its opening is compared.
    let changes = format!("/v1/namespaces/{}/changes", org.id);
    let opened = server.request(Method::GET, &changes, Some(owner)).send();
    assert_eq!(opened.await?.status(), StatusCode::OK);
    server.finish().await
}

#[tokio::test]
async fn isolation_sweep_many_orgs() -> Result<()> {
    let server = start(TestConfig::from_environment(NamespaceMode::OrgAndPersonal)).await?;
    let fixture = two_tenants(&server).await?;
    let org_a = fixture.org_a.as_ref().unwrap();
    let created = create_org(&server, &fixture.carol).await?;
    let org_b = namespace(&created["tenant"])?;
    let mut ledger =
        cross_org_isolation(&server, org_a, &fixture.alice, &org_b, &fixture.carol).await?;
    foreign_person(&server, &fixture.alice, org_a, &fixture.carol, &org_b).await?;
    foreign_person(&server, &fixture.carol, &org_b, &fixture.alice, org_a).await?;
    host_cases(&server, &fixture, &mut ledger).await?;
    assert_host_cases_complete(&ledger)?;
    server.finish().await
}

#[tokio::test]
async fn reference_host_serves_discovery_hosted_orgs_and_caller_policy() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::OrgAndPersonal);
    let ((a, provider), (b, owner_b, invited_b, provider_b)) = tokio::try_join!(
        start_with_provider(config.clone()),
        start_with_sign_up(config, None)
    )?;
    assert_fresh_password_sign_in(&a, &provider, "password-person")
        .await
        .context("fresh-start password sign-in before add-person")?;
    assert_fresh_password_sign_in(&b, &provider_b, "alice")
        .await
        .context("password sign-in after invite-only restart")?;
    assert_fresh_password_sign_in(&b, &provider_b, &invited_b.username)
        .await
        .context("default invite-only member signs in after restart")?;
    let (discovery_a, discovery_b) = tokio::try_join!(discovery(&a), discovery(&b))?;
    assert_ne!(discovery_a["bases"]["api"], discovery_b["bases"]["api"]);
    assert_eq!(discovery_b["capabilities"]["sign_up"], "invite_only");
    let org_b = b.host.org(&owner_b).await?;
    adds_independent_person(&b, &owner_b, &org_b, &provider_b)
        .await
        .context("admin add-person with default invite-only sign-up")?;
    let fixture = two_tenants(&a).await?;
    let org = fixture.org_a.as_ref().unwrap();
    let cli = a
        .host
        .mint_token(&fixture.alice, org, AuthKind::CliDevice)
        .await?;
    let duplicate = a
        .client
        .post(format!("{}/v1/ref/orgs", a.public_api))
        .bearer_auth(&cli.bearer)
        .json(&json!({"name":"Duplicate","slug":org.slug}))
        .send()
        .await?;
    problem(duplicate, StatusCode::CONFLICT, "tenant.slug_taken").await?;
    adds_independent_person(&a, &fixture.alice, org, &provider).await?;
    create_provider_account(&a, &provider, "held-person").await?;
    // An account made by the first try would sign in on the second without asking the policy.
    for _ in 0..2 {
        let refused = password_sign_in(&a, "held-person").await?;
        problem(refused, StatusCode::FORBIDDEN, "sign_up.not_allowed").await?;
    }
    assert_invitation_refused(&a, &cli, org, &provider, "held-invite").await?;
    let mut ledger = Ledger::new();
    host_cases(&a, &fixture, &mut ledger).await?;
    assert_host_cases_complete(&ledger)?;
    frozen_space(&a, &fixture.alice, org).await?;
    a.finish().await?;
    b.finish().await
}

#[tokio::test]
async fn reference_host_offers_org_join_prompt_and_tool() -> Result<()> {
    let config = TestConfig::from_environment(NamespaceMode::OrgAndPersonal);
    let (server, owner, _, _) = start_with_sign_up(config, None).await?;
    let org = server.host.org(&owner).await?;
    let published = discovery(&server).await?;
    assert_eq!(published["capabilities"]["org_join_prompt"], true);
    assert_eq!(published["capabilities"]["sign_up"], "invite_only");
    let prompt = read(
        &server,
        &format!("/v1/namespaces/{}/join-prompt?tool=codex", org.slug),
        &owner.browser,
    )
    .await?;
    let words = text(&prompt, "prompt")?;
    assert!(words.contains("Please join my organization"), "{words}");
    assert!(words.contains("join_org"), "{words}");
    assert!(words.contains(text(&published["bases"], "mcp")?), "{words}");
    assert_eq!(prompt["join_code"], Value::Null);
    assert!(!words.contains("code "), "{words}");
    let token = server
        .host
        .mint_token(&owner, &org, AuthKind::AgentSignIn)
        .await?;
    let listed = server
        .client
        .post(format!("{}/{}/{}", server.mcp, org.slug, org.id))
        .bearer_auth(&token.bearer)
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/list")
        .json(
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{
            "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientInfo":{"name":"host-contract", "version":"1"},
            "io.modelcontextprotocol/clientCapabilities":{}}}}),
        )
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    assert!(
        listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "join_org"),
        "{listed}"
    );
    let args = json!({"name":"Harbor"});
    let joined = call_isolation_tool(&server, &org, &token, "join_org", args).await?;
    assert_eq!(joined["join"], "joined");
    assert_eq!(joined["space"], Value::Null);
    server.finish().await
}

#[tokio::test]
async fn reference_host_closed_sign_up_refuses_new_and_restores_existing_accounts() -> Result<()> {
    let (server, owner, existing, provider) = start_with_sign_up(
        TestConfig::from_environment(NamespaceMode::OrgAndPersonal),
        Some("closed"),
    )
    .await?;
    assert_eq!(
        discovery(&server).await?["capabilities"]["sign_up"],
        "closed"
    );
    let org = server.host.org(&owner).await?;
    let cli = server
        .host
        .mint_token(&owner, &org, AuthKind::CliDevice)
        .await?;
    let before = assert_invitation_refused(&server, &cli, &org, &provider, "refused-new").await?;
    assert_closed_existing_membership(&server, &owner, &existing, &org, &provider).await?;
    assert_eq!(
        provider_accounts(&server, &provider).await?,
        before,
        "Closed-mode add/restore/refusal must not call the provider"
    );
    server.finish().await
}

async fn provider_accounts(server: &RunningServer, provider: &str) -> Result<Value> {
    let request = server
        .client
        .post(format!("{provider}/accounts/list"))
        .json(&json!({}));
    body(request.send().await?, StatusCode::OK).await
}

async fn assert_invitation_refused(
    server: &RunningServer,
    cli: &TokenHandle,
    org: &OrgHandle,
    provider: &str,
    username: &str,
) -> Result<Value> {
    let before = provider_accounts(server, provider).await?;
    let response = server
        .client
        .post(format!(
            "{}/v1/ref/orgs/{}/people",
            server.public_api, org.slug
        ))
        .bearer_auth(&cli.bearer)
        .json(&json!({"username":username,"name":"Refused"}))
        .send()
        .await?;
    problem(response, StatusCode::FORBIDDEN, "sign_up.not_allowed").await?;
    assert_eq!(provider_accounts(server, provider).await?, before);
    Ok(before)
}

async fn assert_closed_existing_membership(
    server: &RunningServer,
    owner: &PersonHandle,
    existing: &PersonHandle,
    org: &OrgHandle,
    provider: &str,
) -> Result<()> {
    let cli = server
        .host
        .mint_token(owner, org, AuthKind::CliDevice)
        .await?;
    let url = format!("{}/v1/ref/orgs/{}/people", server.public_api, org.slug);
    let added = body(
        server
            .client
            .post(&url)
            .bearer_auth(&cli.bearer)
            .json(&json!({"username":existing.username,"name":"Bob"}))
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    assert_duplicate_preserves_provider(
        server,
        &cli,
        &url,
        &json!({"username":existing.username,"name":"Changed"}),
        provider,
    )
    .await?;
    let path = format!(
        "/v1/namespaces/{}/people/{}",
        org.slug,
        text(&added["person"], "id")?
    );
    assert_empty_removal(server, owner, existing, org, &path).await?;
    let restored = body(
        server
            .client
            .post(&url)
            .bearer_auth(&cli.bearer)
            .json(&json!({"username":existing.username,"name":"Changed"}))
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    assert_eq!(restored["person"], added["person"]);
    let joined = read(
        server,
        &format!("/v1/namespaces/{}", org.slug),
        &existing.browser,
    )
    .await?;
    assert_eq!(joined["id"], org.id);
    assert_sponsored_removal(server, owner, existing, org, &path).await?;
    Ok(())
}

async fn assert_empty_removal(
    server: &RunningServer,
    owner: &PersonHandle,
    existing: &PersonHandle,
    org: &OrgHandle,
    path: &str,
) -> Result<()> {
    let bearer = Some(&owner.browser);
    let response = server.request(Method::DELETE, path, bearer).send().await?;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let preview = body(response, StatusCode::UNPROCESSABLE_ENTITY).await?;
    assert_eq!(preview["code"], "validation.failed");
    assert_eq!(preview["exit_code"], 2);
    assert_eq!(preview["errors"][0]["field"], "confirm");
    assert_eq!(preview["errors"][0]["code"], "required");
    let org_path = format!("/v1/namespaces/{}", org.slug);
    let joined = read(server, &org_path, &existing.browser).await?;
    assert_eq!(joined["id"], org.id);
    let name = text(&joined, "name")?;
    assert_eq!(
        preview["preview"],
        json!([format!(
            "Bob loses access to {name} now; their work stays as a former member's."
        )])
    );
    assert_confirmed_removal(server, owner, path).await?;
    let preview = body(
        server.request(Method::DELETE, path, bearer).send().await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(
        preview["preview"],
        json!([format!(
            "Bob was already removed from {name}; confirming changes nothing."
        )])
    );
    Ok(())
}

async fn check_private_removal_hold(
    server: &RunningServer,
    actor: &PersonHandle,
    org: &OrgHandle,
    (space, base, agent, sponsor): (&str, &str, &str, &str),
) -> Result<()> {
    let path = format!("{base}/agents/{agent}");
    let preview = || {
        server
            .request(Method::DELETE, &path, Some(&actor.browser))
            .json(&json!({"sponsor":sponsor,"confirm":false}))
    };
    let key = Uuid::now_v7().to_string();
    body(
        preview().header("Idempotency-Key", &key).send().await?,
        StatusCode::OK,
    )
    .await?;
    let scope = Some(Uuid::parse_str(space)?);
    server
        .host
        .set_space_hold(&org.id, scope, Some("review_required"))
        .await?;
    problem(
        preview().send().await?,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await?;
    let replay = body(
        preview().header("Idempotency-Key", key).send().await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(replay["space"]["hold"], Value::Null);
    server.host.set_space_hold(&org.id, scope, None).await
}

async fn assert_sponsored_removal(
    server: &RunningServer,
    owner: &PersonHandle,
    sponsor: &PersonHandle,
    org: &OrgHandle,
    path: &str,
) -> Result<()> {
    let (space, base) = removal_space(server, owner, org, "Shared work").await?;
    body(
        server
            .request(
                Method::POST,
                &format!("{base}/members"),
                Some(&owner.browser),
            )
            .json(&json!({"person":sponsor.username,"role":"contributor"}))
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    let (agent, agent_id) = removal_agent(server, sponsor, org, &base, "Field agent").await?;
    let (planner, _) = removal_agent(server, owner, org, &base, "Planner").await?;
    let (_, idle_id) = removal_agent(server, sponsor, org, &base, "Idle agent").await?;
    body(
        server
            .request(
                Method::DELETE,
                &format!("{base}/agents/{idle_id}"),
                Some(&sponsor.browser),
            )
            .json(&json!({"confirm":true}))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    let (working, returned, request) =
        removal_work(server, org, &space, (&agent, &planner), owner).await?;
    let (hidden, hidden_path) = removal_space(server, sponsor, org, "Private notebook").await?;
    let (hidden_agent, hidden_agent_id) =
        removal_agent(server, sponsor, org, &hidden_path, "Private agent").await?;
    call_isolation_tool(
        server,
        org,
        &hidden_agent,
        "start_task",
        json!({"space_id":hidden,"title":"Private draft"}),
    )
    .await?;
    check_private_removal_hold(
        server,
        owner,
        org,
        (&hidden, &hidden_path, &hidden_agent_id, &sponsor.username),
    )
    .await?;
    assert_sponsored_preview(server, owner, path, (&agent_id, &idle_id, &hidden_agent_id)).await?;
    let working_path = format!("{base}/tasks/{working}");
    assert_eq!(
        read(server, &working_path, &owner.browser).await?["state"],
        "waiting"
    );
    assert_confirmed_removal(server, owner, path).await?;
    assert_sponsored_work_ended(server, owner, &base, (&working_path, &returned, &request)).await
}

async fn assert_confirmed_removal(
    server: &RunningServer,
    owner: &PersonHandle,
    path: &str,
) -> Result<()> {
    let removed = body(
        server
            .request(Method::DELETE, path, Some(&owner.browser))
            .json(&json!({"confirm":true}))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(removed, json!({"outcome":"done"}));
    Ok(())
}

async fn assert_sponsored_work_ended(
    server: &RunningServer,
    owner: &PersonHandle,
    base: &str,
    (working_path, returned, request): (&str, &str, &str),
) -> Result<()> {
    assert_eq!(
        read(server, working_path, &owner.browser).await?["state"],
        "canceled"
    );
    assert_eq!(
        read(server, &format!("{base}/tasks/{returned}"), &owner.browser).await?["state"],
        "planned"
    );
    assert_eq!(
        read(
            server,
            &format!("{base}/requests/{request}"),
            &owner.browser
        )
        .await?["status"],
        "withdrawn"
    );
    Ok(())
}

async fn assert_sponsored_preview(
    server: &RunningServer,
    owner: &PersonHandle,
    path: &str,
    (agent_id, idle_id, hidden_agent_id): (&str, &str, &str),
) -> Result<()> {
    let bearer = Some(&owner.browser);
    let preview = body(
        server.request(Method::DELETE, path, bearer).send().await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(
        preview["preview"].as_array().context("removal preview")?[1..],
        [
            json!({"kind":"agent","agent_id":agent_id,"agent_name":"Field agent","tasks_canceled":1,"planned_tasks_returned":1,"requests_withdrawn":1,"goals_released":0}),
            json!({"kind":"agent","agent_id":idle_id,"agent_name":"Idle agent","tasks_canceled":0,"planned_tasks_returned":0,"requests_withdrawn":0,"goals_released":0}),
            json!({"kind":"agent","agent_id":hidden_agent_id,"agent_name":"Private agent","tasks_canceled":0,"planned_tasks_returned":0,"requests_withdrawn":0,"goals_released":0}),
            json!({"kind":"private_tasks","tasks_canceled":1,"planned_tasks_returned":0,"requests_withdrawn":0,"goals_released":0,"spaces":1}),
        ]
    );
    Ok(())
}

async fn removal_space(
    server: &RunningServer,
    owner: &PersonHandle,
    org: &OrgHandle,
    name: &str,
) -> Result<(String, String)> {
    let spaces = format!("/v1/namespaces/{}/spaces", org.slug);
    let result = body(
        server
            .request(Method::POST, &spaces, Some(&owner.browser))
            .json(&json!({"name":name}))
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok((
        text(&result, "id")?.to_owned(),
        format!("{spaces}/{}", text(&result, "slug")?),
    ))
}

async fn removal_agent(
    server: &RunningServer,
    person: &PersonHandle,
    org: &OrgHandle,
    space: &str,
    name: &str,
) -> Result<(TokenHandle, String)> {
    let prompt = read(
        server,
        &format!("{space}/join-prompt?tool=other"),
        &person.browser,
    )
    .await?;
    let agent = server
        .host
        .mint_token(person, org, AuthKind::AgentSignIn)
        .await?;
    let joined = call_isolation_tool(
        server,
        org,
        &agent,
        "join_space",
        json!({"name":name,"code":prompt["join_code"]}),
    )
    .await?;
    ensure!(joined["join"] == "joined", "{joined}");
    let id = text(&joined["agent"], "id")?.to_owned();
    Ok((agent, id))
}

async fn removal_work(
    server: &RunningServer,
    org: &OrgHandle,
    space: &str,
    (agent, planner): (&TokenHandle, &TokenHandle),
    owner: &PersonHandle,
) -> Result<(String, String, String)> {
    let working = call_isolation_tool(
        server,
        org,
        agent,
        "start_task",
        json!({"space_id":space,"title":"Draft summary"}),
    )
    .await?;
    let parent = call_isolation_tool(
        server,
        org,
        planner,
        "start_task",
        json!({"space_id":space,"title":"Review draft"}),
    )
    .await?;
    let planned = call_isolation_tool(
        server,
        org,
        planner,
        "create_task",
        json!({"space_id":space,"title":"Check references","parent":parent["task_id"]}),
    )
    .await?;
    call_isolation_tool(
        server,
        org,
        agent,
        "claim_task",
        json!({"task_id":planned["task_id"]}),
    )
    .await?;
    let people = read(
        server,
        &format!("/v1/namespaces/{}/people", org.slug),
        &owner.browser,
    )
    .await?;
    let person = people["items"]
        .as_array()
        .context("org people")?
        .iter()
        .find(|person| person["username"] == owner.username)
        .context("owner's org person")?;
    let owner_id = text(person, "id")?;
    let request = call_isolation_tool(server, org, agent, "ask_question", json!({"space_id":space,"to":owner_id,"question":"Is this ready?","task_id":working["task_id"],"wait":true})).await?;
    Ok((
        text(&working, "task_id")?.to_owned(),
        text(&planned, "task_id")?.to_owned(),
        text(&request, "id")?.to_owned(),
    ))
}

async fn assert_fresh_password_sign_in(
    server: &RunningServer,
    provider: &str,
    username: &str,
) -> Result<()> {
    create_provider_account(server, provider, username).await?;
    let session = body(
        password_sign_in(server, username).await?,
        StatusCode::CREATED,
    )
    .await?;
    let browser = TokenHandle::builder()
        .kind(AuthKind::BrowserSession)
        .bearer(text(&session, "access_token")?)
        .build();
    let profile = read(server, "/v1/me/profile", &browser).await?;
    assert_eq!(profile["username"], username);
    Ok(())
}

async fn create_provider_account(
    server: &RunningServer,
    provider: &str,
    username: &str,
) -> Result<()> {
    let request = server
        .client
        .post(format!("{provider}/accounts/create"))
        .json(
            &json!({"username":username,"email":format!("{username}@lorebay.example.com"),
            "password":"test-password"}),
        );
    body(request.send().await?, StatusCode::OK).await?;
    Ok(())
}

async fn password_sign_in(server: &RunningServer, username: &str) -> Result<Response> {
    Ok(server
        .request(Method::POST, "/v1/me/sessions", None)
        .header("Lorebay-Device", DEVICE)
        .json(&json!({"method":"password","login":username,"password":"test-password"}))
        .send()
        .await?)
}

async fn discovery(server: &RunningServer) -> Result<Value> {
    let result = body(
        server
            .client
            .get(format!("{}/v1/discovery", server.public_api))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(result["bases"]["api"], server.public_api);
    assert_eq!(result["bases"]["mcp"], server.mcp);
    assert_eq!(result["capabilities"]["many_orgs"], true);
    assert_eq!(result["capabilities"]["create_org"], true);
    assert_eq!(
        result["capabilities"]["flow_modes"]["session_token"],
        "hosted"
    );
    let api = text(&result["bases"], "api")?;
    body(
        server
            .client
            .get(format!("{api}/v1/discovery"))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(result)
}

async fn create_org(server: &RunningServer, owner: &PersonHandle) -> Result<Value> {
    let cli = server
        .host
        .mint_token(owner, &owner.personal, AuthKind::CliDevice)
        .await?;
    body(server.client.post(format!("{}/v1/ref/orgs",server.public_api)).bearer_auth(&cli.bearer)
        .json(&json!({"name":"Independent org","slug":format!("second-{}",Uuid::now_v7().simple())})).send().await?,StatusCode::CREATED).await
}

async fn adds_independent_person(
    server: &RunningServer,
    owner: &PersonHandle,
    org: &OrgHandle,
    provider: &str,
) -> Result<()> {
    let before = read(server, "/v1/me/profile", &owner.browser).await?;
    let people = read(
        server,
        &format!("/v1/namespaces/{}/people", org.slug),
        &owner.browser,
    )
    .await?;
    let owner_person = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == owner.username)
        .unwrap();
    let cli = server
        .host
        .mint_token(owner, org, AuthKind::CliDevice)
        .await?;
    let username = format!("dana-{}", Uuid::now_v7().simple());
    let input = json!({"username":username,"name":"Dana"});
    let url = format!("{}/v1/ref/orgs/{}/people", server.public_api, org.slug);
    let added = body(
        server
            .client
            .post(&url)
            .bearer_auth(&cli.bearer)
            .json(&input)
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    assert_ne!(added["person"]["id"], owner_person["id"]);
    let dana = server.host.make_person(&username, None).await?;
    let joined = read(
        server,
        &format!("/v1/namespaces/{}", org.slug),
        &dana.browser,
    )
    .await?;
    assert_eq!(joined["id"], org.id);
    assert_eq!(
        read(server, "/v1/me/profile", &owner.browser).await?,
        before
    );
    assert_duplicate_preserves_provider(server, &cli, &url, &input, provider).await?;
    assert_eq!(
        read(
            server,
            &format!("/v1/namespaces/{}", org.slug),
            &dana.browser
        )
        .await?,
        joined
    );
    Ok(())
}

async fn assert_duplicate_preserves_provider(
    server: &RunningServer,
    cli: &TokenHandle,
    url: &str,
    input: &Value,
    provider: &str,
) -> Result<()> {
    let before = provider_accounts(server, provider).await?;
    let duplicate = || {
        server
            .client
            .post(url)
            .bearer_auth(&cli.bearer)
            .json(input)
            .send()
    };
    let (a, b) = tokio::try_join!(duplicate(), duplicate())?;
    problem(a, StatusCode::CONFLICT, "ref.already_member").await?;
    problem(b, StatusCode::CONFLICT, "ref.already_member").await?;
    assert_eq!(
        provider_accounts(server, provider).await?,
        before,
        "duplicate add must not create another provider identity"
    );
    Ok(())
}

#[tokio::test]
async fn reference_host_accepts_its_widget_kind_only_in_its_sizes() -> Result<()> {
    let server = start(TestConfig::from_environment(NamespaceMode::OrgAndPersonal)).await?;
    let fixture = two_tenants(&server).await?;
    let org = fixture.org_a.as_ref().unwrap();
    let path = format!("/v1/namespaces/{}/home/layout", org.slug);
    let owner = &fixture.alice.browser;
    let create = server.request(Method::POST, &path, Some(owner)).send();
    body(create.await?, StatusCode::CREATED).await?;
    let add = |size: &str| {
        server
            .request(Method::PATCH, &path, Some(owner))
            .json(&json!({"add":{"kind":"ref.vendor_checks","size":size}}))
            .send()
    };

    body(add("s").await?, StatusCode::OK).await?;
    let refused = add("l").await?;

    problem(
        refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await?;
    server.finish().await
}

async fn frozen_space(server: &RunningServer, owner: &PersonHandle, org: &OrgHandle) -> Result<()> {
    let path = format!("/v1/namespaces/{}/spaces", org.slug);
    let space = body(
        server
            .request(Method::POST, &path, Some(&owner.browser))
            .json(&json!({"name":"Working vault"}))
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    let space_path = format!("{path}/{}", text(&space, "slug")?);
    let entry_key = knowledge_before_freezing(server, owner, &space_path).await?;
    let (task_key, agent) = result_before_freezing(server, owner, org, &space_path, &space).await?;
    let before = read(server, &space_path, &owner.browser).await?;
    let prompt = read(
        server,
        &format!("{space_path}/join-prompt?tool=claude-app"),
        &owner.browser,
    )
    .await?;
    let note = text(&prompt, "connect_note")?;
    ensure!(
        note.contains("Claude connects from its vendor's network."),
        "{prompt}"
    );
    ensure!(note.contains("public HTTPS"), "{prompt}");

    let response = server
        .request(Method::PATCH, &space_path, Some(&owner.browser))
        .json(&json!({"about":"Changed"}))
        .send()
        .await?;
    problem(response, StatusCode::FORBIDDEN, "ref.space_frozen").await?;
    assert_eq!(read(server, &space_path, &owner.browser).await?, before);
    call_isolation_tool(server, org, &agent, "list_spaces", json!({})).await?;
    let comment = json!({"body":"Review the handoff."});
    let pin = json!({"target":entry_key});
    for (token, suffix, input) in [
        (
            &owner.browser,
            format!("tasks/{task_key}/comments"),
            comment.clone(),
        ),
        (
            &owner.browser,
            format!("knowledge/{entry_key}/comments"),
            comment,
        ),
        (&owner.browser, "pins".to_owned(), pin.clone()),
        (&agent, "pins".to_owned(), pin),
    ] {
        let response = server
            .request(Method::POST, &format!("{space_path}/{suffix}"), Some(token))
            .json(&input)
            .send()
            .await?;
        problem(response, StatusCode::FORBIDDEN, "ref.space_frozen").await?;
    }

    Ok(())
}

async fn knowledge_before_freezing(
    server: &RunningServer,
    owner: &PersonHandle,
    space_path: &str,
) -> Result<String> {
    let entry = body(
        server
            .request(
                Method::POST,
                &format!("{space_path}/knowledge"),
                Some(&owner.browser),
            )
            .json(
                &json!({"path":"guide","summary":"A review guide","content":"Check each handoff."}),
            )
            .send()
            .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(text(&entry, "key")?.to_owned())
}

async fn result_before_freezing(
    server: &RunningServer,
    owner: &PersonHandle,
    org: &OrgHandle,
    path: &str,
    space: &Value,
) -> Result<(String, TokenHandle)> {
    let agent = server
        .host
        .mint_token(owner, org, AuthKind::AgentSignIn)
        .await?;
    let prompt = read(
        server,
        &format!("{path}/join-prompt?tool=other"),
        &owner.browser,
    )
    .await?;
    let joined = call_isolation_tool(
        server,
        org,
        &agent,
        "join_space",
        json!({"name":"Report agent","code":prompt["join_code"]}),
    )
    .await?;
    ensure!(joined["join"] == "joined", "{joined}");
    let task = call_isolation_tool(
        server,
        org,
        &agent,
        "start_task",
        json!({"space_id":space["id"],"title":"Review the report"}),
    )
    .await?;
    let key = text(&task, "key")?.to_owned();
    call_isolation_tool(
        server,
        org,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Report reviewed"}}),
    )
    .await?;
    body(
        server
            .request(Method::PATCH, path, Some(&owner.browser))
            .json(&json!({"name":"Frozen vault"}))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
    Ok((key, agent))
}
