use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, ensure};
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
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::reference_host::{
    DEVICE, body, caller_token, foreign_person, namespace, start, start_with_fresh_sign_in,
    start_with_provider, start_with_sign_up,
};

const EXPECTED_HOST_ROUTES: &[&str] = &[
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
    let (server, sign) = start_with_fresh_sign_in(config).await?;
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
    body(
        server
            .request(Method::DELETE, &path, Some(&owner.browser))
            .send()
            .await?,
        StatusCode::OK,
    )
    .await?;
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
    Ok(())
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
    let task_key = result_before_freezing(server, owner, org, &space_path, &space).await?;
    let before = read(server, &space_path, &owner.browser).await?;
    let prompt = read(
        server,
        &format!("{space_path}/join-prompt?tool=chatgpt"),
        &owner.browser,
    )
    .await?;
    let connect = text(&prompt, "connect_step")?;
    ensure!(
        connect.contains("chatgpt connects from its vendor's network."),
        "{prompt}"
    );
    ensure!(connect.contains("public HTTPS"), "{prompt}");

    let response = server
        .request(Method::PATCH, &space_path, Some(&owner.browser))
        .json(&json!({"about":"Changed"}))
        .send()
        .await?;
    problem(response, StatusCode::FORBIDDEN, "ref.space_frozen").await?;
    assert_eq!(read(server, &space_path, &owner.browser).await?, before);
    let agent = caller_token(server, owner, org, AuthKind::AgentSignIn).await?;
    call_isolation_tool(server, org, &agent, "list_spaces", json!({})).await?;
    for record in [
        format!("tasks/{task_key}"),
        format!("knowledge/{entry_key}"),
    ] {
        let response = server
            .request(
                Method::POST,
                &format!("{space_path}/{record}/comments"),
                Some(&owner.browser),
            )
            .json(&json!({"body":"Review the handoff."}))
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
) -> Result<String> {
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
    Ok(key)
}
