//! Shared HTTP/MCP isolation scenarios, instantiated in a host's API suite.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use reqwest::{Method, StatusCode};
use serde_json::Value;

use crate::{AuthKind, OrgHandle, PersonHandle, RunningServer, TwoTenants, two_tenants};

use self::routes::{Target, namespace_routes, provision, provision_space, read};

mod mcp;
mod routes;

mod account;
mod extra;
mod writes;

pub use mcp::tool as call_isolation_tool;
pub use routes::{problem as assert_isolation_problem, read as read_isolation_json};
pub use writes::*;

/// Only successful assertions enter this set; registrations are not executions.
pub type Ledger = BTreeSet<String>;

pub async fn run(server: &RunningServer) -> Result<Ledger> {
    let fixture = two_tenants(server).await?;
    let mut ledger = Ledger::new();
    let personal_a = provision(server, &fixture.alice, &fixture.personal_a).await?;
    let personal_b = provision(server, &fixture.bob, &fixture.personal_b).await?;
    foreign_calls(server, &personal_a, &fixture.bob, &mut ledger).await?;
    foreign_calls(server, &personal_b, &fixture.alice, &mut ledger).await?;
    if let Some(org) = &fixture.org_a {
        let target = provision(server, &fixture.alice, org).await?;
        account::shared_org(server, &fixture, &target).await?;
        foreign_calls(server, &target, &fixture.carol, &mut ledger).await?;
    }
    account::accounts(server, &fixture, &mut ledger).await?;
    extra::consent(server, &fixture, &mut ledger).await?;
    extra::metadata(server, &fixture.personal_a, &mut ledger).await?;
    let cli = server
        .host
        .mint_token(&fixture.bob, &fixture.personal_b, AuthKind::CliDevice)
        .await?;
    extra::previews(server, &personal_a, &cli, &mut ledger).await?;
    host_cases(server, &fixture, &mut ledger).await?;
    mcp::complete(server, &fixture.personal_a, &personal_a.agent, &ledger).await?;
    routes::openapi_complete(server, &ledger).await?;
    Ok(ledger)
}

/// Records host cases only after each driver's assertions have completed.
pub async fn host_cases(
    server: &RunningServer,
    fixture: &TwoTenants,
    ledger: &mut Ledger,
) -> Result<()> {
    for case in &server.host_cases.routes {
        (case.run)(server, fixture).await?;
        record(ledger, &case.method, &case.path);
    }
    for case in &server.host_cases.tools {
        (case.run)(server, fixture).await?;
        ledger.insert(format!("tool {}", case.name));
    }
    Ok(())
}

async fn foreign_calls(
    server: &RunningServer,
    target: &Target,
    outsider: &PersonHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    foreign_calls_from(server, target, outsider, &outsider.personal, ledger).await
}

/// Sweeps both directions with CLI and agent credentials bound to their own org.
pub async fn cross_org_isolation(
    server: &RunningServer,
    org_a: &OrgHandle,
    owner_a: &PersonHandle,
    org_b: &OrgHandle,
    owner_b: &PersonHandle,
) -> Result<Ledger> {
    let mut ledger = Ledger::new();
    let target_a = provision(server, owner_a, org_a).await?;
    let target_b = provision(server, owner_b, org_b).await?;
    foreign_calls_from(server, &target_a, owner_b, org_b, &mut ledger).await?;
    foreign_calls_from(server, &target_b, owner_a, org_a, &mut ledger).await?;
    Ok(ledger)
}

pub async fn foreign_calls_from(
    server: &RunningServer,
    target: &Target,
    outsider: &PersonHandle,
    outsider_org: &OrgHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let cli = server
        .host
        .mint_token(outsider, outsider_org, AuthKind::CliDevice)
        .await?;
    let own = routes::read(
        server,
        &format!("/v1/namespaces/{}", outsider_org.slug),
        &cli,
    )
    .await?;
    anyhow::ensure!(
        own["id"] == outsider_org.id,
        "CLI must access its bound namespace"
    );
    let agent = server
        .host
        .mint_token(outsider, outsider_org, AuthKind::AgentSignIn)
        .await?;
    mcp::tool(
        server,
        outsider_org,
        &agent,
        "list_spaces",
        serde_json::json!({}),
    )
    .await?;
    namespace_routes(server, target, &outsider.browser, ledger).await?;
    namespace_routes(server, target, &cli, ledger).await?;
    namespace_routes(server, target, &agent, ledger).await?;
    let space = caller_space(server, outsider, outsider_org).await?;
    mcp::tools(
        server,
        target,
        (outsider_org, text(&space, "id")?),
        &agent,
        ledger,
    )
    .await?;

    let response = server
        .client
        .post(format!("{}/{}", server.mcp, target.namespace.slug))
        .bearer_auth(&agent.bearer)
        .header("accept", "application/json, text/event-stream")
        .json(&serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"tools/list", "params":{}}))
        .send()
        .await?;
    routes::problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized").await?;
    record(ledger, Method::POST.as_str(), "/mcp/{namespace}");
    Ok(())
}

