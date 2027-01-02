//! Shared HTTP/MCP isolation scenarios, instantiated in a host's API suite.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::{Method, StatusCode};
use serde_json::Value;

use crate::{AuthKind, OrgHandle, PersonHandle, RunningServer, TwoTenants, two_tenants};

use self::routes::{Target, namespace_routes, provision};

mod mcp;
mod routes;
mod same_space;
mod same_space_mcp;

mod account;
mod archived;
mod extra;
mod held;
mod writes;

pub use archived::ArchivedWriteCase;
pub use mcp::tool as call_isolation_tool;
pub use routes::{problem as assert_isolation_problem, read as read_isolation_json};
pub use writes::*;

// The audit projection reads only the committed log prefix, which an open transaction anywhere on a
// shared Postgres server holds back, such as another scenario's `DROP DATABASE`.
const AUDIT_WAIT: Duration = Duration::from_secs(60);

/// Only successful assertions enter this set; registrations are not executions.
pub type Ledger = BTreeSet<String>;

pub async fn run(server: &RunningServer) -> Result<Ledger> {
    let fixture = two_tenants(server).await?;
    let mut ledger = Ledger::new();
    let personal_a = provision(server, &fixture.alice, &fixture.personal_a).await?;
    let personal_b = provision(server, &fixture.bob, &fixture.personal_b).await?;
    foreign_calls(server, &personal_a, &personal_b, &mut ledger).await?;
    foreign_calls(server, &personal_b, &personal_a, &mut ledger).await?;
    let org_target = if let Some(org) = &fixture.org_a {
        let target = provision(server, &fixture.alice, org).await?;
        account::shared_org(server, &fixture, &target).await?;
        let outsider = provision(server, &fixture.carol, &fixture.carol.personal).await?;
        foreign_calls(server, &target, &outsider, &mut ledger).await?;
        Some((org.clone(), target))
    } else {
        None
    };
    finish_sweep(
        server,
        &fixture,
        &personal_a,
        (org_target, None),
        &mut ledger,
    )
    .await?;
    Ok(ledger)
}

/// Runs the shared sweep using a caller-created second organization for cross-org isolation.
pub async fn run_with_peer_org(
    server: &RunningServer,
    fixture: &TwoTenants,
    org_b: &OrgHandle,
) -> Result<Ledger> {
    let mut ledger = Ledger::new();
    let personal_a = provision(server, &fixture.alice, &fixture.personal_a).await?;
    let personal_b = provision(server, &fixture.bob, &fixture.personal_b).await?;
    foreign_calls(server, &personal_a, &personal_b, &mut ledger).await?;
    let org_a = fixture.org_a.as_ref().context("missing org_a")?;
    let target_a = provision(server, &fixture.alice, org_a).await?;
    let target_b = provision(server, &fixture.carol, org_b).await?;
    account::shared_org(server, fixture, &target_a).await?;
    foreign_calls(server, &target_a, &target_b, &mut ledger).await?;
    let org_target = Some((org_a.clone(), target_a));
    finish_sweep(
        server,
        fixture,
        &personal_a,
        (org_target, Some(org_b)),
        &mut ledger,
    )
    .await?;
    Ok(ledger)
}

