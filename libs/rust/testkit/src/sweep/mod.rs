//! Shared HTTP/MCP isolation scenarios, instantiated in a host's API suite.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use reqwest::{Method, StatusCode};
use serde_json::Value;

use crate::two_tenants;
use crate::{AuthKind, PersonHandle, RunningServer};

use self::routes::{Target, namespace_routes, provision, provision_space, read};

mod mcp;
mod routes;

mod account;
mod extra;
mod writes;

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
    for case in &server.host_cases.routes {
        (case.run)(server, &fixture).await?;
        record(&mut ledger, &case.method, &case.path);
    }
    for case in &server.host_cases.tools {
        (case.run)(server, &fixture).await?;
        ledger.insert(format!("tool {}", case.name));
    }
    mcp::complete(server, &fixture.personal_a, &personal_a.agent, &ledger).await?;
    routes::openapi_complete(server, &ledger).await?;
    Ok(ledger)
}

async fn foreign_calls(
    server: &RunningServer,
    target: &Target,
    outsider: &PersonHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    namespace_routes(server, target, &outsider.browser, ledger).await?;
    let cli = server
        .host
        .mint_token(outsider, &outsider.personal, AuthKind::CliDevice)
        .await?;
    namespace_routes(server, target, &cli, ledger).await?;
    let agent = server
        .host
        .mint_token(outsider, &outsider.personal, AuthKind::AgentSignIn)
        .await?;
    namespace_routes(server, target, &agent, ledger).await?;
    let space = caller_space(server, outsider).await?;
    mcp::tools(
        server,
        target,
        (&outsider.personal, text(&space, "id")?),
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
    ($start:path) => {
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
            Ok(())
        }
    };
}

async fn caller_space(server: &RunningServer, person: &PersonHandle) -> Result<Value> {
    let path = format!("/v1/namespaces/{}/spaces", person.personal.slug);
    let page = read(server, &path, &person.browser).await?;
    if let Some(space) = page["items"].as_array().and_then(|items| items.first()) {
        return Ok(space.clone());
    }
    provision_space(server, person, &person.personal).await
}