pub fn record(ledger: &mut Ledger, method: &str, path: &str) {
    ledger.insert(format!("{} {path}", method.to_ascii_uppercase()));
}

pub fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value[field]
        .as_str()
        .with_context(|| format!("missing {field}: {value}"))
}

/// Instantiates both isolation acceptance modes against the host's executable.
#[macro_export]
macro_rules! isolation_sweep {
    ($start:path $(, $assert:path)?) => {
        $crate::__isolation_write_cases! {
            AddCheckpoint => $crate::IsolationWriteDriver::Tool("add_checkpoint"),
            AddMember => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/members"),
            AddPerson => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/people"),
            ApprovePersonRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve"),
            ChangeKnowledgeEntry => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}"),
            ChangeMember => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/members/{member}"),
            ChangePerson => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/people/{person}"),
            ChangePersonGrants => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ChangeProfile => $crate::IsolationWriteDriver::Http("POST", "/v1/me/username/accept"),
            ChangeSpace => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}"),
            ChangeTask => $crate::IsolationWriteDriver::Tool("update_task"),
            ChangeTenant => $crate::IsolationWriteDriver::Http("POST", "/v1/me/username/accept"),
            ClaimTask => $crate::IsolationWriteDriver::Tool("claim_task"),
            CompleteAgentFile => $crate::IsolationWriteDriver::Case("complete_foreign_store"),
            CreateAccount => $crate::IsolationWriteDriver::Http("POST", "/v1/me/sessions"),
            CreateCliSignIn => $crate::IsolationWriteDriver::Http("POST", "/v1/me/device-requests/{user_code}"),
            CreateKnowledgeEntry => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge"),
            CreateSession => $crate::IsolationWriteDriver::Http("POST", "/v1/me/sessions"),
            CreateSetupLink => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            CreateSpace => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces"),
            CreateTask => $crate::IsolationWriteDriver::Tool("create_task"),
            CreateTenant => $crate::IsolationWriteDriver::Http("POST", "/v1/me/sessions"),
            DeleteAccount => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            DeleteAgentFile => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeleteCheckpoint => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeleteExpiredAuthorizationCodes => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteExpiredDeviceSignInRequests => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteExpiredSignIns => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteKnowledgeEntry => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}"),
            DeleteReplacedRefreshTokens => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteTask => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeleteTenant => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeleteUnusedClients => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            EndAbandonedStores => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            PassPersonRequest => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            RefuseAgentFile => $crate::IsolationWriteDriver::Case("refuse_foreign_store"),
            RegisterAgentFile => $crate::IsolationWriteDriver::Tool("upload_file"),
            RejectPersonRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline"),
            ReleaseTask => $crate::IsolationWriteDriver::Tool("release_task"),
            RemoveMember => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/members/{member}"),
            RemovePerson => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/people/{person}"),
            RevisePersonRequest => $crate::IsolationWriteDriver::Tool("revise_request"),
            RollBackKnowledgeEntry => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore"),
            StartTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks"),
            SubmitPersonRequest => $crate::IsolationWriteDriver::Tool("create_request"),
        }

        #[tokio::test]
        async fn isolation_sweep_org_and_user_namespace() -> ::anyhow::Result<()> {
            let mode = $crate::NamespaceMode::OrgAndPersonal;
            let server = $start($crate::TestConfig::from_environment(mode)).await?;
            let result = $crate::run_isolation_sweep(&server).await;
            server.finish().await?;
            let ledger = result?;
            write_operation_results(&ledger)?;
            $($assert(&ledger)?;)?
            Ok(())
        }

        #[tokio::test]
        async fn isolation_sweep_user_only() -> ::anyhow::Result<()> {
            let mode = $crate::NamespaceMode::PersonalOnly;
            let server = $start($crate::TestConfig::from_environment(mode)).await?;
            let result = $crate::run_isolation_sweep(&server).await;
            server.finish().await?;
            let ledger = result?;
            write_operation_results(&ledger)?;
            $($assert(&ledger)?;)?
            Ok(())
        }
    };
}

async fn caller_space(
    server: &RunningServer,
    person: &PersonHandle,
    namespace: &OrgHandle,
) -> Result<Value> {
    let path = format!("/v1/namespaces/{}/spaces", namespace.slug);
    let page = read(server, &path, &person.browser).await?;
    if let Some(space) = page["items"].as_array().and_then(|items| items.first()) {
        return Ok(space.clone());
    }
    provision_space(server, person, namespace).await
}