async fn finish_sweep(
    server: &RunningServer,
    fixture: &TwoTenants,
    personal_a: &Target,
    (org_target, peer_org): (Option<(OrgHandle, Target)>, Option<&OrgHandle>),
    ledger: &mut Ledger,
) -> Result<()> {
    account::accounts(server, fixture, peer_org, ledger).await?;
    extra::consent(server, fixture, ledger).await?;
    extra::hand_off(server, fixture, personal_a, ledger).await?;
    extra::metadata(server, &fixture.personal_a, ledger).await?;
    let cli = server
        .host
        .mint_token(&fixture.bob, &fixture.personal_b, AuthKind::CliDevice)
        .await?;
    extra::previews(server, personal_a, [&cli, &fixture.bob.browser], ledger).await?;
    host_cases(server, fixture, ledger).await?;
    mcp::complete(server, &fixture.personal_a, &personal_a.agent, ledger).await?;
    if let Some((org, target)) = &org_target {
        same_space::run(server, fixture, org, target, ledger).await?;
        archived::run(server, fixture, target, ledger).await?;
        for (tenant_wide, name, agent) in [
            (false, "Space under review", "space-review-agent"),
            (true, "Tenant under review", "tenant-review-agent"),
        ] {
            let held = routes::provision_named(server, &fixture.alice, org, (name, agent)).await?;
            held::run(server, fixture, &held, tenant_wide, ledger).await?;
        }
    }
    routes::openapi_complete(server, ledger).await?;
    Ok(())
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
    outsider: &Target,
    ledger: &mut Ledger,
) -> Result<()> {
    foreign_calls_from(server, target, outsider, ledger).await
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
    foreign_calls_from(server, &target_a, &target_b, &mut ledger).await?;
    foreign_calls_from(server, &target_b, &target_a, &mut ledger).await?;
    Ok(ledger)
}

pub async fn foreign_calls_from(
    server: &RunningServer,
    target: &Target,
    outsider: &Target,
    ledger: &mut Ledger,
) -> Result<()> {
    let cli = server
        .host
        .mint_token(&outsider.owner, &outsider.namespace, AuthKind::CliDevice)
        .await?;
    let own = routes::read(
        server,
        &format!("/v1/namespaces/{}", outsider.namespace.slug),
        &cli,
    )
    .await?;
    anyhow::ensure!(
        own["id"] == outsider.namespace.id,
        "CLI must access its bound namespace"
    );
    let agent = &outsider.agent;
    mcp::tool(
        server,
        &outsider.namespace,
        agent,
        "list_spaces",
        serde_json::json!({}),
    )
    .await?;
    namespace_routes(server, target, &outsider.owner.browser, ledger).await?;
    namespace_routes(server, target, &cli, ledger).await?;
    namespace_routes(server, target, agent, ledger).await?;
    foreign_renewal_calls(server, target, outsider, &agent.bearer).await?;
    mcp::tools(
        server,
        target,
        (&outsider.namespace, text(&outsider.space, "id")?),
        agent,
        ledger,
    )
    .await?;

    let response = server
        .client
        .post(format!(
            "{}/{}/{}",
            server.mcp, target.namespace.slug, target.namespace.id
        ))
        .bearer_auth(&agent.bearer)
        .header("accept", "application/json, text/event-stream")
        .json(&serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"tools/list", "params":{}}))
        .send()
        .await?;
    routes::problem(response, StatusCode::UNAUTHORIZED, "auth.unauthorized").await?;
    record(ledger, Method::POST.as_str(), "/mcp/{namespace}/{id}");
    Ok(())
}

async fn foreign_renewal_calls(
    server: &RunningServer,
    target: &Target,
    outsider: &Target,
    agent_bearer: &str,
) -> Result<()> {
    let renewal_mint: Value = server
        .client
        .post(format!(
            "{}/v1/namespaces/{}/sign-ins/current/renewal-token",
            server.public_api, outsider.namespace.slug
        ))
        .bearer_auth(agent_bearer)
        .json(&serde_json::json!({}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let outsider_renewal = text(&renewal_mint, "renewal_token")?;
    for base in [&server.internal, &server.public_api] {
        let foreign_renewal = server
            .client
            .post(format!(
                "{base}/v1/namespaces/{}/sign-ins/current/claim-renewals",
                target.namespace.slug
            ))
            .bearer_auth(outsider_renewal)
            .json(&serde_json::json!({
                "task_id": target.task["task_id"],
                "session_id": "sweep-foreign-session",
            }))
            .send()
            .await?;
        routes::problem(foreign_renewal, StatusCode::NOT_FOUND, "not_found.generic").await?;
    }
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
    ($start:path $(, $assert:path)? $(; $backend:path)?) => {
        $crate::__isolation_write_cases! {
            AcceptTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept"),
            AddAccountEvent => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            MakeGoalStanding => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing"),
            AddGoalPeriods => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ChangeGoal => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}"),
            ChangeGoalGates => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates"),
            DropGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop"),
            ApproveGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve"),
            DeclineGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline"),
            ProposeGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/propose"),
            ProposeGoalChange => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes"),
            ConfirmGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm"),
            BlockGoal => $crate::IsolationWriteDriver::Tool("block_goal"),
            AckGoal => $crate::IsolationWriteDriver::Tool("ack_goal"),
            AcceptGoal => $crate::IsolationWriteDriver::Tool("accept_goal"),
            OfferGoal => $crate::IsolationWriteDriver::Tool("offer_goal"),
            AnswerGoal => $crate::IsolationWriteDriver::Tool("answer_goal"),
            NotYetGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet"),
            AddFinding => $crate::IsolationWriteDriver::Tool("add_finding"),
            AddRound => $crate::IsolationWriteDriver::Tool("add_round"),
            AddGoalUpdate => $crate::IsolationWriteDriver::Tool("add_goal_update"),
            AddSpendReport => $crate::IsolationWriteDriver::Tool("add_spend_report"),
            RevisePlan => $crate::IsolationWriteDriver::Tool("revise_plan"),
            JoinGoal => $crate::IsolationWriteDriver::Tool("join_goal"),
            PursueGoal => $crate::IsolationWriteDriver::Tool("pursue_goal"),
            BindGoal => $crate::IsolationWriteDriver::Tool("bind_goal"),
            ReleaseGoal => $crate::IsolationWriteDriver::Tool("release_goal"),
            ReopenGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen"),
            ChangeGoalHealth => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            AddFileTexts => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            AddRenditions => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            SetGoal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals"),
            AddPin => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/pins"),
            MovePin => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move"),
            RemovePin => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}"),
            ChangeSpaceLayout => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/layout"),
            ChangeSpaceTemplate => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/template"),
            RestoreSpaceLayout => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/layout/restore"),
            HideSetupCard => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide"),
            DismissSetupCard => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide"),
            AddComment => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments"),
            AddExportContents => $crate::IsolationWriteDriver::Library("services/daemon/tests/api"),
            SuggestTask => $crate::IsolationWriteDriver::Tool("suggest_task"),
            SuggestGoal => $crate::IsolationWriteDriver::Tool("suggest_goal"),
            WithdrawSuggestion => $crate::IsolationWriteDriver::Tool("withdraw_suggestion"),
            ReadBackSuggestion => $crate::IsolationWriteDriver::Tool("read_back_suggestion"),
            CorrectSuggestion => $crate::IsolationWriteDriver::Tool("correct_suggestion"),
            AddressSuggestion => $crate::IsolationWriteDriver::Tool("address_suggestion"),
            DeclineSuggestion => $crate::IsolationWriteDriver::Tool("decline_suggestion"),
            AddCheckpoint => $crate::IsolationWriteDriver::Tool("add_checkpoint"),
            AddMember => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/members"),
            AddPerson => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/people"),
            AddRequestReminders => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ApprovePersonRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve"),
            ApprovePersonalContextProposal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve"),
            BindAgentSession => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            ChangeKnowledgeEntry => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}"),
            AttachKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/attach"),
            ChangeMember => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/members/{member}"),
            ChangeNotificationSettings => $crate::IsolationWriteDriver::Http("PATCH", "/v1/me/notification-settings"),
            ChangePassword => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            ChangePerson => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/people/{person}"),
            ChangePersonGrants => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ChangeSpaceHold => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ChangeSpaceRoleCap => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ChangeProfile => $crate::IsolationWriteDriver::Http("POST", "/v1/me/username/accept"),
            ChangeSpace => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}"),
            CancelTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel"),
            RemoveTaskBlocker => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/blockers/{blocker}"),
            ChangeAccountStop => $crate::IsolationWriteDriver::Library("services/daemon/tests/api"),
            ChangeAppearance => $crate::IsolationWriteDriver::Http("PATCH", "/v1/me/appearance"),
            ChangeLapsedClaims => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api/task_claims.rs"),
            ChangeQuietFlags => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api/task_claims.rs"),
            ChangeTask => $crate::IsolationWriteDriver::Tool("change_task"),
            ChangeTenant => $crate::IsolationWriteDriver::Http("POST", "/v1/me/username/accept"),
            ClaimTask => $crate::IsolationWriteDriver::Tool("claim_task"),
            CompleteAgentFile => $crate::IsolationWriteDriver::Case("complete_foreign_store"),
            RemoveFile => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}"),
            ReportFile => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/report"),
            RestoreFile => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/restore"),
            CreateAccount => $crate::IsolationWriteDriver::Http("POST", "/v1/me/sessions"),
            AddRun => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/agents/{agent}/runs"),
            CreateAgentSignIn => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            CreateCliSignIn => $crate::IsolationWriteDriver::Http("POST", "/v1/me/device-requests/{user_code}"),
            DeleteCliSignIn => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}"),
            CreateConfirmLink => $crate::IsolationWriteDriver::Http("POST", "/v1/me/setup-links/{link}/confirm-links"),
            CreateExport => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/exports"),
            CreateKnowledgeEntry => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge"),
            CreateSession => $crate::IsolationWriteDriver::Http("POST", "/v1/me/sessions"),
            CreateSetupLink => $crate::IsolationWriteDriver::Http("POST", "/v1/server/accounts/{account}/setup-links"),
            CreateSpace => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces"),
            CreateStepUp => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/step-ups"),
            CreateTask => $crate::IsolationWriteDriver::Tool("create_task"),
            CreateTenant => $crate::IsolationWriteDriver::Http("POST", "/v1/me/sessions"),
            CreateToken => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/tokens"),
            DeclineTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline"),
            DeclineAgent => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeclinePersonalContextProposal => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline"),
            DeleteAccount => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            DeleteComment => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}"),
            DeleteFile => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}"),
            DeleteExpiredAccountLinks => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            DeleteExpiredAuthorizationCodes => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteExpiredHandOffs => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteExpiredDeviceSignInRequests => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteExpiredSignIns => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DeleteKnowledgeEntry => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}"),
            DeleteReadyExports => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeletePersonalContext => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/personal-context"),
            DeleteReplacedRefreshTokens => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            ChangeSession => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            DeleteSession => $crate::IsolationWriteDriver::Http("DELETE", "/v1/me/sessions/{session}"),
            DeleteTask => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeleteTenant => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            DeleteUnusedClients => $crate::IsolationWriteDriver::Library("lorebay-server/tests/api"),
            DisconnectAgent => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            DisconnectSignIn => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            EraseKnowledge => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history"),
            RemoveComment => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text"),
            EditComment => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}"),
            EndAbandonedStores => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            FinishTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish"),
            JoinOrg => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            JoinSpace => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            JoinSpaceAsOwner => $crate::IsolationWriteDriver::Http(
                "POST",
                "/v1/namespaces/{namespace}/spaces/{space}/join-as-owner",
            ),
            LeaveSpace => $crate::IsolationWriteDriver::Http(
                "POST",
                "/v1/namespaces/{namespace}/spaces/{space}/leave",
            ),
            LinkFile => $crate::IsolationWriteDriver::Tool("link_file"),
            MarkInboxRead => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/inbox/mark-read"),
            AddHomeOpen => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/home/opens"),
            ChangeHomeLayout => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/home/layout"),
            ChangeViewChoice => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/views/{view}"),
            ChangeConnectTool => $crate::IsolationWriteDriver::Library("services/daemon/tests/api"),
            ChangeHomePins => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/home/pins"),
            ChangeHomeTemplate => $crate::IsolationWriteDriver::Http("PATCH", "/v1/namespaces/{namespace}/home/template"),
            CreateHomeLayout => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/home/layout"),
            HideHomeSuggestion => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/home/suggestions/{suggestion}/hide"),
            RestoreHomeLayout => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/home/layout/restore"),
            MarkSeen => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/mark-seen"),
            MarkUnusedAgentSignIn => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            OkAgent => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            PassPersonRequest => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            ProposePersonalContext => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals"),
            RefuseAgentFile => $crate::IsolationWriteDriver::Case("refuse_foreign_store"),
            RegisterAgentFile => $crate::IsolationWriteDriver::Tool("upload_file"),
            NotMeKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/not-me"),
            DismissKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss"),
            NotMeRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me"),
            NotMeTask => $crate::IsolationWriteDriver::Tool("not_me_task"),
            RejectPersonRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline"),
            RemoveAgent => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            RemoveMember => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/members/{member}"),
            RemovePerson => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/people/{person}"),
            ReturnTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return"),
            ReviewDateKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/review-date"),
            ReviewTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review"),
            RevokeExports => $crate::IsolationWriteDriver::Library("services/daemon/tests/api"),
            RevokeToken => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/tokens/{token}/revoke"),
            RevisePersonRequest => $crate::IsolationWriteDriver::Tool("revise_request"),
            RollBackKnowledgeEntry => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore"),
            ArchiveSpace => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/archive"),
            DeleteSpace => $crate::IsolationWriteDriver::Http("DELETE", "/v1/namespaces/{namespace}/spaces/{space}"),
            RestoreSpace => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/restore"),
            RotateJoinCode => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            RuleKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule"),
            UpToDateKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/up-to-date"),
            SetPersonalContext => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context"),
            StartTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks"),
            AnswerRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer"),
            ApproveRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve"),
            AskApproval => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval"),
            AskQuestion => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/ask"),
            AskSponsor => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor"),
            DeclineRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline"),
            HandOffRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off"),
            ReassignRequest => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign"),
            ViewKnowledge => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view"),
            RecordKeyOutcome => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/write-keys/{write_key}/outcome"),
            RecordSuggestionPickup => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api/suggestions.rs"),
            RecordRequestPickup => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            RecordKnowledgeReads => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            MarkRequestOpened => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            RecordSpaceContextDelivery => $crate::IsolationWriteDriver::Library("lorebay-auth/tests/api"),
            RecordStepUpOpener => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
            SubmitPersonRequest => $crate::IsolationWriteDriver::Tool("propose_knowledge"),
            VerifyTask => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify"),
            WithdrawReport => $crate::IsolationWriteDriver::Http("POST", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/withdraw-report"),
            WithdrawRequest => $crate::IsolationWriteDriver::Tool("withdraw_request"),
            WithdrawPersonRequest => $crate::IsolationWriteDriver::Library("lorebay-core/tests/api"),
        }

        $crate::__archived_write_cases!();

        #[tokio::test]
        async fn isolation_sweep_org_and_user_namespace() -> ::anyhow::Result<()> {
            let mode = $crate::NamespaceMode::OrgAndPersonal;
            let config = $crate::TestConfig::from_environment(mode);
            $(if !matches!(config.backend, $backend) {
                return Ok(());
            })?
            let server = $start(config).await?;
            let result = $crate::run_isolation_sweep(&server).await;
            server.finish().await?;
            let ledger = result?;
            write_operation_results(&ledger)?;
            archived_write_results(&ledger)?;
            $($assert(&ledger)?;)?
            Ok(())
        }

        #[tokio::test]
        async fn isolation_sweep_user_only() -> ::anyhow::Result<()> {
            let mode = $crate::NamespaceMode::PersonalOnly;
            let config = $crate::TestConfig::from_environment(mode);
            $(if !matches!(config.backend, $backend) {
                return Ok(());
            })?
            let server = $start(config).await?;
            let result = $crate::run_isolation_sweep(&server).await;
            server.finish().await?;
            let ledger = result?;
            write_operation_results(&ledger)?;
            $($assert(&ledger)?;)?
            Ok(())
        }
    };
}
