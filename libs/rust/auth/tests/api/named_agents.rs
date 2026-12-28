use axum::extract::FromRequestParts;
use axum::http::Request;
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::{FutureExt, future::BoxFuture, stream};
use lorebay_auth::{
    AgentCaller, AuthState, JoinSpaceInput, NamedAgentError, OrgPersonChange, VerifiedCaller,
    delete_account,
};
use lorebay_core::RemovalConfirmation;
use lorebay_core::StorageOrigin;
use lorebay_http::{DEFAULT_WRITE_REPLAY, ListenerKind, PageSizes, TargetNamespace};
use lorebay_storage::Settings as StorageSettings;
use lorebay_types::{Clock, Parts};
use std::future::pending;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode, header};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_core::{
    ActorChannel, AllowAll, Allowance, ApproveRequestOutcome, AskHostRequest, CallContext,
    CallOperation, CallTarget, Caller, CallerError, CallerPolicy, ChangeConsumer,
    CreatedAgentSpace, DecidedRequest, Event, HeldJoin, HostRequestKind, HostRequestWords,
    IneligibleReason, KindDecision, KindDecisionAsk, KindOperation, KnowledgeTarget,
    NewKnowledgeEntry, NewSpace, OrgRole, PageOptions, PersonDetails, PersonRequestContent,
    PersonRequestSource, PersonRequestStatus, PersonalContextAccess, RequestApproval, RequestForm,
    RequestKinds, RouteAsk, SpaceAccessError, SpaceChanges, SpaceJoinPrompt, SpaceRole,
    SpaceVisibility, TenantKind, VersionedKnowledgeTarget, WaitingRequestFilters, Write,
    WriteOperation, WriteScope, add_person, approve_request_in_namespace, ask_request,
    change_space, create_knowledge_entry, create_space_as_owner, get_space_join_prompt,
    join_space_in, list_waiting_requests, read_person_request_by_id, read_space, remove_person,
    rotate_space_join_code, rule_knowledge, submit_person_request,
};
use lorebay_jobs::{JobRunner, jobs};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::Problem;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, PKCE_CHALLENGE, PKCE_VERIFIER, TestDatabase, UNVERIFIED,
    agent_sign_in, aligned_now, assert_agent_ended_detail, assert_personal_access, auth_json,
    auth_request, auth_request_with_headers, authorize_registered_client, change_space_member_role,
    cli_sign_in, create_browser_session, hold_row, join_agent_setup, messages, past_org_id,
    read_sign_in_request, register_and_authorize, register_and_authorize_with, resolve_agent,
    response_json, token, token_sid, until, verify_token, wait_for_database_lock_waiters,
    wait_for_events, with_database,
};
use super::tokens::{exchange_code_response, run_cleanup, token_caller};

#[tokio::test]
async fn first_join_requires_name_and_reuses_identity_across_case() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let bearer = token(&tool)?;
        let refused = join_body(
            &auth,
            bearer,
            &prompt.space.id,
            json!({"code":prompt.join_code}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refused["code"], "agent.not_named");
        let alpha = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        assert_eq!(
            seed_joined_agent(&auth, &prompt, &tool, "alpha").await?,
            alpha
        );
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "member.joined"
        })
        .await?;
        let event = &events[0];
        assert_eq!(event.refs.space_id, Some(prompt.space.id.parse()?));
        assert_eq!(
            event
                .refs
                .record
                .as_ref()
                .context("agent ref")?
                .id
                .to_string(),
            alpha
        );
        assert_eq!(event.metadata["member_state"], "active");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn second_sign_in_requires_sponsor_consent_for_existing_identity() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let first = connection(&auth, token(&alice)?, "Workbench").await?;
        let second = connection(&auth, token(&alice)?, "Workbench").await?;
        let alpha = join_agent_id(&auth, &prompt, &first, "Alpha").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let bearer = token(&second)?;
        let pending = join(&auth, bearer, target, "Alpha", StatusCode::ACCEPTED).await?;
        assert_eq!(pending["join"], "waiting");
        assert!(start(&auth, bearer, "").await?.get("agent").is_none());
        let code = pending["short_link"]
            .as_str()
            .context("consent link")?
            .rsplit('/')
            .next()
            .context("consent code")?;
        let bob = cli_sign_in(&auth, "bob").await?;
        auth_json(
            &auth,
            (Method::GET, &format!("/namespaces/org-a/links/{code}")),
            Value::Null,
            Some(token(&bob)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        let browser = create_browser_session(&auth, "alice").await?;
        confirm(&auth, token(&browser)?, &pending, "connect").await?;
        assert_eq!(start(&auth, bearer, "").await?["agent"]["id"], alpha);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_in_requests_give_the_redirect_address_in_the_servers_form() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let (redirect, shown) = (
            "https://bücher.example/cb",
            "https://xn--bcher-kva.example/cb",
        );
        let metadata = json!({"client_name": "Workbench", "redirect_uris": [redirect],
            "token_endpoint_auth_method": "none"});
        let register = (Method::POST, "/oauth/register");
        let client = auth_json(&auth, register, metadata, None, StatusCode::CREATED).await?;
        let client = client["client_id"].as_str().context("client id")?;
        let input = json!({"client_id": client, "redirect_uri": redirect, "response_type": "code",
        "code_challenge": PKCE_CHALLENGE, "code_challenge_method": "S256",
        "resource": format!(
            "{}/org-a/{}",
            auth.bases.mcp.as_str().trim_end_matches('/'),
            auth.org_tenant.get().context("missing org-a tenant")?
        )});
        let first = read_sign_in_request(&auth, token(&browser)?, &input).await?;
        assert_eq!(first["tool"]["redirect_uri"], shown);
        let name = json!("Workbench");
        let code =
            authorize_registered_client(&auth, token(&alice)?, client, &name, redirect).await?;
        let grant = json!({"grant_type": "authorization_code", "client_id": client, "code": code,
            "redirect_uri": redirect, "code_verifier": PKCE_VERIFIER});
        let exchange = (Method::POST, "/oauth/token");
        let tool = auth_json(&auth, exchange, grant, None, StatusCode::OK).await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let bearer = token(&tool)?;
        let pending = join_new_agent(&auth, bearer, target, "Beta", StatusCode::ACCEPTED).await?;
        let (_, _, details) = read_hand_off(&auth, token(&browser)?, &pending).await?;
        assert_eq!(details["tool"]["redirect_uri"], shown);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn get_link_answers_hand_off_as_unknown_when_caller_is_agent() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let bearer = token(&tool)?;
        let pending = join_new_agent(&auth, bearer, target, "Beta", StatusCode::ACCEPTED).await?;
        let link = pending["short_link"].as_str().context("consent link")?;
        let code = link.rsplit('/').next().context("consent code")?;
        let mut answers = Vec::new();
        for code in [code, "zzzzzzzz"] {
            let path = format!("/namespaces/org-a/links/{code}");
            let response =
                auth_request(&auth, Method::GET, &path, Value::Null, Some(bearer)).await?;
            answers.push(response_json(response, StatusCode::NOT_FOUND).await?);
        }
        assert_eq!(answers[0], answers[1]);
        Ok(())
    })
    .await
}

pub(super) async fn share_connection(
    auth: &AuthState,
    (sponsor, tool): (&str, &Value),
    prompt: &SpaceJoinPrompt,
) -> Result<(String, String)> {
    let alpha = seed_joined_agent(auth, prompt, tool, "Alpha").await?;
    let browser = create_browser_session(auth, sponsor).await?;
    let pending = join_new_agent(
        auth,
        token(tool)?,
        (&prompt.space.id, &prompt.join_code),
        "Beta",
        StatusCode::ACCEPTED,
    )
    .await?;
    let beta = confirm(auth, token(&browser)?, &pending, "connect").await?;
    Ok((
        alpha,
        beta["join"]["agent"]["id"]
            .as_str()
            .context("Beta ID")?
            .to_owned(),
    ))
}

#[tokio::test]
async fn shared_sign_in_keeps_agent_bindings_independent_by_session() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let (alpha, beta) = share_connection(&auth, ("alice", &tool), &prompt).await?;
        let caller = verified(&auth, token(&tool)?).await?.library_caller();
        for (session, id) in [("window-a", &alpha), ("window-b", &beta)] {
            let selected =
                lorebay_auth::get_session_start(&auth, &caller, Some(id), Some(session), None)
                    .await?;
            assert_eq!(selected["binding"]["session"], session);
            assert_eq!(selected["binding"]["agent"], id.as_str());
        }
        for (session, id) in [("window-a", &alpha), ("window-b", &beta)] {
            let selected =
                lorebay_auth::get_session_start(&auth, &caller, None, Some(session), None).await?;
            assert_eq!(selected["agent"]["id"], id.as_str());
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_bindings_evict_least_recent_session_at_capacity() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let (alpha, beta) = share_connection(&auth, ("alice", &tool), &prompt).await?;
        let caller = verified(&auth, token(&tool)?).await?.library_caller();
        assert_binding_limits(&auth, &harness.clock, &caller, (&alpha, &beta)).await
    })
    .await
}

#[tokio::test]
async fn renamed_agent_keeps_task_and_roster_identity() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let caller = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("Alpha")?;
        let title: lorebay_core::TaskTitle = "Retained task".to_owned().try_into()?;
        let task = auth
            .library
            .run_write(async |write| {
                lorebay_core::create_task(write, &caller, &prompt.space.id, title).await
            })
            .await?;
        let input = JoinSpaceInput::builder()
            .name("Renamed Alpha")
            .join_code(prompt.join_code.clone())
            .rename_of(id.clone())
            .build();
        let raw = agent_caller(&auth, token(&tool)?).await?;
        let renamed = lorebay_auth::join_space(&auth, &raw, input, None).await?;
        assert_eq!(renamed.previous_name.as_deref(), Some("Alpha"));
        let agent = renamed.agent.context("renamed identity")?;
        assert_eq!(
            (agent.id.as_str(), agent.name.as_str()),
            (id.as_str(), "Renamed Alpha")
        );
        let read =
            lorebay_core::read_task_by_id(&auth.library, &caller, task.task_id.expose(), None)
                .await?;
        assert_eq!(read.task.agent_name.as_deref(), Some("Renamed Alpha"));
        assert_eq!(read.task.holder_id.as_deref(), Some(id.as_str()));
        let roster = lorebay_core::list_space_members(
            &auth.library,
            &owner,
            &prompt.space.id,
            PageOptions::new(None, None, PageSizes::default())?,
            lorebay_core::SpaceMemberFilters::default(),
        )
        .await?;
        assert!(
            roster
                .items
                .iter()
                .flat_map(|row| &row.agents)
                .any(|row| row.agent.id == id && row.agent.name == "Renamed Alpha")
        );
        assert_renamed_identity_history(&auth, &owner.tenant_id, &id).await
    })
    .await
}

async fn assert_renamed_identity_history(
    auth: &AuthState,
    tenant: &str,
    agent: &str,
) -> Result<()> {
    let agent = Uuid::parse_str(agent)?;
    let events = wait_for_events(auth.database.connection(), 2, |event| {
        matches!(event.kind.as_str(), "member.joined" | "agent.renamed")
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == agent)
    })
    .await?;
    assert_eq!(
        [events[0].kind.as_str(), events[1].kind.as_str()],
        ["member.joined", "agent.renamed"]
    );
    let ids = [events[0].id, events[1].id];
    let facts = lorebay_core::moment_facts(
        auth.database.connection(),
        &lorebay_core::FactsReader::Audit {
            tenant_id: Uuid::parse_str(tenant)?,
        },
        &ids,
    )
    .await?;
    for (event, name) in ids.into_iter().zip(["Alpha", "Renamed Alpha"]) {
        assert_eq!(
            facts
                .get(&event)
                .and_then(|names| names.get(&agent))
                .map(String::as_str),
            Some(name)
        );
    }
    Ok(())
}

#[tokio::test]
async fn reconnecting_identity_leaves_old_shared_sign_in_disconnected_for_it() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let shared = connection(&auth, token(&alice)?, "Workbench").await?;
        let (_, beta) = share_connection(&auth, ("alice", &shared), &prompt).await?;
        let sponsor = verified(&auth, token(&alice)?).await?;
        lorebay_auth::disconnect_agent(&auth, &sponsor, &beta, true).await?;
        let fresh = connection(&auth, token(&alice)?, "Workbench").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        confirm_other_connection(&auth, &prompt, (&browser, &fresh), "Beta").await?;
        assert_eq!(start(&auth, token(&fresh)?, "").await?["agent"]["id"], beta);
        let path = format!("/namespaces/org-a/agents/{beta}/session-start");
        let denied = auth_json(
            &auth,
            (Method::GET, &path),
            Value::Null,
            Some(token(&shared)?),
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(denied["code"], "agent.disconnected");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_refuses_preverified_agent_after_org_deletion() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let caller = agent_caller(&auth, token(&tool)?).await?;
        lorebay_auth::delete_org_tenant(&auth, None, &caller.tenant_id).await?;
        let input = JoinSpaceInput::builder()
            .name("Alpha")
            .join_code(prompt.join_code)
            .build();
        let denied = lorebay_auth::join_space(&auth, &caller, input, None)
            .await
            .unwrap_err();
        assert_generic_not_found(&Problem::from(denied));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_requires_consent_for_same_vendor_and_refuses_other_vendor_name() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let first = connection(&auth, token(&alice)?, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &first, "Alpha").await?;
        vendor_continuations(&auth, (&alice, &browser), &prompt).await
    })
    .await
}

#[tokio::test]
async fn join_offers_to_continue_agent_when_tool_name_differs_only_in_brackets() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "eve"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let first = connection(
            &auth,
            token(&alice)?,
            "Claude Code (plugin:lorebay:lorebay)",
        )
        .await?;
        let agent = seed_joined_agent(&auth, &prompt, &first, "Claude Code").await?;

        let other = connection(&auth, token(&alice)?, "Codex (lorebay-acme)").await?;
        let refused = join(
            &auth,
            token(&other)?,
            target,
            "Claude Code",
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(refused["code"], "agent.name_other_vendor");

        let eve = cli_sign_in(&auth, "eve").await?;
        let hers = connection(&auth, token(&eve)?, "Claude Code (lorebay-acme)").await?;
        let own = join(&auth, token(&hers)?, target, "Claude Code", StatusCode::OK).await?;
        assert_ne!(own["agent"]["id"], agent.as_str());

        let same = connection(&auth, token(&alice)?, "Claude Code (lorebay-acme)").await?;
        let waiting = join(
            &auth,
            token(&same)?,
            target,
            "Claude Code",
            StatusCode::ACCEPTED,
        )
        .await?;
        assert_eq!(waiting["outcome"], "waiting");
        assert!(
            waiting["short_link"]
                .as_str()
                .context("link")?
                .contains("/c/")
        );
        let message = waiting["message"].as_str().context("message")?;
        assert!(
            message.contains("You already have Claude Code in "),
            "{message}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_waits_for_click_when_unattached_agent_has_another_bracket_in_tool_name() -> Result<()>
{
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        // A join the Host refuses leaves the agent with no sign-in.
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::Join))?;
        let first = connection(&auth, token(&alice)?, "Claude Code (one)").await?;
        let status = StatusCode::PAYMENT_REQUIRED;
        join(&limited, token(&first)?, target, "Claude Code", status).await?;

        let second = connection(&auth, token(&alice)?, "Claude Code (two)").await?;
        let waiting = join(
            &auth,
            token(&second)?,
            target,
            "Claude Code",
            StatusCode::ACCEPTED,
        )
        .await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let (_, _, details) = read_hand_off(&auth, token(&browser)?, &waiting).await?;
        assert_eq!(details["kind"], "second_sign_in");
        assert_eq!(details["sign_in"], Value::Null, "{details}");
        confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        Ok(())
    })
    .await
}

fn problem_code(error: NamedAgentError) -> &'static str {
    lorebay_problem::Problem::from(error).code.code
}

fn assert_generic_not_found(problem: &lorebay_problem::Problem) {
    assert_eq!(
        (
            problem.code.code,
            problem.code.status,
            problem.code.exit_code
        ),
        ("not_found.generic", 404, 4)
    );
    assert_eq!(problem.detail, "It doesn't exist or you don't have access.");
}

fn assert_sponsor_not_member(body: &Value) -> Result<()> {
    assert_eq!(body["code"], "space.sponsor_not_member");
    assert_eq!(body["exit_code"], 1);
    let detail = body["detail"].as_str().context("sponsor recovery")?;
    assert!(detail.contains("add them back"));
    assert!(!detail.contains("removed"));
    Ok(())
}

// Arc shares the policy holds and refusals across every call in this scenario.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskReadPolicy {
    hold_list_spaces: Arc<AtomicBool>,
    entered_list_spaces: Arc<Notify>,
    resume_list_spaces: Arc<Notify>,
    admin_only_create_space: Arc<AtomicBool>,
    deny_admin_sponsored_controls: Arc<AtomicBool>,
    hold_create_space: Arc<AtomicBool>,
    entered_create_space: Arc<Notify>,
    resume_create_space: Arc<Notify>,
}

impl TaskReadPolicy {
    fn role_refusal(&self, call: &CallContext<'_>) -> Option<Allowance> {
        if matches!(
            call.operation,
            CallOperation::Write(WriteOperation::DisconnectAgent | WriteOperation::RemoveAgent)
        ) && self.deny_admin_sponsored_controls.load(Ordering::SeqCst)
            && call.caller.org_role == Some(lorebay_core::OrgRole::Admin)
        {
            return Some(Allowance::Refused(
                lorebay_core::Refusal::builder()
                    .kind(lorebay_core::RefusalKind::Rule)
                    .code("test.admin_control_refused")
                    .sentence("Admins may not run sponsored controls.")
                    .build(),
            ));
        }
        if call.operation == CallOperation::Write(WriteOperation::CreateSpace)
            && self.admin_only_create_space.load(Ordering::SeqCst)
            && call.caller.org_role != Some(lorebay_core::OrgRole::Admin)
        {
            return Some(Allowance::Refused(
                lorebay_core::Refusal::builder()
                    .kind(lorebay_core::RefusalKind::Rule)
                    .code("access.role_not_allowed")
                    .sentence("Only admins may create spaces.")
                    .build(),
            ));
        }
        None
    }
}

impl CallerPolicy for TaskReadPolicy {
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
            if matches!(
                call.operation,
                CallOperation::Read("list_spaces" | "get_session_start")
                    | CallOperation::Write(
                        WriteOperation::DisconnectAgent | WriteOperation::RemoveAgent
                    )
            ) && self.hold_list_spaces.swap(false, Ordering::SeqCst)
            {
                self.entered_list_spaces.notify_one();
                self.resume_list_spaces.notified().await;
            }
            if call.operation == CallOperation::Write(WriteOperation::CreateSpace)
                && self.hold_create_space.swap(false, Ordering::SeqCst)
            {
                self.entered_create_space.notify_one();
                self.resume_create_space.notified().await;
            }
            if let Some(refused) = self.role_refusal(call) {
                return Ok(refused);
            }
            Ok(Allowance::Allowed)
        })
    }
}

async fn assert_decline_events(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    space: &str,
    agent: &str,
) -> Result<()> {
    let space = uuid::Uuid::parse_str(space)?;
    let events = wait_for_events(auth.database.connection(), 5, |event| {
        event.refs.space_id == Some(space)
            && matches!(event.operation.as_str(), "JoinSpace" | "DeclineAgent")
    })
    .await?;
    assert_eq!(
        events
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>(),
        [
            "request.created",
            "member.joined",
            "agent.declined",
            "member.removed",
            "request.resolved",
        ]
    );
    assert_eq!(events[0].metadata["kind"], "approval");
    assert_eq!(events[4].metadata["kind"], "approval");
    assert_eq!(events[1].metadata["member_state"], "pending");
    assert_eq!(events[3].metadata["before"], json!({"state":"pending"}));
    assert_eq!(events[3].metadata["after"], json!({"state":"declined"}));
    for (idx, event) in events.iter().enumerate() {
        assert_eq!(event.refs.space_id, Some(space));
        let rec = event.refs.record.as_ref().context("record ref")?;
        if matches!(idx, 0 | 4) {
            assert_eq!(rec.kind, "request");
        } else {
            assert_eq!(rec.id.to_string(), agent);
        }
    }
    assert_eq!(
        events[2].actor.as_ref().map(|actor| actor.person_id),
        Some(uuid::Uuid::parse_str(&owner.person_id)?)
    );
    assert!(events[2].recipients.is_empty());
    Ok(())
}

async fn decide_as(
    auth: &lorebay_auth::AuthState,
    person: &str,
    (agent_or_name, decision): (&str, &str),
    body: Value,
    status: StatusCode,
) -> Result<Value> {
    let browser = create_browser_session(auth, person).await?;
    auth_json(
        auth,
        (
            Method::POST,
            &format!("/namespaces/org-a/agents/{agent_or_name}/{decision}"),
        ),
        body,
        Some(token(&browser)?),
        status,
    )
    .await
}

pub(super) async fn connection(auth: &AuthState, bearer: &str, tool: &str) -> Result<Value> {
    let (client, code) = register_and_authorize(auth, bearer, tool).await?;
    response_json(
        exchange_code_response(auth, &client, &code).await?,
        StatusCode::OK,
    )
    .await
}

pub(super) async fn join(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    target: (&str, &str),
    name: &str,
    status: StatusCode,
) -> Result<Value> {
    let (space, code) = target;
    join_body(
        auth,
        bearer,
        space,
        json!({"name":name,"code":code}),
        status,
    )
    .await
}

async fn join_new_agent(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    target: (&str, &str),
    name: &str,
    status: StatusCode,
) -> Result<Value> {
    let (space, code) = target;
    join_body(
        auth,
        bearer,
        space,
        json!({"name":name,"code":code,"new_agent":true}),
        status,
    )
    .await
}

async fn join_body(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    space: &str,
    body: Value,
    status: StatusCode,
) -> Result<Value> {
    auth_json(
        auth,
        (
            Method::POST,
            &format!("/namespaces/org-a/spaces/{space}/join"),
        ),
        body,
        Some(bearer),
        status,
    )
    .await
}

pub(super) async fn start(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    agent_path: &str,
) -> Result<Value> {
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

async fn read_hand_off(
    auth: &lorebay_auth::AuthState,
    browser: &str,
    waiting: &Value,
) -> Result<(String, String, Value)> {
    let link = waiting["short_link"]
        .as_str()
        .context("consent short link")?;
    let token = link.rsplit('/').next().context("consent token")?.to_owned();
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
    let request = resolved["request"]
        .as_str()
        .context("consent request")?
        .to_owned();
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
    Ok((token, request, details))
}

async fn confirm(
    auth: &lorebay_auth::AuthState,
    browser: &str,
    waiting: &Value,
    decision: &str,
) -> Result<Value> {
    let (token, request, details) = read_hand_off(auth, browser, waiting).await?;
    let answer = response_json(auth_request(auth, Method::POST, "/namespaces/org-a/sign-ins", json!({"request":request,"decision":decision,"agent":details["agent"]["id"],"name":details["name"],"posts":false}), Some(browser)).await?, StatusCode::CREATED).await?;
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

async fn assert_binding_limits(
    auth: &lorebay_auth::AuthState,
    clock: &super::helpers::SettableClock,
    caller: &lorebay_core::Caller,
    (alpha, beta): (&str, &str),
) -> Result<()> {
    let at = SystemTime::now() + Duration::from_millis(10);
    for number in 0..128 {
        clock.set(at + Duration::from_millis(number));
        lorebay_auth::get_session_start(
            auth,
            caller,
            Some(alpha),
            Some(&format!("slot-{number}")),
            None,
        )
        .await?;
    }
    clock.set(at + Duration::from_millis(128));
    lorebay_auth::get_session_start(auth, caller, Some(beta), Some("slot-0"), None).await?;
    clock.set(at + Duration::from_millis(129));
    lorebay_auth::get_session_start(auth, caller, Some(alpha), Some("slot-128"), None).await?;
    let evicted = lorebay_auth::get_session_start(auth, caller, None, Some("slot-1"), None).await?;
    let retained =
        lorebay_auth::get_session_start(auth, caller, None, Some("slot-0"), None).await?;
    let newest =
        lorebay_auth::get_session_start(auth, caller, None, Some("slot-128"), None).await?;
    assert!(evicted.get("agent").is_none());
    assert_eq!(retained["agent"]["id"], beta);
    assert_eq!(newest["agent"]["id"], alpha);
    Ok(())
}

pub(super) async fn set_org_person_role(
    accounts: &lorebay_auth::AuthState,
    actor: &str,
    people_path: &str,
    role: &str,
) -> Result<()> {
    response_json(
        auth_request(
            accounts,
            Method::PATCH,
            people_path,
            json!({"role": role}),
            Some(actor),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn run_sponsored_control_refusal(
    auth: &lorebay_auth::AuthState,
    actor: &VerifiedCaller,
    op: WriteOperation,
    (space_id, target_id): (&str, &str),
    expected_code: &str,
) -> Result<()> {
    let problem = if op == WriteOperation::DisconnectAgent {
        lorebay_auth::disconnect_agent_for_sponsor(auth, actor, target_id, true, Some("alice"))
            .await
            .err()
            .map(lorebay_problem::Problem::from)
    } else {
        lorebay_core::remove_agent_for_sponsor(
            &auth.library,
            &actor.library_caller(),
            space_id,
            lorebay_core::RemoveAgentInput::builder()
                .agent(target_id)
                .sponsor(Some("alice".into()))
                .confirm(true)
                .build(),
        )
        .await
        .err()
        .and_then(|e| e.problem())
    }
    .context("stale role sponsored control must fail")?;
    assert_eq!(
        (
            problem.code.code,
            problem.code.status,
            problem.code.exit_code
        ),
        (expected_code, 403, 1)
    );
    Ok(())
}

fn control_record_count(harness: &AuthHarness) -> usize {
    harness
        .snapshot_records()
        .into_iter()
        .flatten()
        .filter(|r| {
            matches!(
                r.operation,
                WriteOperation::DisconnectAgent | WriteOperation::RemoveAgent
            )
        })
        .count()
}

struct SponsoredControlSeed {
    accounts: lorebay_auth::AuthState,
    bob: Value,
    people_path: String,
    stale_admin_bob: VerifiedCaller,
    stale_member_bob: VerifiedCaller,
}

pub(super) async fn seed_org_admin(harness: &AuthHarness, person_id: &str) -> Result<()> {
    let tx = harness.state.database.begin_write().await?;
    tx.execute(
        &Query::update()
            .table(Alias::new("account_person"))
            .value(Alias::new("role"), "admin")
            .and_where(Expr::col(Alias::new("person_id")).eq(uuid::Uuid::parse_str(person_id)?))
            .to_owned(),
    )
    .await?;
    harness.state.database.commit_write(tx).await?;
    Ok(())
}

async fn seed_demoted_admin_bob(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    alice: &Value,
) -> Result<SponsoredControlSeed> {
    let bob = cli_sign_in(auth, "bob").await?;
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    let alice_caller = token_caller(auth, token(alice)?, "org-a").await?;
    seed_org_admin(harness, &alice_caller.person_id).await?;
    let bob_caller = token_caller(auth, token(&bob)?, "org-a").await?;
    let people_path = format!("/namespaces/org-a/people/{}", bob_caller.person_id);
    set_org_person_role(&accounts, token(alice)?, &people_path, "admin").await?;
    let stale_admin_bob = verified(auth, token(&bob)?).await?;
    assert_eq!(
        stale_admin_bob.library_caller().org_role,
        Some(lorebay_core::OrgRole::Admin)
    );
    set_org_person_role(&accounts, token(alice)?, &people_path, "member").await?;
    let stale_member_bob = verified(auth, token(&bob)?).await?;
    assert_eq!(
        stale_member_bob.library_caller().org_role,
        Some(lorebay_core::OrgRole::Member)
    );
    Ok(SponsoredControlSeed {
        accounts,
        bob,
        people_path,
        stale_admin_bob,
        stale_member_bob,
    })
}

async fn assert_sponsored_control_role_races(
    harness: &AuthHarness,
    (accounts, resolver): (
        &lorebay_auth::AuthState,
        Arc<dyn lorebay_core::CallerResolver>,
    ),
    (alice, bob): (&Value, &Value),
    (people_path, space_id, target_id): (&str, &str, &str),
) -> Result<()> {
    let policy = Arc::new(TaskReadPolicy::default());
    let paused = harness.state_with_policy_and_resolver(policy.clone(), resolver)?;
    let transitions = [
        (
            "admin",
            "member",
            lorebay_core::OrgRole::Admin,
            false,
            "access.role_not_allowed",
        ),
        (
            "member",
            "admin",
            lorebay_core::OrgRole::Member,
            true,
            "test.admin_control_refused",
        ),
    ];
    for (start_role, end_role, expected_start_role, deny_admins, expected_code) in transitions {
        policy
            .deny_admin_sponsored_controls
            .store(deny_admins, Ordering::SeqCst);
        for op in [WriteOperation::DisconnectAgent, WriteOperation::RemoveAgent] {
            set_org_person_role(accounts, token(alice)?, people_path, start_role).await?;
            let stale_bob = verified(&paused, token(bob)?).await?;
            assert_eq!(
                stale_bob.library_caller().org_role,
                Some(expected_start_role)
            );
            policy.hold_list_spaces.store(true, Ordering::SeqCst);
            let entered = policy.entered_list_spaces.notified();
            tokio::pin!(entered);
            let paused_auth = paused.clone();
            let (tid, sp) = (target_id.to_owned(), space_id.to_owned());
            let task = tokio::spawn(async move {
                run_sponsored_control_refusal(
                    &paused_auth,
                    &stale_bob,
                    op,
                    (&sp, &tid),
                    expected_code,
                )
                .await
            });
            timeout(Duration::from_secs(10), entered).await?;
            set_org_person_role(accounts, token(alice)?, people_path, end_role).await?;
            policy.resume_list_spaces.notify_one();
            timeout(Duration::from_secs(10), task).await???;
        }
    }
    Ok(())
}

#[tokio::test]
async fn sponsored_controls_use_org_role_at_write_time() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Target").await?;
        let target = seed_joined_agent(&auth, &prompt, &tool, "Target").await?;
        let seed = seed_demoted_admin_bob(&harness, &auth, &alice).await?;
        let resolver = lorebay_auth::caller_resolver(&parts, lorebay_auth::WEB_API_SURFACE)?;
        let resolved =
            harness.state_with_policy_and_resolver(Arc::new(AllowAll), resolver.clone())?;
        let before = control_record_count(&harness);
        if db.observer.is_some() {
            assert_sponsored_control_role_races(
                &harness,
                (&seed.accounts, resolver),
                (&alice, &seed.bob),
                (&seed.people_path, &prompt.space.id, &target),
            )
            .await?;
        } else {
            assert_stale_role_control_refusals(
                &harness,
                (&resolved, &resolver),
                &seed,
                &alice,
                (&prompt.space.id, &target),
            )
            .await?;
        }
        assert_eq!(control_record_count(&harness), before);
        assert_eq!(
            start(&auth, token(&tool)?, "").await?["agent"]["id"],
            target
        );
        Ok(())
    })
    .await
}

async fn assert_stale_role_control_refusals(
    harness: &AuthHarness,
    (resolved_auth, resolver): (
        &lorebay_auth::AuthState,
        &Arc<dyn lorebay_core::CallerResolver>,
    ),
    seed: &SponsoredControlSeed,
    alice: &Value,
    target: (&str, &str),
) -> Result<()> {
    for op in [WriteOperation::DisconnectAgent, WriteOperation::RemoveAgent] {
        run_sponsored_control_refusal(
            resolved_auth,
            &seed.stale_admin_bob,
            op,
            target,
            "access.role_not_allowed",
        )
        .await?;
    }
    let deny_admin_policy = Arc::new(TaskReadPolicy::default());
    deny_admin_policy
        .deny_admin_sponsored_controls
        .store(true, Ordering::SeqCst);
    let deny_admin_auth =
        harness.state_with_policy_and_resolver(deny_admin_policy, resolver.clone())?;
    set_org_person_role(&seed.accounts, token(alice)?, &seed.people_path, "admin").await?;
    for op in [WriteOperation::DisconnectAgent, WriteOperation::RemoveAgent] {
        run_sponsored_control_refusal(
            &deny_admin_auth,
            &seed.stale_member_bob,
            op,
            target,
            "test.admin_control_refused",
        )
        .await?;
    }
    Ok(())
}

const HIDDEN_NAME: &str =
    "An agent's name can't hold hidden characters or line breaks. Send it again without them.";
const PERSON_NAME: &str = "An agent can't be named Lorebay or after a person. Choose a name that says what this agent is for.";

#[tokio::test]
async fn join_and_rename_refuse_name_with_hidden_characters() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let alpha = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let fresh = connection(&auth, token(&alice)?, "Workbench").await?;
        for name in ["A\nB", "A\u{1b}B", "A\u{200b}B", "A\0B"] {
            for (bearer, rename_of) in [(token(&fresh)?, None), (token(&tool)?, Some(&alpha))] {
                let body = json!({"name":name,"code":prompt.join_code,"rename_of":rename_of});
                assert_name_refused(&auth, bearer, &prompt.space.id, body, HIDDEN_NAME).await?;
            }
        }
        for name in ["مساعد", "עוזר", "सहायक", "Helper 🤖"] {
            let tool = connection(&auth, token(&alice)?, "Workbench").await?;
            seed_joined_agent(&auth, &prompt, &tool, name).await?;
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_and_rename_refuse_lorebay_and_person_names() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        name_people(&harness, &auth, [(&alice, "Claude"), (&bob, "Maya Chen")]).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Claude").await?;
        let alpha = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let fresh = connection(&auth, token(&alice)?, "Claude").await?;
        for name in ["LORE BAY", "Lore\u{200d}bay", "maya.chen", "B.O.B"] {
            for (bearer, rename_of) in [(token(&fresh)?, None), (token(&tool)?, Some(&alpha))] {
                let body = json!({"name":name,"code":prompt.join_code,"rename_of":rename_of});
                assert_name_refused(&auth, bearer, &prompt.space.id, body, PERSON_NAME).await?;
            }
        }
        store_agent_name(&harness, &alpha, "Lorebay").await?;
        for rename_of in [None, Some(&alpha)] {
            let body = json!({"name":"Lorebay","code":prompt.join_code,"rename_of":rename_of});
            let bearer = token(&tool)?;
            let kept = join_body(&auth, bearer, &prompt.space.id, body, StatusCode::OK).await?;
            assert_eq!(kept["agent"]["id"], alpha.as_str());
        }
        Ok(())
    })
    .await
}

async fn assert_name_refused(
    auth: &AuthState,
    bearer: &str,
    space: &str,
    body: Value,
    sentence: &str,
) -> Result<()> {
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let refused = join_body(auth, bearer, space, body.clone(), status).await?;
    assert_eq!(refused["code"], "validation.failed", "{body}");
    assert_eq!(
        refused["errors"],
        json!([{"field":"name","code":"invalid","detail":sentence}]),
        "{body}"
    );
    Ok(())
}

async fn name_people(
    harness: &AuthHarness,
    auth: &AuthState,
    people: [(&Value, &str); 2],
) -> Result<()> {
    let [(admin, _), _] = people;
    let owner = token_caller(auth, token(admin)?, "org-a").await?;
    seed_org_admin(harness, &owner.person_id).await?;
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    for (person, name) in people {
        let id = token_caller(auth, token(person)?, "org-a").await?.person_id;
        let path = format!("/namespaces/org-a/people/{id}");
        let request = (Method::PATCH, path.as_str());
        let body = json!({ "name": name });
        auth_json(
            &accounts,
            request,
            body,
            Some(token(admin)?),
            StatusCode::OK,
        )
        .await?;
    }
    Ok(())
}

// No call stores a refused name, so one is written directly.
async fn store_agent_name(harness: &AuthHarness, agent: &str, name: &str) -> Result<()> {
    let tx = harness.state.database.begin_write().await?;
    tx.execute(
        &Query::update()
            .table(Alias::new("agent"))
            .value(Alias::new("name"), name)
            .value(Alias::new("name_key"), name.to_lowercase())
            .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(agent)?))
            .to_owned(),
    )
    .await?;
    harness.state.database.commit_write(tx).await?;
    Ok(())
}

pub(super) async fn agent_org(
    db: &TestDatabase,
    people: &[&str],
) -> Result<(AuthHarness, AuthState, Parts)> {
    let harness = AuthHarness::new(db).await?;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, parts) = harness.apply_org(org, "org-a", people).await?;
    Ok((harness, auth, parts))
}

pub(super) async fn team_prompt(auth: &AuthState, person: &Value) -> Result<SpaceJoinPrompt> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let team =
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    Ok(get_space_join_prompt(&auth.library, &owner, &team.id).await?)
}

pub(super) async fn seed_joined_agent(
    auth: &AuthState,
    prompt: &SpaceJoinPrompt,
    tool: &Value,
    name: &str,
) -> Result<String> {
    let caller = agent_caller(auth, token(tool)?).await?;
    let input = JoinSpaceInput::builder()
        .name(name)
        .join_code(prompt.join_code.clone())
        .build();
    let joined = lorebay_auth::join_space(auth, &caller, input, None).await?;
    anyhow::ensure!(
        joined.join.as_deref() == Some("joined"),
        "fixture agent must join"
    );
    Ok(joined.agent.context("joined identity")?.id)
}

#[tokio::test]
async fn create_space_returns_agent_entitlement_refusal() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let (_, tool) = agent_sign_in(&auth, token(&alice)?, "Helper").await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("agent")?;
        let limited = harness.with_entitlements(&auth, Arc::new(JoinLimit::CreateSpace))?;
        let refused = lorebay_auth::create_space_for_agent(
            &limited,
            &agent,
            NewSpace::new("New space".into(), None)?,
            None,
        )
        .await
        .unwrap_err();
        let problem = Problem::from(refused);
        assert_eq!(problem.code.code, "test.join_limit");
        assert_eq!(problem.detail, "Ask your person about the space limit.");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_locks_tenant_before_sponsor_link() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Creator")).await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("creator")?;
        let held = hold_row(
            observer,
            "space_tenant",
            ("id", Uuid::parse_str(&agent.tenant_id)?),
            LockType::NoKeyUpdate,
        )
        .await?;
        let sponsor = Uuid::parse_str(&agent.person_id)?;
        let worker = auth.clone();
        let input = NewSpace::new("Ordered space".into(), None)?;
        let creating = tokio::spawn(async move {
            lorebay_auth::create_space_for_agent(&worker, &agent, input, None).await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
            q[0].contains("space_tenant") && q[0].contains("FOR NO KEY UPDATE")
        })
        .await?;
        assert!(
            super::helpers::probe_nowait(
                observer,
                "account_person",
                ("person_id", sponsor),
                LockType::NoKeyUpdate
            )
            .await?
        );
        held.rollback().await?;
        let (created, _) = timeout(Duration::from_secs(10), creating).await???;
        assert_eq!(created.space.name, "Ordered space");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_refuses_sponsor_demoted_while_write_waits() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        seed_org_admin(&harness, &owner.person_id).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let sponsor = token_caller(&auth, token(&bob)?, "org-a").await?;
        let path = format!("/namespaces/org-a/people/{}", sponsor.person_id);
        let mut accounts = auth.clone();
        accounts.people_source = lorebay_auth::PeopleSource::Accounts;
        set_org_person_role(&accounts, token(&alice)?, &path, "admin").await?;
        let tool = connection(&auth, token(&bob)?, "Creator").await?;
        join_agent_setup(&auth, token(&bob)?, (&tool, "Creator")).await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("creator")?;
        assert_eq!(agent.org_role, Some(OrgRole::Admin));

        let policy = Arc::new(TaskReadPolicy::default());
        policy.admin_only_create_space.store(true, Ordering::SeqCst);
        let worker = harness.state_with_policy(policy.clone())?;
        let input = NewSpace::new("Admin space".into(), None)?;
        let refused = if db.observer.is_some() {
            policy.hold_create_space.store(true, Ordering::SeqCst);
            let creating = tokio::spawn(async move {
                lorebay_auth::create_space_for_agent(&worker, &agent, input, None).await
            });
            timeout(
                Duration::from_secs(10),
                policy.entered_create_space.notified(),
            )
            .await?;
            set_org_person_role(&accounts, token(&alice)?, &path, "member").await?;
            policy.resume_create_space.notify_one();
            timeout(Duration::from_secs(10), creating).await??
        } else {
            set_org_person_role(&accounts, token(&alice)?, &path, "member").await?;
            lorebay_auth::create_space_for_agent(&worker, &agent, input, None).await
        };
        let problem = Problem::from(refused.unwrap_err());
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("access.role_not_allowed", 403, 1)
        );
        assert!(
            read_space(&auth.library, &sponsor, "admin-space")
                .await
                .is_err()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_names_agent_and_makes_person_owner() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let input = NewSpace::for_agent("春のキャンペーン".into(), None)?;
        let (created, ..) = create_named(&auth, &unnamed, input, None).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let space = read_space(&auth.library, &owner, &created.space.id).await?;
        assert_eq!(
            (space.name.as_str(), space.slug.as_str(), space.role),
            ("春のキャンペーン", "space", SpaceRole::Owner)
        );
        let named = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("caller")?;
        assert_eq!(named.agent.context("named agent")?.name, "Helper");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_creates_nothing_when_agent_name_is_taken() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "helper")).await?;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let waiting = match create_named_outcome(&auth, &unnamed, input, None).await? {
            lorebay_auth::CreateSpaceOutcome::Waiting(waiting) => *waiting,
            lorebay_auth::CreateSpaceOutcome::Created { .. } => anyhow::bail!("expected waiting"),
        };
        assert_eq!(waiting.outcome, "waiting");
        assert!(
            waiting
                .short_link
                .as_deref()
                .is_some_and(|link| link.contains("/c/")),
            "{waiting:?}"
        );
        let message = waiting.message.as_deref().context("message")?;
        assert!(message.contains("Nothing was created."), "{message}");
        assert!(message.contains("read your spaces first"), "{message}");
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        assert!(read_space(&auth.library, &owner, "second").await.is_err());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_leaves_no_agent_when_new_agent_is_held() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        auth.library = join_hold_state(&harness, &owner.person_id, None, "Waits.")?;
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let input = NewSpace::new("Held".into(), None)?;
        let refused = create_named(&auth, &unnamed, input, None).await;
        assert!(matches!(
            refused,
            Err(NamedAgentError::Space(
                SpaceAccessError::AgentJoinWaiting { .. }
            ))
        ));
        let caller = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("caller")?;
        assert_eq!(caller.agent, None);
        assert!(read_space(&auth.library, &owner, "held").await.is_err());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_answers_its_key_again() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let key = lorebay_auth::named_space_key(
            &unnamed,
            &json!({"name":"Campaign"}),
            lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
                .context("UUIDv7")?,
            lorebay_http::RouteCall::builder()
                .method("tools/call")
                .route("create_space")
                .tenant_id(Some(Uuid::parse_str(&unnamed.tenant_id)?))
                .build(),
            auth.clock.now(),
        )?;
        let input = NewSpace::new("Campaign".into(), None)?;
        let (first, ..) = create_named(&auth, &unnamed, input.clone(), Some(key.clone())).await?;
        let (again, ..) = create_named(&auth, &unnamed, input, Some(key)).await?;
        assert_eq!((again.space.id, again.existing), (first.space.id, false));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_replay_with_different_agent_refuses_key_reused() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let (alpha, beta) = share_connection(&auth, ("alice", &tool), &prompt).await?;
        let base = verified(&auth, token(&tool)?).await?.library_caller();
        let alpha_caller = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: alpha,
                name: "Alpha".into(),
            }),
            ..base.clone()
        };
        let beta_caller = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: beta,
                name: "Beta".into(),
            }),
            ..base.clone()
        };
        let key = lorebay_auth::named_space_key(
            &base,
            &json!({"name":"Campaign"}),
            lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
                .context("UUIDv7")?,
            lorebay_http::RouteCall::builder()
                .method("tools/call")
                .route("create_space")
                .tenant_id(Some(Uuid::parse_str(&base.tenant_id)?))
                .build(),
            auth.clock.now(),
        )?;
        let input = NewSpace::new("Campaign".into(), None)?;
        lorebay_auth::create_space_without_agent_name(
            &auth,
            &alpha_caller,
            input.clone(),
            Some(key.clone()),
        )
        .await?;
        let refused =
            lorebay_auth::create_space_without_agent_name(&auth, &beta_caller, input, Some(key))
                .await;
        assert!(matches!(
            refused,
            Err(NamedAgentError::Idempotency(
                lorebay_http::IdempotencyError::KeyReused
            ))
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_without_agent_name_refuses_disconnected_selected_agent() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let (alpha, _) = share_connection(&auth, ("alice", &tool), &prompt).await?;
        let sponsor = verified(&auth, token(&alice)?).await?;
        lorebay_auth::disconnect_agent(&auth, &sponsor, &alpha, true).await?;
        let alpha_caller = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: alpha,
                name: "Alpha".into(),
            }),
            ..verified(&auth, token(&tool)?).await?.library_caller()
        };
        let input = NewSpace::new("Campaign".into(), None)?;
        let refused =
            lorebay_auth::create_space_without_agent_name(&auth, &alpha_caller, input, None).await;
        assert!(
            matches!(
                refused,
                Err(NamedAgentError::Caller(CallerError::AgentDisconnected(_)))
            ),
            "{refused:?}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_returns_existing_space_when_name_repeats() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Creator")).await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("creator")?;
        let input = NewSpace::new("Campaign".into(), None)?;
        let (first, _) =
            lorebay_auth::create_space_for_agent(&auth, &agent, input.clone(), None).await?;
        let (again, _) = lorebay_auth::create_space_for_agent(&auth, &agent, input, None).await?;
        assert_eq!((again.space.id, again.existing), (first.space.id, true));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_refuses_other_name_when_space_exists() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Creator")).await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("creator")?;
        let input = NewSpace::new("Campaign".into(), None)?;
        lorebay_auth::create_space_for_agent(&auth, &agent, input.clone(), None).await?;
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let refused = create_named(&auth, &unnamed, input, None).await;
        assert!(matches!(refused, Err(NamedAgentError::SignInHasAgent(_))));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_refuses_existing_space_when_agent_join_is_refused() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Creator")).await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("creator")?;
        let input = NewSpace::new("Campaign".into(), None)?;
        lorebay_auth::create_space_for_agent(&auth, &agent, input.clone(), None).await?;
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::Join))?;
        let refused = lorebay_auth::create_space_for_agent(&limited, &agent, input, None).await;
        assert!(matches!(
            refused,
            Err(NamedAgentError::Caller(CallerError::Refused(_)))
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_answers_departure_notice_after_refusing_other_case() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Helper")).await?;
        let named = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("caller")?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let space = format!("agent-setup-{}", owner.person_id);
        lorebay_core::remove_agent(&auth.library, &owner, &space, named.agent()?, true).await?;
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let other = input.clone();
        let refused =
            lorebay_auth::create_space_as_named(&auth, &unnamed, "helper", other, None).await;
        assert!(refused.is_err());
        let (_, _, notice) = create_named(&auth, &unnamed, input, None).await?;
        let notice = notice.context("create notice")?;
        assert!(notice.contains("Helper was removed from"), "{notice}");
        assert!(notice.ends_with("can let it back in."), "{notice}");
        let after = start(&auth, token(&tool)?, "").await?;
        assert!(after.get("notice").is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_keeps_disconnected_agent_disconnected() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::Join))?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let status = StatusCode::PAYMENT_REQUIRED;
        join_new_agent(&limited, token(&first)?, target, "Helper", status).await?;
        let agents = (Method::GET, "/namespaces/org-a/agents");
        let person = Some(token(&alice)?);
        let listed = auth_json(&auth, agents.clone(), Value::Null, person, StatusCode::OK).await?;
        let helper = listed["items"][0]["id"].as_str().context("refused agent")?;
        let sponsor = verified(&auth, token(&alice)?).await?;
        lorebay_auth::disconnect_agent(&auth, &sponsor, helper, true).await?;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let outcome = create_named_outcome(&auth, &unnamed, input, None).await?;
        assert!(matches!(
            outcome,
            lorebay_auth::CreateSpaceOutcome::Waiting(_)
        ));
        let listed = auth_json(&auth, agents, Value::Null, person, StatusCode::OK).await?;
        assert_eq!(listed["items"][0]["state"], "disconnected", "{listed}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_leaves_refused_agent_when_tool_name_differs_in_bracket() -> Result<()>
{
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Claude Code").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::Join))?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let status = StatusCode::PAYMENT_REQUIRED;
        join_new_agent(&limited, token(&first)?, target, "Helper", status).await?;
        let second = connection(&auth, token(&alice)?, "Claude Code (x)").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let outcome = create_named_outcome(&auth, &unnamed, input, None).await?;
        assert!(matches!(
            outcome,
            lorebay_auth::CreateSpaceOutcome::Waiting(_)
        ));
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        assert!(read_space(&auth.library, &owner, "second").await.is_err());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_refuses_name_of_another_agent_than_selected() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Alpha")).await?;
        let alpha = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("alpha")?;
        let prompt = team_prompt(&auth, &alice).await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let status = StatusCode::ACCEPTED;
        let waiting = join_new_agent(&auth, token(&tool)?, target, "Beta", status).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let confirmed = confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        let beta = confirmed["join"]["agent"]["id"].as_str().context("beta")?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        lorebay_core::remove_agent(&auth.library, &owner, &prompt.space.id, beta, true).await?;
        let input = NewSpace::new("Campaign".into(), None)?;
        let other = input.clone();
        let refused = lorebay_auth::create_space_as_named(&auth, &alpha, "Beta", other, None).await;
        assert!(matches!(refused, Err(NamedAgentError::AgentsDisagree)));
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let lorebay_auth::CreateSpaceOutcome::Created { notice, .. } =
            lorebay_auth::create_space_as_named(&auth, &unnamed, "Beta", input, None).await?
        else {
            anyhow::bail!("expected created space");
        };
        assert!(notice.is_some());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_as_named_refuses_persons_name_as_join_does() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&tool)?).await?.library_caller();
        let input = NewSpace::new("Campaign".into(), None)?;
        let refused =
            lorebay_auth::create_space_as_named(&auth, &unnamed, "alice", input, None).await;
        assert!(matches!(refused, Err(NamedAgentError::InvalidName(_))));
        Ok(())
    })
    .await
}

/// A create by a sign-in that names its agent Helper.
async fn create_named_outcome(
    auth: &AuthState,
    caller: &Caller,
    input: NewSpace,
    keyed: Option<lorebay_http::KeyedWrite>,
) -> Result<lorebay_auth::CreateSpaceOutcome, NamedAgentError> {
    lorebay_auth::create_space_as_named(auth, caller, "Helper", input, keyed).await
}

async fn create_named(
    auth: &AuthState,
    caller: &Caller,
    input: NewSpace,
    keyed: Option<lorebay_http::KeyedWrite>,
) -> Result<(CreatedAgentSpace, Caller, Option<String>), NamedAgentError> {
    match create_named_outcome(auth, caller, input, keyed).await? {
        lorebay_auth::CreateSpaceOutcome::Created {
            space,
            caller,
            notice,
        } => Ok((*space, *caller, notice)),
        lorebay_auth::CreateSpaceOutcome::Waiting(waiting) => {
            Err(anyhow::anyhow!("unexpected waiting hand-off: {waiting:?}").into())
        }
    }
}

#[tokio::test]
async fn create_space_second_sign_in_confirm_attaches_without_joining_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "Helper")).await?;
        let existing_id = resolve_agent(&parts, token(&first)?)
            .await?
            .context("first caller")?
            .agent
            .context("first agent")?
            .id;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
            create_named_outcome(&auth, &unnamed, input, None).await?
        else {
            anyhow::bail!("expected waiting hand-off");
        };
        let repeated =
            create_named_outcome(&auth, &unnamed, NewSpace::new("Third".into(), None)?, None)
                .await?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(again) = repeated else {
            anyhow::bail!("expected repeated waiting hand-off");
        };
        assert_eq!(again.short_link, waiting.short_link);
        let browser = create_browser_session(&auth, "alice").await?;
        let link = waiting.short_link.as_deref().context("short_link")?;
        let token_str = link.rsplit('/').next().context("token")?;
        let confirmed = lorebay_auth::decide_hand_off(
            &auth,
            &verified(&auth, token(&browser)?).await?,
            token_str,
            true,
        )
        .await?;
        assert_eq!(confirmed.outcome, "done");
        assert!(confirmed.admission.is_none(), "{confirmed:?}");
        assert_eq!(confirmed.agent.context("agent")?.id, existing_id);
        let caller = resolve_agent(&parts, token(&second)?)
            .await?
            .context("caller")?;
        assert_eq!(caller.agent.context("attached agent")?.id, existing_id);
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        assert!(read_space(&auth.library, &owner, "second").await.is_err());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_second_sign_in_cancel_changes_nothing() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "Helper")).await?;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
            create_named_outcome(&auth, &unnamed, input, None).await?
        else {
            anyhow::bail!("expected waiting hand-off");
        };
        let browser = create_browser_session(&auth, "alice").await?;
        let link = waiting.short_link.as_deref().context("short_link")?;
        let token_str = link.rsplit('/').next().context("token")?;
        let canceled = lorebay_auth::decide_hand_off(
            &auth,
            &verified(&auth, token(&browser)?).await?,
            token_str,
            false,
        )
        .await?;
        assert_eq!(canceled.outcome, "canceled");
        let caller = resolve_agent(&parts, token(&second)?)
            .await?
            .context("caller")?;
        assert_eq!(caller.agent, None);
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        assert!(read_space(&auth.library, &owner, "second").await.is_err());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_second_sign_in_other_person_cannot_open_or_confirm() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "eve"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "Helper")).await?;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
            create_named_outcome(&auth, &unnamed, input, None).await?
        else {
            anyhow::bail!("expected waiting hand-off");
        };
        let eve_browser = create_browser_session(&auth, "eve").await?;
        let link = waiting.short_link.as_deref().context("short_link")?;
        let token_str = link.rsplit('/').next().context("token")?;
        let open = auth_request(
            &auth,
            Method::GET,
            &format!("/namespaces/org-a/links/{token_str}"),
            Value::Null,
            Some(token(&eve_browser)?),
        )
        .await?;
        assert_eq!(open.status(), StatusCode::NOT_FOUND);
        let eve_caller = verified(&auth, token(&eve_browser)?).await?;
        let confirm = lorebay_auth::decide_hand_off(&auth, &eve_caller, token_str, true).await;
        assert!(matches!(confirm, Err(NamedAgentError::NotFound)));
        Ok(())
    })
    .await
}

fn named_space_key_for(
    auth: &AuthState,
    unnamed: &Caller,
    name: &str,
) -> Result<lorebay_http::KeyedWrite> {
    Ok(lorebay_auth::named_space_key(
        unnamed,
        &json!({"name": name}),
        lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
            .context("UUIDv7")?,
        lorebay_http::RouteCall::builder()
            .method("tools/call")
            .route("create_space")
            .tenant_id(Some(Uuid::parse_str(&unnamed.tenant_id)?))
            .build(),
        auth.clock.now(),
    )?)
}

#[tokio::test]
async fn create_space_second_sign_in_keyed_repeat_after_confirm_creates_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "Helper")).await?;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let key = named_space_key_for(&auth, &unnamed, "Second")?;
        let input = NewSpace::new("Second".into(), None)?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
            create_named_outcome(&auth, &unnamed, input.clone(), Some(key.clone())).await?
        else {
            anyhow::bail!("expected waiting hand-off");
        };
        let browser = create_browser_session(&auth, "alice").await?;
        let token_str = waiting
            .short_link
            .as_deref()
            .and_then(|link| link.rsplit('/').next())
            .context("token")?;
        let sponsor = verified(&auth, token(&browser)?).await?;
        lorebay_auth::decide_hand_off(&auth, &sponsor, token_str, true).await?;
        let (created, ..) = create_named(&auth, &unnamed, input, Some(key)).await?;
        assert_eq!(created.space.name, "Second");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_second_sign_in_keyed_repeat_after_lapse_returns_new_link() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Creator").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "Helper")).await?;
        let second = connection(&auth, token(&alice)?, "Creator").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let key = named_space_key_for(&auth, &unnamed, "Second")?;
        let input = NewSpace::new("Second".into(), None)?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
            create_named_outcome(&auth, &unnamed, input.clone(), Some(key.clone())).await?
        else {
            anyhow::bail!("expected waiting hand-off");
        };
        harness
            .clock
            .set(auth.clock.now() + Duration::from_secs(601));
        let lorebay_auth::CreateSpaceOutcome::Waiting(renewed) =
            create_named_outcome(&auth, &unnamed, input.clone(), Some(key.clone())).await?
        else {
            anyhow::bail!("expected renewed waiting hand-off");
        };
        assert_ne!(renewed.short_link, waiting.short_link);
        assert!(
            renewed
                .short_link
                .as_deref()
                .is_some_and(|l| l.contains("/c/"))
        );
        let browser = create_browser_session(&auth, "alice").await?;
        let token_str = renewed
            .short_link
            .as_deref()
            .and_then(|link| link.rsplit('/').next())
            .context("token")?;
        let sponsor = verified(&auth, token(&browser)?).await?;
        lorebay_auth::decide_hand_off(&auth, &sponsor, token_str, true).await?;
        let (created, ..) = create_named(&auth, &unnamed, input.clone(), Some(key.clone())).await?;
        let (replayed, ..) = create_named(&auth, &unnamed, input, Some(key)).await?;
        assert_eq!(created.space.name, "Second");
        assert_eq!(
            (replayed.space.id, replayed.existing),
            (created.space.id, false)
        );
        Ok(())
    })
    .await
}

struct RefuseJoinWrite;

impl CallerPolicy for RefuseJoinWrite {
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
        let refuse = matches!(
            call.operation,
            CallOperation::Write(lorebay_core::WriteOperation::JoinSpace)
        );
        Box::pin(async move { Ok(join_limit_answer(refuse)) })
    }
}

async fn assert_first_agent_state(
    auth: &AuthState,
    alice: &Value,
    state: &str,
    has_refusal: bool,
) -> Result<()> {
    let listed = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/agents"),
        Value::Null,
        Some(token(alice)?),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(listed["items"][0]["state"], state, "{listed}");
    assert_eq!(
        listed["items"][0]["refusal"].is_string(),
        has_refusal,
        "{listed}"
    );
    Ok(())
}

#[tokio::test]
async fn rename_prompt_field_error_follows_request() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let path = "/namespaces/org-a/agents/alpha/prompt?kind=rename";
        let request = (Method::GET, path);
        let bearer = Some(token(&alice)?);
        let asked = [("accept-language", "qaa")];

        let response =
            auth_request_with_headers(&auth, request, Value::Null, bearer, &asked).await?;

        let body = response_json(response, StatusCode::UNPROCESSABLE_ENTITY).await?;
        assert_eq!(
            body["errors"][0]["detail"], "[qaa] Give the agent's new name.",
            "{body}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn refused_join_shows_host_reason_code_and_values() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::Join))?;
        let tool = connection(&auth, token(&alice)?, "Claude Code").await?;
        let status = StatusCode::PAYMENT_REQUIRED;
        join(&limited, token(&tool)?, target, "Claude Code", status).await?;
        let request = (Method::GET, "/namespaces/org-a/agents");
        let bearer = Some(token(&alice)?);

        let listed = auth_json(&auth, request, Value::Null, bearer, StatusCode::OK).await?;

        let agent = &listed["items"][0];
        assert_eq!(agent["refusal_code"], "test.join_limit", "{listed}");
        assert_eq!(agent["refusal_values"], json!({}), "{listed}");
        assert_eq!(agent["refusal"], "This Host limits joining.", "{listed}");
        Ok(())
    })
    .await
}

async fn open_refused_second_sign_in(
    auth: &AuthState,
    limited: &AuthState,
    alice: &Value,
) -> Result<(Value, Value, String)> {
    let first = connection(auth, token(alice)?, "Claude Code").await?;
    let prompt = team_prompt(auth, alice).await?;
    let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
    join_new_agent(
        limited,
        token(&first)?,
        target,
        "Helper",
        StatusCode::PAYMENT_REQUIRED,
    )
    .await?;
    let second = connection(auth, token(alice)?, "Claude Code (x)").await?;
    let unnamed = verified(auth, token(&second)?).await?.library_caller();
    let input = NewSpace::new("Second".into(), None)?;
    let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
        create_named_outcome(auth, &unnamed, input, None).await?
    else {
        anyhow::bail!("expected waiting hand-off");
    };
    let browser = create_browser_session(auth, "alice").await?;
    let token_str = waiting
        .short_link
        .as_deref()
        .and_then(|link| link.rsplit('/').next())
        .context("token")?
        .to_owned();
    Ok((second, browser, token_str))
}

#[tokio::test]
async fn create_space_second_sign_in_confirm_respects_caller_policy_refusal() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::Join))?;
        let (second, browser, token_str) =
            open_refused_second_sign_in(&auth, &limited, &alice).await?;
        let refused_auth = harness.with_policy(&auth, Arc::new(RefuseJoinWrite))?;
        let sponsor = verified(&refused_auth, token(&browser)?).await?;
        let confirm =
            lorebay_auth::decide_hand_off(&refused_auth, &sponsor, &token_str, true).await;
        assert!(matches!(
            confirm,
            Err(NamedAgentError::Caller(CallerError::Refused(_)))
        ));
        let caller = resolve_agent(&parts, token(&second)?)
            .await?
            .context("caller")?;
        assert_eq!(caller.agent, None);
        assert_first_agent_state(&auth, &alice, "refused", true).await?;

        // Confirming under JoinLimit::Join attaches the sign-in without clearing the refusal.
        let sponsor = verified(&limited, token(&browser)?).await?;
        lorebay_auth::decide_hand_off(&limited, &sponsor, &token_str, true).await?;
        assert_first_agent_state(&auth, &alice, "refused", true).await?;
        let attached = resolve_agent(&parts, token(&second)?)
            .await?
            .context("attached caller")?;
        let still_refused = lorebay_auth::create_space_for_agent(
            &limited,
            &attached,
            NewSpace::new("Later".into(), None)?,
            None,
        )
        .await;
        assert!(matches!(
            still_refused,
            Err(NamedAgentError::Caller(CallerError::Refused(_)))
        ));
        // Lifting the limit and creating via create_space_for_agent clears the refusal.
        lorebay_auth::create_space_for_agent(
            &auth,
            &attached,
            NewSpace::new("Later".into(), None)?,
            None,
        )
        .await?;
        assert_first_agent_state(&auth, &alice, "connected", false).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_space_second_sign_in_keyed_confirm_replay_skips_entitlements() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let first = connection(&auth, token(&alice)?, "Claude Code").await?;
        join_agent_setup(&auth, token(&alice)?, (&first, "Helper")).await?;
        let second = connection(&auth, token(&alice)?, "Claude Code (x)").await?;
        let unnamed = verified(&auth, token(&second)?).await?.library_caller();
        let input = NewSpace::new("Second".into(), None)?;
        let lorebay_auth::CreateSpaceOutcome::Waiting(waiting) =
            create_named_outcome(&auth, &unnamed, input, None).await?
        else {
            anyhow::bail!("expected waiting hand-off");
        };
        let token_str = waiting
            .short_link
            .as_deref()
            .and_then(|link| link.rsplit('/').next())
            .context("token")?;
        let browser = create_browser_session(&auth, "alice").await?;
        let key = Uuid::now_v7().to_string();
        let body = json!({"request": token_str, "decision": "connect", "posts": false});
        let ok = post_keyed_json(
            &auth,
            "/namespaces/org-a/sign-ins",
            body.clone(),
            (token(&browser)?, &key),
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(ok["join"]["outcome"], "done");
        let entitlement_only = harness.with_entitlements(&auth, Arc::new(JoinLimit::Join))?;
        let replayed = post_keyed_json(
            &entitlement_only,
            "/namespaces/org-a/sign-ins",
            body.clone(),
            (token(&browser)?, &key),
            StatusCode::CREATED,
        )
        .await?;
        assert_eq!(replayed["join"]["outcome"], "done");
        let refused_auth = harness.with_policy(&auth, Arc::new(RefuseJoinWrite))?;
        let refused = post_keyed_json(
            &refused_auth,
            "/namespaces/org-a/sign-ins",
            body,
            (token(&browser)?, &key),
            StatusCode::PAYMENT_REQUIRED,
        )
        .await?;
        assert_eq!(refused["code"], "test.join_limit");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_writes_refuse_ended_connection() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Creator").await?;
        let bearer = token(&tool)?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Creator")).await?;
        let raw = agent_caller(&auth, bearer).await?;
        let agent = resolve_agent(&parts, bearer).await?.context("creator")?;
        let id = agent.agent()?;
        lorebay_auth::disconnect_agent(&auth, &verified(&auth, token(&alice)?).await?, id, true)
            .await?;
        let at = disconnected_clock_utc(&auth, token(&alice)?, id).await?;
        assert_write_refusals(
            &auth,
            (&agent, &raw),
            ("agent_sign_in.ended", 401, 3),
            &format!("alice disconnected Creator from org-a at {at}. To come back, alice reconnects Lorebay in this tool, then pastes a join prompt."),
        )
        .await
    })
    .await
}

#[tokio::test]
async fn agent_writes_refuse_disconnected_identity_on_live_connection() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Shared tool").await?;
        let bearer = token(&tool)?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "First").await?;
        let agent = resolve_agent(&parts, bearer).await?.context("first agent")?;
        let pending = join_new_agent(
            &auth, bearer, (&prompt.space.id, &prompt.join_code), "Second", StatusCode::ACCEPTED,
        ).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let second = confirm(&auth, token(&browser)?, &pending, "connect").await?;
        let raw = agent_caller(&auth, bearer).await?;
        let second_id = second["join"]["agent"]["id"].as_str().context("second agent")?;
        lorebay_auth::bind_agent_session(&auth, &raw, second_id, None).await?;
        lorebay_auth::disconnect_agent(&auth, &verified(&auth, token(&alice)?).await?, &id, true)
            .await?;
        let at = disconnected_clock_utc(&auth, token(&alice)?, &id).await?;
        assert_write_refusals(
            &auth,
            (&agent, &raw),
            ("agent.disconnected", 403, 3),
            &format!("alice disconnected First from org-a at {at}. To come back, alice pastes a join prompt into this chat."),
        )
        .await?;
        assert_eq!(start(&auth, bearer, "").await?["agent"]["id"], second_id);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ask_request_is_refused_when_disconnect_commits_before_its_lock() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Asker").await?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "First").await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("agent")?;
        let library = join_hold_state(&harness, &agent.person_id, None, "Held")?;
        let ask = AskHostRequest {
            kind: "test.host_join".into(),
            space: None,
            to: agent.person_id.clone(),
            target: None,
            words: HostRequestWords::Approval {
                action: "Invite one person".into(),
                values: Vec::new(),
                meanwhile: None,
            },
            task_id: None,
            blocking: None,
        };
        // Stops the disconnect once it holds the sponsor's link and before it commits.
        let row = ("id", Uuid::parse_str(&id)?);
        let held = hold_row(observer, "agent", row, LockType::Update).await?;
        let (worker, sponsor) = (auth.clone(), verified(&auth, token(&alice)?).await?);
        let leaving = tokio::spawn(async move {
            lorebay_auth::disconnect_agent(&worker, &sponsor, &id, true).await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 1, |_| true).await?;
        let asking = tokio::spawn(async move {
            library
                .run_write(async |w| ask_request(w, &agent, ask).await)
                .await
        });
        wait_for_database_lock_waiters(auth.database.connection(), 2, |q| {
            q.iter().any(|query| query.contains("account_person"))
        })
        .await?;
        held.rollback().await?;
        timeout(Duration::from_secs(10), leaving).await???;
        let asked = timeout(Duration::from_secs(10), asking).await??;
        assert_eq!(asked.unwrap_err().code(), "agent.disconnected");
        Ok(())
    })
    .await
}

async fn assert_write_refusals(
    auth: &AuthState,
    (agent, raw): (&Caller, &AgentCaller),
    code: (&str, u16, u8),
    detail: &str,
) -> Result<()> {
    let create = lorebay_auth::create_space_for_agent(
        auth,
        agent,
        NewSpace::new("Refused space".into(), None)?,
        None,
    )
    .await
    .err()
    .context("agent write must be refused")?;
    let bind = lorebay_auth::bind_agent_session(auth, raw, agent.agent()?, None)
        .await
        .err()
        .context("agent write must be refused")?;
    for problem in [Problem::from(create), Problem::from(bind)] {
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            code
        );
        assert_eq!(problem.detail, detail);
    }
    Ok(())
}

#[tokio::test]
async fn create_space_locks_ended_and_live_sign_ins_in_id_order() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let resolver = lorebay_auth::caller_resolver(&parts, lorebay_auth::WEB_API_SURFACE)?;
        let (low, high, ended) =
            seed_ordered_ended_and_live_sign_in(&auth, &resolver, &prompt, &alice).await?;
        let held = hold_row(observer, "agent_sign_in", ("id", low), LockType::Update).await?;
        let worker = auth.clone();
        let input = NewSpace::new("Ordered space".into(), None)?;
        let creating = tokio::spawn(async move {
            lorebay_auth::create_space_for_agent(&worker, &ended, input, None).await
        });
        // PostgreSQL cuts this query's text before its ORDER BY; the probe below proves the order.
        wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
            q[0].starts_with("SELECT \"agent_sign_in\".")
        })
        .await?;
        assert!(
            super::helpers::probe_nowait(observer, "agent_sign_in", ("id", high), LockType::Update)
                .await?
        );
        held.rollback().await?;
        assert_eq!(
            problem_code(
                timeout(Duration::from_secs(10), creating)
                    .await??
                    .unwrap_err()
            ),
            "agent_sign_in.ended"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_writes_refuse_removed_sponsor() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        seed_org_admin(&harness, &owner.person_id).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let tool = connection(&auth, token(&bob)?, "Bob tool").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Bob agent").await?;
        let raw = agent_caller(&auth, token(&tool)?).await?;
        let agent = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("Bob agent")?;
        remove_org_sponsor(&auth, token(&alice)?, &agent.person_id).await?;
        let host_calls = Arc::new(AtomicUsize::new(0));
        let observed =
            harness.with_policy(&auth, Arc::new(JoinLimit::Observe(host_calls.clone())))?;
        let input = JoinSpaceInput::builder()
            .name("Bob agent")
            .join_code(prompt.join_code)
            .build();
        let denied_join = lorebay_auth::join_space(&observed, &raw, input, None)
            .await
            .unwrap_err();
        let denied_create = lorebay_auth::create_space_for_agent(
            &auth,
            &agent,
            NewSpace::new("Refused space".into(), None)?,
            None,
        )
        .await
        .unwrap_err();
        let denied_bind = lorebay_auth::bind_agent_session(&auth, &raw, agent.agent()?, None)
            .await
            .unwrap_err();
        for denied in [denied_join, denied_create, denied_bind] {
            let problem = Problem::from(denied);
            assert_eq!(
                (
                    problem.code.code,
                    problem.code.status,
                    problem.code.exit_code
                ),
                ("agent_sign_in.ended", 401, 3)
            );
            assert!(
                problem.detail.english().contains("bob was removed from"),
                "{problem:?}"
            );
        }
        assert_eq!(host_calls.load(Ordering::SeqCst), 0);
        Ok(())
    })
    .await
}

async fn remove_org_sponsor(auth: &AuthState, actor: &str, sponsor: &str) -> Result<()> {
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    auth_json(
        &accounts,
        (
            Method::DELETE,
            &format!("/namespaces/org-a/people/{}", sponsor),
        ),
        json!({"confirm":true}),
        Some(actor),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn disconnected_clock_utc(
    auth: &lorebay_auth::AuthState,
    person_token: &str,
    agent_id: &str,
) -> Result<String> {
    let agent = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/agents/{agent_id}"),
            Value::Null,
            Some(person_token),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let at = agent["disconnected"]["at"]
        .as_str()
        .context("agent disconnection time")?;
    let at = DateTime::parse_from_rfc3339(at)?.with_timezone(&Utc);
    Ok(at.format("%-I:%M %p UTC").to_string())
}

async fn seed_ordered_ended_and_live_sign_in(
    auth: &lorebay_auth::AuthState,
    resolver: &Arc<dyn lorebay_core::CallerResolver>,
    prompt: &SpaceJoinPrompt,
    alice: &Value,
) -> Result<(Uuid, Uuid, Caller)> {
    let conn_1 = connection(auth, token(alice)?, "Ordered A").await?;
    let conn_2 = connection(auth, token(alice)?, "Ordered B").await?;
    let (conn_a, conn_b) =
        if super::helpers::token_sid(&conn_1)? < super::helpers::token_sid(&conn_2)? {
            (conn_1, conn_2)
        } else {
            (conn_2, conn_1)
        };
    let (sid_a, sid_b) = (
        super::helpers::token_sid(&conn_a)?,
        super::helpers::token_sid(&conn_b)?,
    );
    let joined_a = join(
        auth,
        token(&conn_a)?,
        (&prompt.space.id, &prompt.join_code),
        "Ordered A",
        StatusCode::OK,
    )
    .await?;
    let agent_a_id = joined_a["agent"]["id"]
        .as_str()
        .context("ordered agent A")?
        .to_owned();
    join(
        auth,
        token(&conn_b)?,
        (&prompt.space.id, &prompt.join_code),
        "Ordered B",
        StatusCode::OK,
    )
    .await?;
    let caller_a = agent_caller(auth, token(&conn_a)?).await?;
    let stale_a_selected = resolver
        .select_agent(
            &VerifiedCaller::Agent(caller_a).library_caller(),
            Some(&agent_a_id),
            None,
        )
        .await?;
    let alice_verified = verified(auth, token(alice)?).await?;
    lorebay_auth::disconnect_agent(auth, &alice_verified, &agent_a_id, true).await?;
    Ok((sid_a, sid_b, stale_a_selected))
}

async fn team_requiring_lead(auth: &AuthState, owner: &Caller) -> Result<SpaceJoinPrompt> {
    let team = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Team".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    Ok(get_space_join_prompt(&auth.library, owner, &team.id).await?)
}

async fn held_team(
    harness: &AuthHarness,
    auth: &mut AuthState,
    (owner, host): (&Caller, &Caller),
) -> Result<SpaceJoinPrompt> {
    let prompt = team_requiring_lead(auth, owner).await?;
    auth.library = join_hold_state(
        harness,
        &host.person_id,
        Some(&prompt.space.id),
        "Alpha waits for an owner or admin of Team and bob to OK it.",
    )?;
    Ok(prompt)
}

#[tokio::test]
async fn session_start_and_claim_renewal_are_refused_when_held_join_was_withdrawn() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, parts) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let space = prompt.space.id.as_str();
        let task = another_agents_task(&auth, &parts, &alice, &prompt).await?;
        auth.library = join_hold_state(&harness, &host.person_id, Some(space), "Bob must OK it.")?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let code = (space, prompt.join_code.as_str());
        let pending = join(&auth, token(&tool)?, code, "Echo", StatusCode::ACCEPTED).await?;
        let agent = pending["agent"]["id"].as_str().context("agent ID")?;
        let request = Uuid::parse_str(&agent_host_request(&auth.library, &host, agent).await?)?;
        auth.library
            .run_retrying_write(async |write| {
                let reason = lorebay_core::HostReason {
                    code: "plan_ended",
                    words: lorebay_messages::message!(messages, "plan-ended"),
                };
                lorebay_core::withdraw_host_request(write, &owner.tenant_id, request, reason).await
            })
            .await?;

        let started = call_session_start(&auth, &tool).await?;
        let started = response_json(started, StatusCode::FORBIDDEN).await?;
        assert_eq!(started["code"], "agent.declined");
        assert_claim_renewal_declined(&auth, &tool, &task).await
    })
    .await
}

async fn another_agents_task(
    auth: &AuthState,
    parts: &Parts,
    person: &Value,
    prompt: &SpaceJoinPrompt,
) -> Result<String> {
    let tool = connection(auth, token(person)?, "Creator").await?;
    seed_joined_agent(auth, prompt, &tool, "Moss").await?;
    let space = prompt.space.id.as_str();
    let agent = resolve_agent(parts, token(&tool)?).await?.context("Moss")?;
    let title: lorebay_core::TaskTitle = "Held task".to_owned().try_into()?;
    let task = auth
        .library
        .run_write(async |write| lorebay_core::create_task(write, &agent, space, title).await)
        .await?;
    Ok(task.task_id.expose().to_owned())
}

async fn assert_claim_renewal_declined(auth: &AuthState, tool: &Value, task: &str) -> Result<()> {
    let path = "/namespaces/org-a/sign-ins/current/renewal-token";
    let bearer = Some(token(tool)?);
    let minted = auth_json(
        auth,
        (Method::POST, path),
        json!({}),
        bearer,
        StatusCode::OK,
    )
    .await?;
    let renewal = minted["renewal_token"].as_str().context("renewal token")?;
    let path = "/namespaces/org-a/sign-ins/current/claim-renewals";
    let body = json!({"task_id": task, "session_id": "held-session"});
    let refused = auth_json(
        auth,
        (Method::POST, path),
        body,
        Some(renewal),
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(refused["code"], "agent.declined");
    Ok(())
}

#[tokio::test]
async fn pending_join_requires_lead_and_host_before_admission() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = held_team(&harness, &mut auth, (&owner, &host)).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let bearer = token(&tool)?;
        let pending = join(
            &auth,
            bearer,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let alpha = pending["agent"]["id"].as_str().context("agent ID")?;
        assert_eq!(pending["join"], "pending");
        let waiting = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: alpha.into(),
                name: "Alpha".into(),
            }),
            ..verified(&auth, bearer).await?.library_caller()
        };
        let request = agent_host_request(&auth.library, &host, alpha).await?;
        let approved = decide(&auth, "alice", alpha, &prompt.space.id, "ok").await?;
        assert_eq!(approved["agent"]["connection"], "waiting_for_ok");
        assert_eq!(
            read_space(&auth.library, &waiting, &prompt.space.id)
                .await
                .unwrap_err()
                .code(),
            "agent.join_waiting"
        );
        approve_host_request(&auth.library, &host, &request).await?;
        assert_eq!(
            start(&auth, bearer, "").await?["spaces"][0]["role"],
            "viewer"
        );
        assert_admission_events(&auth, Uuid::parse_str(&prompt.space.id)?).await
    })
    .await
}

#[tokio::test]
async fn disconnect_agent_answers_no_spaces_when_agent_is_named() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let alpha = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let answer = post_keyed_json(
            &auth,
            "/namespaces/org-a/agents/alpha/disconnect",
            json!({"confirm":true}),
            (token(&alice)?, &Uuid::now_v7().to_string()),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(answer["agent"]["id"], alpha);
        assert_eq!(answer["agent"]["connection"], "disconnected");
        assert_eq!(answer["agent"]["spaces"], json!([]));
        assert_eq!(answer["agent"]["private_spaces"], 0);
        assert_eq!(answer["agent"]["sign_ins"], json!([]));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn decline_agent_counts_only_private_spaces_reader_cannot_find() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let sponsor = token_caller(&auth, token(&alice)?, "org-a").await?;
        let lead = token_caller(&auth, token(&bob)?, "org-a").await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let private =
            NewSpace::new("Private room".into(), None)?.with_visibility(SpaceVisibility::Private);
        let open = NewSpace::new("Open room".into(), None)?;
        let mut alpha = String::new();
        for space in [private, open] {
            let space = create_space_as_owner(&auth.library, &sponsor, space).await?;
            let prompt = get_space_join_prompt(&auth.library, &sponsor, &space.id).await?;
            alpha = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        }
        let team = team_requiring_lead(&auth, &lead).await?;
        lorebay_core::add_space_member(
            &auth.library,
            &lead,
            &team.space.id,
            "alice",
            SpaceRole::Contributor,
        )
        .await?;
        join(
            &auth,
            token(&tool)?,
            (&team.space.id, &team.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let declined = decide(&auth, "bob", &alpha, &team.space.id, "decline").await?;
        let listed = declined["agent"]["spaces"].as_array().context("spaces")?;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["name"], "Open room");
        assert_eq!(declined["agent"]["private_spaces"], 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ok_agent_answers_same_record_for_sponsor_and_other_decider() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let lead = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &lead).await?;
        let (_, agent_ids) = join_sponsor_agents(&auth, &lead, &prompt, &["Alpha"]).await?;
        change_space_member_role(
            &auth.library,
            &lead,
            &prompt.space.id,
            "alice",
            SpaceRole::Owner,
        )
        .await?;
        let decided = decide(&auth, "bob", &agent_ids[0], &prompt.space.id, "ok").await?;
        let repeated = decide(&auth, "alice", &agent_ids[0], &prompt.space.id, "ok").await?;
        assert_eq!(decided["agent"]["spaces"][0]["id"], prompt.space.id);
        assert_eq!(decided["agent"]["sign_ins"], json!([]));
        assert_eq!(repeated["agent"], decided["agent"]);
        Ok(())
    })
    .await
}

async fn assert_admission_events(auth: &AuthState, space: Uuid) -> Result<()> {
    wait_for_events(auth.database.connection(), 1, |event| {
        event.refs.space_id == Some(space)
            && event.kind.as_str() == "member.changed"
            && event.metadata["after"] == json!({"state":"active"})
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn pending_join_replays_same_request_without_session_context() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &owner).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
        let body = json!({"name":"Alpha","code":prompt.join_code});
        let key = Uuid::now_v7().to_string();
        let bearer = token(&tool)?;
        let pending = post_keyed_json(
            &auth,
            &path,
            body.clone(),
            (bearer, &key),
            StatusCode::ACCEPTED,
        )
        .await?;
        let replay =
            post_keyed_json(&auth, &path, body, (bearer, &key), StatusCode::ACCEPTED).await?;
        let request = pending["request_id"].as_str().context("lead request")?;
        let (detail, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        let origin = auth.library.settings().web_base.trim_end_matches('/');
        let request_key = detail.details.key.context("request key")?;
        assert_eq!(
            pending["destination"],
            format!("{origin}/org-a/team/requests/{request_key}")
        );
        for field in ["request_id", "waiting_on", "destination"] {
            assert_eq!(replay[field], pending[field]);
        }
        let starting = start_query(
            &auth,
            bearer,
            &format!("?space={}", prompt.space.id),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(starting["status"], pending["status"]);
        for response in [&pending, &replay, &starting] {
            for field in ["rules", "map", "text", "tasks", "work"] {
                assert!(response.get(field).is_none());
            }
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn decline_withdraws_remaining_host_approval() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = held_team(&harness, &mut auth, (&owner, &host)).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let pending = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let alpha = pending["agent"]["id"].as_str().context("agent ID")?;
        let host_request = agent_host_request(&auth.library, &host, alpha).await?;
        let declined = decide(&auth, "alice", alpha, &prompt.space.id, "decline").await?;
        assert_eq!(declined["outcome"], "done");
        let (withdrawn, _) = read_person_request_by_id(&auth.library, &host, &host_request).await?;
        assert_eq!(
            withdrawn.details.status,
            lorebay_core::PersonRequestStatus::Withdrawn
        );
        assert_decline_events(&auth, &owner, &prompt.space.id, alpha).await
    })
    .await
}

#[tokio::test]
async fn sponsor_departure_withdraws_lead_and_host_approvals() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob", "eve"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let eve = create_browser_session(&auth, "eve").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let sponsor = token_caller(&auth, token(&eve)?, "org-a").await?;
        let tool = connection(&auth, token(&eve)?, "Sponsor tool").await?;
        let prompt = held_team(&harness, &mut auth, (&owner, &host)).await?;
        let waiting = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Soon departing",
            StatusCode::ACCEPTED,
        )
        .await?;
        let agent = waiting["agent"]["id"].as_str().context("agent ID")?;
        let lead_request = waiting["admission"]["request"]
            .as_str()
            .context("lead request")?;
        let host_request = agent_host_request(&auth.library, &host, agent).await?;
        auth.people_source = lorebay_auth::PeopleSource::Accounts;
        let path = format!("/namespaces/org-a/people/{}", sponsor.person_id);
        assert_sponsored_join_withdrawal(&auth, (&path, token(&eve)?), agent).await?;
        for (request, reader) in [(lead_request, &owner), (&host_request, &host)] {
            let (withdrawn, _) = read_person_request_by_id(&auth.library, reader, request).await?;
            assert_eq!(
                withdrawn.details.status,
                lorebay_core::PersonRequestStatus::Withdrawn
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn host_leaving_org_withdraws_pending_approval() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "dana"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &owner).await?;
        pending_host_self_departure(&harness, &mut auth, &alice, &prompt).await
    })
    .await
}

#[tokio::test]
async fn removed_sponsor_cannot_join_or_confirm_before_host_check() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, alice, _, tool) = nonmember_sponsor(db).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let agent = join_agent_id(&auth, &prompt, &tool, "Alpha").await?;
        let browser = create_browser_session(&auth, "eve").await?;
        let (_, request) =
            pending_hand_off(&auth, &browser, &tool, &prompt, "Another agent").await?;
        lorebay_core::remove_space_member(
            &auth.library,
            &owner,
            &prompt.space.id,
            "eve",
            RemovalConfirmation::Confirmed,
        )
        .await?;
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = harness.with_policy(&auth, Arc::new(JoinLimit::Observe(calls.clone())))?;
        let denied = auth_json(
            &observed,
            (Method::POST, "/namespaces/org-a/sign-ins"),
            json!({"request":request,"decision":"connect","agent":agent,"name":"Another agent"}),
            Some(token(&browser)?),
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(denied["code"], "space.sponsor_removed");
        let denied = join(
            &observed,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Another agent",
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(denied["code"], "space.sponsor_removed");
        assert_eq!(denied["exit_code"], 1);
        let detail = denied["detail"].as_str().context("sponsor recovery")?;
        assert_eq!(detail.matches("eve was removed from the space.").count(), 1);
        assert!(detail.contains("can add eve back."));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let bearer = token(&tool)?;
        let first = start(&auth, bearer, "").await?;
        let repeated = start(&auth, bearer, "").await?;
        assert_eq!(first["agent"]["id"], agent);
        let notice = first["notice"].as_str().context("departure notice")?;
        assert!(notice.starts_with("eve was removed from Team."), "{notice}");
        assert_eq!(repeated["notice"], notice);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn departure_notice_follows_a_sponsor_who_can_or_did_return() -> Result<()> {
    with_database(async |db| {
        let (_, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let space = &prompt.space.id;
        join_agent_id(&auth, &prompt, &tool, "Alpha").await?;
        let (recipients, confirmed) = (Default::default(), RemovalConfirmation::Confirmed);
        lorebay_core::leave_space(&auth.library, &sponsor, space, &recipients, confirmed).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let changes = SpaceChanges::new(Some("Planning".into()), None, None, Some(true), None)?;
        auth.library
            .run_write(async |write| change_space(write, &owner, space, changes).await)
            .await?;
        let gone = start(&auth, token(&tool)?, "").await?;
        let gone = gone["notice"].as_str().context("departure notice")?;
        assert!(gone.contains("join prompt"), "{gone}");
        assert!(gone.ends_with("A lead may have to OK it first."), "{gone}");
        auth.library
            .run_write(async |write| join_space_in(write, &sponsor, space).await)
            .await?;
        let back = start(&auth, token(&tool)?, "").await?;
        let back = back["notice"].as_str().context("departure notice")?;
        assert!(back.starts_with("eve is back in Team."), "{back}");
        change_space_member_role(&auth.library, &owner, space, "eve", SpaceRole::Viewer).await?;
        let reads = start(&auth, token(&tool)?, "").await?;
        let reads = reads["notice"].as_str().context("departure notice")?;
        assert!(reads.contains("as a Viewer"), "{reads}");
        lorebay_core::archive_space(&auth.library, &owner, space, true).await?;
        let shut = start(&auth, token(&tool)?, "").await?;
        let shut = shut["notice"].as_str().context("departure notice")?;
        assert!(
            shut.ends_with("can't come back while it's archived."),
            "{shut}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ended_sign_in_says_a_sponsor_added_back_to_the_org_is_back() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let (org, eve) = (&sponsor.tenant_id, sponsor.person_id());
        let admin = token_caller(&auth, token(&alice)?, "org-a").await?;
        seed_org_admin(&harness, &admin.person_id).await?;
        let session = create_browser_session(&auth, "alice").await?;
        let removed = auth_request_with_headers(
            &auth,
            (Method::DELETE, &format!("/namespaces/org-a/people/{eve}")),
            json!({"confirm": true}),
            Some(token(&session)?),
            &[("idempotency-key", &Uuid::now_v7().to_string())],
        )
        .await?;
        response_json(removed, StatusCode::OK).await?;
        let details = PersonDetails::new("eve".into(), "eve".into())?;
        auth.library
            .run_write(async |write| {
                add_person(write, org, TenantKind::Org, eve, details.clone()).await
            })
            .await?;
        let path = "/namespaces/org-a/session-start";
        let bearer = Some(token(&tool)?);
        let refused = auth_request(&auth, Method::GET, path, Value::Null, bearer).await?;
        let refused = response_json(refused, StatusCode::UNAUTHORIZED).await?;
        let detail = refused["detail"].as_str().context("ended sign-in")?;
        assert!(detail.starts_with("eve is back in "), "{detail}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_binding_rejects_key_over_128_characters() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let alpha = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let caller = verified(&auth, token(&tool)?).await?.library_caller();
        let boundary = "é".repeat(128);
        let selected =
            lorebay_auth::get_session_start(&auth, &caller, Some(&alpha), Some(&boundary), None)
                .await?;
        assert_eq!(selected["binding"]["session"], boundary);
        let long = "é".repeat(129);
        let refused =
            lorebay_auth::get_session_start(&auth, &caller, Some(&alpha), Some(&long), None)
                .await
                .unwrap_err();
        assert_eq!(problem_code(refused), "validation.failed");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn cli_ok_leaves_join_pending_until_browser_approval() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &owner).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let pending = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let alpha = pending["agent"]["id"].as_str().context("agent ID")?;
        let request = pending["admission"]["request"]
            .as_str()
            .context("request ID")?;
        let key = Uuid::now_v7().to_string();
        let path = format!("/namespaces/org-a/agents/{alpha}/ok");
        let body = json!({"space":prompt.space.id});
        let waiting = post_keyed_json(
            &auth,
            &path,
            body.clone(),
            (token(&alice)?, &key),
            StatusCode::ACCEPTED,
        )
        .await?;
        assert_eq!(waiting["outcome"], "waiting");
        assert_eq!(waiting["request_id"], request);
        let (detail, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        assert_eq!(
            detail.details.status,
            lorebay_core::PersonRequestStatus::Pending
        );
        let link = serde_json::to_value(&detail.details)?["short_link"].clone();
        assert!(link.is_string());
        assert_eq!(waiting["short_link"], link);
        let browser = create_browser_session(&auth, "alice").await?;
        let approved =
            post_keyed_json(&auth, &path, body, (token(&browser)?, &key), StatusCode::OK).await?;
        assert_eq!(approved["agent"]["spaces"][0]["id"], prompt.space.id);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn pending_join_reassigns_approval_when_space_lead_is_removed() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let lead = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &lead).await?;
        let space = &prompt.space.id;
        lorebay_core::add_space_member(
            &auth.library,
            &lead,
            space,
            "alice",
            SpaceRole::Contributor,
        )
        .await?;
        change_space_member_role(&auth.library, &lead, space, "alice", SpaceRole::Owner).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let pending = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let request = pending["admission"]["request"]
            .as_str()
            .context("request ID")?;
        assert_eq!(pending["admission"]["waiting_on"], json!([lead.person_id]));
        lorebay_core::remove_space_member(
            &auth.library,
            &owner,
            space,
            "bob",
            RemovalConfirmation::Confirmed,
        )
        .await?;
        let (passed, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        assert_eq!(passed.details.status, PersonRequestStatus::Pending);
        let approval = passed.details.agent_join.context("approval")?;
        assert_eq!(approval.waiting_on, [owner.person_id]);
        let assignment = passed
            .details
            .assignments
            .last()
            .context("passing assignment")?;
        assert_eq!(assignment.cause, "member_removed");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_refuses_when_org_is_deleted_while_read_waits() -> Result<()> {
    with_database(async |db| {
        if db.observer.is_none() {
            return Ok(());
        }
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        join_agent_setup(&auth, token(&alice)?, (&tool, "Alpha")).await?;
        let caller = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("Alpha")?;
        let org = caller.tenant_id.clone();
        let policy = Arc::new(TaskReadPolicy::default());
        policy.hold_list_spaces.store(true, Ordering::SeqCst);
        let worker = harness.with_policy(&auth, policy.clone())?;
        let starting = tokio::spawn(async move {
            lorebay_auth::get_session_start(&worker, &caller, caller.agent().ok(), None, None).await
        });
        timeout(
            Duration::from_secs(10),
            policy.entered_list_spaces.notified(),
        )
        .await?;
        lorebay_auth::delete_org_tenant(&auth, None, &org).await?;
        policy.resume_list_spaces.notify_one();
        let denied = timeout(Duration::from_secs(10), starting)
            .await??
            .unwrap_err();
        assert_generic_not_found(&Problem::from(denied));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ok_agent_resolves_names_and_refuses_ambiguity_or_closed() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (mut auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let approver = token_caller(&auth, token(&bob)?, "org-a").await?;
        assert_ok_name_resolution_and_refusals(&auth, (&person, &bob), &owner).await?;
        auth.library = join_hold_state(
            &harness,
            &approver.person_id,
            None,
            "HostOnly waits for bob.",
        )?;
        let host_space = create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Host only".into(), None)?,
        )
        .await?;
        let host_prompt = get_space_join_prompt(&auth.library, &owner, &host_space.id).await?;
        let host_tool = connection(&auth, token(&person)?, "Host only tool").await?;
        let host_pending = join(
            &auth,
            token(&host_tool)?,
            (&host_space.id, &host_prompt.join_code),
            "HostOnly",
            StatusCode::ACCEPTED,
        )
        .await?;
        assert_eq!(host_pending["waiting_on"], "HostOnly waits for bob.");
        assert_eq!(
            host_pending["request_id"],
            host_pending["admission"]["request"]
        );
        assert_eq!(
            host_pending["destination"],
            format!(
                "{}/inbox?namespace={}",
                auth.library.settings().web_base.trim_end_matches('/'),
                owner.tenant_id
            )
        );
        Ok(())
    })
    .await
}

async fn setup_ok_name_spaces(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
) -> Result<(SpaceJoinPrompt, SpaceJoinPrompt)> {
    let first = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("OK First".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    let second = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("OK Second".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    lorebay_core::add_space_member(
        &auth.library,
        owner,
        &first.id,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    Ok((
        get_space_join_prompt(&auth.library, owner, &first.id).await?,
        get_space_join_prompt(&auth.library, owner, &second.id).await?,
    ))
}

async fn assert_ok_name_resolution_and_refusals(
    auth: &lorebay_auth::AuthState,
    (person, bob): (&Value, &Value),
    owner: &Caller,
) -> Result<()> {
    let (p1, p2) = setup_ok_name_spaces(auth, owner).await?;
    let tool = connection(auth, token(person)?, "Named ok tool").await?;
    let bob_tool = connection(auth, token(bob)?, "Bob named ok tool").await?;
    let pending_one = join(
        auth,
        token(&tool)?,
        (&p1.space.id, &p1.join_code),
        "SharedWorker",
        StatusCode::ACCEPTED,
    )
    .await?;
    for (bearer, target) in [
        (token(&tool)?, (&p2.space.id, &p2.join_code)),
        (token(&bob_tool)?, (&p1.space.id, &p1.join_code)),
    ] {
        join(
            auth,
            bearer,
            (target.0, target.1),
            "SharedWorker",
            StatusCode::ACCEPTED,
        )
        .await?;
    }
    let ambiguous = decide_as(
        auth,
        "alice",
        ("SharedWorker", "ok"),
        json!({"space": "ok-first"}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(ambiguous["code"], "validation.failed");
    let worker_id = pending_one["agent"]["id"].as_str().context("worker id")?;
    let several = decide_as(
        auth,
        "alice",
        (worker_id, "ok"),
        json!({}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(several["code"], "validation.failed");
    assert!(
        several["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("Add --space <slug>.")
    );
    assert_closed_and_solo_ok(auth, person, &p1.space.id, &p1.join_code, worker_id).await
}

async fn assert_closed_and_solo_ok(
    auth: &lorebay_auth::AuthState,
    person: &Value,
    space_id: &str,
    join_code: &str,
    worker_id: &str,
) -> Result<()> {
    let declined = decide_as(
        auth,
        "alice",
        (worker_id, "decline"),
        json!({"space": "ok-first"}),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(declined["outcome"], "done");
    let closed = decide_as(
        auth,
        "alice",
        (worker_id, "ok"),
        json!({"space": "ok-first"}),
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(closed["code"], "agent.not_waiting");
    let unique = connection(auth, token(person)?, "Solo ok tool").await?;
    join(
        auth,
        token(&unique)?,
        (space_id, join_code),
        "SoloWorker",
        StatusCode::ACCEPTED,
    )
    .await?;
    let by_name = decide_as(
        auth,
        "alice",
        ("SoloWorker", "ok"),
        json!({}),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(by_name["agent"]["spaces"][0]["id"], space_id);
    Ok(())
}

async fn decide(
    auth: &lorebay_auth::AuthState,
    username: &str,
    agent: &str,
    space: &str,
    decision: &str,
) -> Result<Value> {
    let browser = create_browser_session(auth, username).await?;
    response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/agents/{agent}/{decision}"),
            json!({"space":space}),
            Some(token(&browser)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

struct TestHostJoinKind(String);

impl HostRequestKind for TestHostJoinKind {
    fn name(&self) -> &'static str {
        "test.host_join"
    }

    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }

    fn decisions(&self) -> Vec<KindDecision> {
        vec![
            KindDecision {
                operation: KindOperation::Approve,
                label: message!(messages, "test-approve"),
                required_parts: Vec::new(),
            },
            KindDecision {
                operation: KindOperation::Decline,
                label: message!(messages, "test-decline"),
                required_parts: Vec::new(),
            },
        ]
    }

    fn route<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _ask: &'a RouteAsk,
    ) -> BoxFuture<'a, Result<Uuid>> {
        let id = Uuid::parse_str(&self.0);
        async move { id.map_err(anyhow::Error::from) }.boxed()
    }

    fn check<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, Result<Option<lorebay_core::Refusal>>> {
        async { Ok(None) }.boxed()
    }

    fn effect<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        async { Ok(()) }.boxed()
    }
}

async fn approve_host_request(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<DecidedRequest> {
    let browser = Caller {
        channel: Some(ActorChannel::Web),
        ..caller.clone()
    };
    let ApproveRequestOutcome::Done(decided) = library
        .run_write(async |write| {
            approve_request_in_namespace(write, &browser, request_id, RequestApproval::default())
                .await
        })
        .await?
    else {
        anyhow::bail!("expected Done outcome");
    };
    Ok(*decided)
}

async fn agent_host_request(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    agent_id: &str,
) -> Result<String> {
    let inbox = list_waiting_requests(
        library,
        caller,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    Ok(inbox
        .items
        .into_iter()
        .find(|item| {
            item.kind == "approval"
                && item
                    .target
                    .as_ref()
                    .is_some_and(|target| target.id == agent_id)
        })
        .context("host approval request")?
        .id)
}

struct JoinHold {
    space: Option<String>,
    line: String,
}

fn join_hold_state(
    harness: &AuthHarness,
    host: &str,
    space: Option<&str>,
    line: &str,
) -> Result<lorebay_core::LibraryState> {
    let policy = Arc::new(JoinHold {
        space: space.map(str::to_owned),
        line: line.to_owned(),
    });
    let kinds = RequestKinds::from(vec![
        Arc::new(TestHostJoinKind(host.to_owned())) as Arc<dyn HostRequestKind>
    ]);
    Ok(harness.state_with_policy_and_kinds(policy, kinds)?.library)
}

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
                if call.new_agent
                    && (matches!(call.target, CallTarget::AgentJoin { space, .. } if self.space.as_deref().is_none_or(|target| target == space))
                        || (self.space.is_none()
                            && call.operation == CallOperation::Write(WriteOperation::JoinOrg)))
                {
                    let line = MessageValue::Text(self.line.clone());
                    Allowance::Hold(HeldJoin {
                        kind: "test.host_join".to_owned(),
                        code: "test.join_hold",
                        line: message!(messages, "test-join-hold", line = line),
                        request: None,
                    })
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
            NewSpace::new("Team".into(), None)?,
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
        let waiting = join(
            &auth,
            token(&other)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let prior_token = waiting["short_link"]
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
                &format!("/namespaces/org-a/links/{prior_token}"),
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
                "{}/c/{prior_token}",
                auth.bases.web.as_str().trim_end_matches('/')
            )
        );
        confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        let rotated = rotate_space_join_code(&auth.library, &owner, "team").await?;
        let rename = response_json(auth_request(&auth, Method::POST,
            &format!("/namespaces/org-a/spaces/{}/join",prompt.space.id),
            json!({"name":"Rotated rename","code":prompt.join_code,"rename_of":first["agent"]["id"]}),Some(token(&tool)?)).await?, StatusCode::CONFLICT).await?;
        assert_eq!(rename["code"], "space.join_code_invalid");
        assert_eq!(rename["exit_code"], 1);
        let refused = rename["detail"].as_str().context("recovery")?;
        assert!(refused.starts_with("This tool is connected to "));
        assert!(refused.contains("copy the join prompt again"));

        let bad = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(bad["code"], "space.join_code_invalid");
        assert_eq!(bad["exit_code"], 1);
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
async fn concurrent_first_joins_mint_one_identity() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let first = connection(&auth, token(&alice)?, "Workbench").await?;
        let second = connection(&auth, token(&alice)?, "Workbench").await?;
        let (a, b) = raced_joins(db, &auth, &alice, (&first, &second), &prompt).await?;
        let (a, b) = (a?, b?);
        let (winner, loser, joined, waiting) = if a.join.as_deref() == Some("joined") {
            (&first, &second, a, b)
        } else {
            (&second, &first, b, a)
        };
        let agent = joined.agent.context("winning identity")?;
        assert_eq!(waiting.join.as_deref(), Some("waiting"));
        assert!(
            waiting
                .short_link
                .as_deref()
                .is_some_and(|l| l.contains("/c/"))
        );
        assert_eq!(
            start(&auth, token(winner)?, "").await?["agent"]["id"],
            agent.id
        );
        assert!(
            start(&auth, token(loser)?, "")
                .await?
                .get("agent")
                .is_none()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn concurrent_disconnects_keep_one_sign_in_for_agent() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let first = connection(&auth, token(&alice)?, "Workbench").await?;
        let second = connection(&auth, token(&alice)?, "Workbench").await?;
        let id = seed_joined_agent(&auth, &prompt, &first, "Alpha").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        confirm_other_connection(&auth, &prompt, (&browser, &second), "Alpha").await?;
        assert_last_two_race(db, &auth, &alice, (&first, &second), &id).await
    })
    .await
}

async fn confirm_other_connection(
    auth: &AuthState,
    prompt: &SpaceJoinPrompt,
    (browser, tool): (&Value, &Value),
    name: &str,
) -> Result<()> {
    let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
    let pending = join(auth, token(tool)?, target, name, StatusCode::ACCEPTED).await?;
    confirm(auth, token(browser)?, &pending, "connect").await?;
    Ok(())
}

#[tokio::test]
async fn join_asks_entitlements_for_role_after_waiting_on_sponsor_link() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        seed_org_admin(&harness, &owner.person_id).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let sponsor = token_caller(&auth, token(&bob)?, "org-a").await?;
        let id = Uuid::parse_str(&sponsor.person_id)?;
        let prompt = team_prompt(&auth, &bob).await?;
        let tool = connection(&auth, token(&bob)?, "Role racer").await?;
        let agent = agent_caller(&auth, token(&tool)?).await?;
        let alice = verified(&auth, token(&alice)?).await?;
        let namespace = lorebay_core::read_namespace(&auth.library, &owner, "org-a").await?;
        let worker = harness.with_entitlements(&auth, Arc::new(JoinLimit::LockedRole(id)))?;
        let held = hold_row(
            observer,
            "account_person",
            ("person_id", id),
            LockType::NoKeyUpdate,
        )
        .await?;
        let library = worker.library.clone();
        let change = tokio::spawn(async move {
            let alice = alice.person()?;
            let input = OrgPersonChange {
                name: None,
                role: Some(OrgRole::Admin),
            };
            library
                .run_write(async |write| {
                    lorebay_auth::change_org_person_in(write, alice, &namespace, id, input).await
                })
                .await
                .map_err(anyhow::Error::from)
        });
        let wait = async |count| {
            wait_for_database_lock_waiters(auth.database.connection(), count, |queries| {
                queries.iter().all(|query| query.contains("account_person"))
            })
            .await
        };
        wait(1).await?;
        let input = JoinSpaceInput::builder()
            .name("Role racer")
            .join_code(prompt.join_code)
            .build();
        let key = test_join_key(&agent, &input, harness.state.clock.now())?;
        let joining = tokio::spawn(async move {
            lorebay_auth::join_space(&worker, &agent, input, Some(key)).await
        });
        wait(2).await?;
        held.rollback().await?;
        change.await??;
        assert_eq!(joining.await??.join.as_deref(), Some("joined"));
        Ok(())
    })
    .await
}

fn test_join_key(
    agent: &AgentCaller,
    input: &JoinSpaceInput,
    at: SystemTime,
) -> Result<lorebay_http::KeyedWrite> {
    let key =
        lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
            .context("UUIDv7")?;
    let tenant_id = Some(Uuid::parse_str(&agent.tenant_id)?);
    let route = lorebay_http::RouteCall::builder()
        .method("tools/call")
        .route("join_space");
    let caller = VerifiedCaller::Agent(agent.clone()).library_caller();
    Ok(lorebay_auth::join_space_key(
        &caller,
        input,
        key,
        route.tenant_id(tenant_id).build(),
        at,
    )?)
}

async fn nonmember_sponsor(
    db: &TestDatabase,
) -> Result<(AuthHarness, AuthState, Value, Caller, Value)> {
    let (harness, auth, _) = agent_org(db, &["alice", "eve"]).await?;
    let alice = cli_sign_in(&auth, "alice").await?;
    let eve = cli_sign_in(&auth, "eve").await?;
    let sponsor = token_caller(&auth, token(&eve)?, "org-a").await?;
    let tool = connection(&auth, token(&eve)?, "Sponsor join").await?;
    Ok((harness, auth, alice, sponsor, tool))
}

#[tokio::test]
async fn agent_join_adds_absent_sponsor_to_open_space_once() -> Result<()> {
    with_database(async |db| {
        let (_, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let space = &prompt.space.id;
        let path = format!("/namespaces/org-a/spaces/{space}/join");
        let body = json!({"code":prompt.join_code,"name":"Eve's agent"});
        let key = Uuid::now_v7().to_string();
        let bearer = token(&tool)?;
        let joined =
            post_keyed_json(&auth, &path, body.clone(), (bearer, &key), StatusCode::OK).await?;
        assert_eq!(joined["join"], "joined");
        assert_eq!(joined["notice"], "eve was added to Team as Contributor.");
        assert_eq!(
            read_space(&auth.library, &sponsor, space).await?.role,
            SpaceRole::Contributor
        );
        let replay = post_keyed_json(&auth, &path, body, (bearer, &key), StatusCode::OK).await?;
        assert_eq!(replay["agent"], joined["agent"]);
        assert!(replay.get("notice").is_none());
        assert_sponsor_join_events(&auth, space, &sponsor, &joined).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_join_adds_sponsor_who_left_open_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let joined = join(&auth, token(&tool)?, target, "Eve's agent", StatusCode::OK).await?;
        change_space_member_role(&auth.library, &owner, target.0, "eve", SpaceRole::Admin).await?;
        lorebay_core::remove_space_member(
            &auth.library,
            &sponsor,
            target.0,
            "eve",
            RemovalConfirmation::Confirmed,
        )
        .await?;
        let bearer = token(&tool)?;
        let first = start(&auth, bearer, "").await?;
        let left = first["notice"].as_str().context("departure notice")?;
        assert!(left.starts_with("eve left Team."));
        let repeated = start(&auth, bearer, "").await?;
        let agent = joined["agent"]["id"].as_str().context("agent ID")?;
        assert_departure_on_plugin_reads(&auth, bearer, agent, target.0, left).await?;
        let changes = SpaceChanges::new(Some("Planning".into()), None, None, None, None)?;
        auth.library
            .run_write(async |write| change_space(write, &owner, target.0, changes).await)
            .await?;
        let rejoined = join(&auth, bearer, target, "Eve's agent", StatusCode::OK).await?;
        let notice = rejoined["notice"].as_str().context("rejoin notice")?;
        assert_eq!(repeated["notice"], left);
        assert!(notice.starts_with("eve left Team."));
        assert!(notice.ends_with("eve was added to Planning as Contributor."));
        assert!(start(&auth, bearer, "").await?.get("notice").is_none());
        assert_eq!(rejoined["agent"], joined["agent"]);
        assert_eq!(
            read_space(&auth.library, &sponsor, target.0).await?.role,
            SpaceRole::Contributor
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn pending_agent_return_omits_renamed_space_from_sponsor_notice() -> Result<()> {
    with_database(async |db| {
        let (_, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let bearer = token(&tool)?;
        let joined = join(&auth, bearer, target, "Eve's agent", StatusCode::OK).await?;
        lorebay_core::leave_space(
            &auth.library,
            &sponsor,
            target.0,
            &Default::default(),
            RemovalConfirmation::Confirmed,
        )
        .await?;
        let name = "Planning";
        let changes = SpaceChanges::new(Some(name.into()), None, None, Some(true), None)?;
        auth.library
            .run_write(async |write| change_space(write, &owner, target.0, changes).await)
            .await?;

        let waiting = join(&auth, bearer, target, "Eve's agent", StatusCode::ACCEPTED).await?;
        assert_eq!(waiting["agent"], joined["agent"]);
        assert_eq!(waiting["join"], "pending");
        let notice = waiting["notice"].as_str().context("sponsor notice")?;
        assert!(
            notice.ends_with("eve was added to the space as Contributor."),
            "{notice}"
        );
        assert!(!notice.contains(name), "{notice}");
        Ok(())
    })
    .await
}

async fn assert_departure_on_plugin_reads(
    auth: &AuthState,
    bearer: &str,
    agent: &str,
    space: &str,
    left: &str,
) -> Result<()> {
    let saved =
        format!("/namespaces/org-a/session-start?agent_id={agent}&space={space}&session_id=chat");
    let refused = auth_json(
        auth,
        (Method::GET, &saved),
        Value::Null,
        Some(bearer),
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert!(
        refused["detail"]
            .as_str()
            .context("refusal detail")?
            .contains(left)
    );
    let arrivals = format!("/namespaces/org-a/agents/{agent}/arrivals?session_id=chat");
    let arrival = auth_json(
        auth,
        (Method::GET, &arrivals),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(arrival["notice"], left);
    Ok(())
}

#[tokio::test]
async fn person_join_returns_same_policy_refusal_for_open_private_and_unknown_spaces() -> Result<()>
{
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "eve"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let open = team_prompt(&auth, &alice).await?.space.id;
        let private =
            NewSpace::new("Private room".into(), None)?.with_visibility(SpaceVisibility::Private);
        let private = create_space_as_owner(&auth.library, &owner, private)
            .await?
            .id;
        let eve = cli_sign_in(&auth, "eve").await?;
        let limited = harness.with_policy(&auth, Arc::new(JoinLimit::PersonJoin))?;
        for space in [open, private, Uuid::now_v7().to_string()] {
            let refused = join_body(
                &limited,
                token(&eve)?,
                &space,
                json!({}),
                StatusCode::PAYMENT_REQUIRED,
            )
            .await?;
            assert_eq!(refused["code"], "test.join_limit");
            assert_eq!(refused["detail"], "This Host limits joining.");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_join_refuses_nonmember_sponsor_in_private_space_before_host_check() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let private =
            NewSpace::new("Private room".into(), None)?.with_visibility(SpaceVisibility::Private);
        let private = create_space_as_owner(&auth.library, &owner, private).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, &private.id).await?;
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = harness.with_policy(&auth, Arc::new(JoinLimit::Observe(calls.clone())))?;
        let refused = join(
            &observed,
            token(&tool)?,
            (&private.id, &prompt.join_code),
            "Eve's agent",
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_sponsor_not_member(&refused)?;
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(
            read_space(&auth.library, &sponsor, &private.id)
                .await
                .is_err()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_join_leaves_sponsor_outside_when_host_refuses() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let space = &prompt.space.id;
        let path = format!("/namespaces/org-a/spaces/{space}/join");
        let body = json!({"code":prompt.join_code,"name":"Eve's agent"});
        let key = Uuid::now_v7().to_string();
        let bearer = token(&tool)?;
        for limited in [
            harness.with_policy(&auth, Arc::new(JoinLimit::Join))?,
            harness.with_entitlements(&auth, Arc::new(JoinLimit::Join))?,
        ] {
            let refused = post_keyed_json(
                &limited,
                &path,
                body.clone(),
                (bearer, &key),
                StatusCode::PAYMENT_REQUIRED,
            )
            .await?;
            assert_eq!(refused["code"], "test.join_limit");
            assert!(read_space(&auth.library, &sponsor, space).await.is_err());
        }
        let joined = post_keyed_json(&auth, &path, body, (bearer, &key), StatusCode::OK).await?;
        assert_eq!(joined["join"], "joined");
        assert_eq!(
            read_space(&auth.library, &sponsor, space).await?.role,
            SpaceRole::Contributor
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_join_keeps_membership_when_session_delivery_is_refused() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, alice, sponsor, tool) = nonmember_sponsor(db).await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let refused = harness.with_policy(&auth, Arc::new(JoinLimit::Admissions))?;
        let joined = join(
            &refused,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Eve's agent",
            StatusCode::OK,
        )
        .await?;
        assert_eq!(joined["join"], "joined");
        assert_eq!(joined["notice"], "eve was added to Team as Contributor.");
        assert!(joined.get("text").is_none() && joined.get("binding").is_none());
        assert_eq!(
            count_tenant_table_rows(
                &auth.database,
                "space_agent_delivery",
                Uuid::parse_str(&sponsor.tenant_id)?
            )
            .await?,
            0
        );
        assert_sponsor_join_events(&auth, &prompt.space.id, &sponsor, &joined).await?;
        Ok(())
    })
    .await
}

async fn assert_sponsor_join_events(
    auth: &lorebay_auth::AuthState,
    space: &str,
    sponsor: &Caller,
    joined: &Value,
) -> Result<()> {
    let space = Uuid::parse_str(space)?;
    let person = Uuid::parse_str(&sponsor.person_id)?;
    let agent = Uuid::parse_str(joined["agent"]["id"].as_str().context("agent ID")?)?;
    let events = wait_for_events(auth.database.connection(), 2, |event| {
        event.kind == "member.joined"
            && event.refs.space_id == Some(space)
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|r| r.id == person || r.id == agent)
    })
    .await?;
    for (kind, id) in [("person", person), ("agent", agent)] {
        let refs = events.iter().filter_map(|event| event.refs.record.as_ref());
        assert_eq!(refs.filter(|r| r.kind == kind && r.id == id).count(), 1);
    }
    Ok(())
}

#[tokio::test]
async fn rename_locks_membership_before_space_and_without_person_locks() -> Result<()> {
    with_database(async |db| {
        if db.observer.is_none() {
            return Ok(());
        }
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Rename tool").await?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "Rename racer").await?;
        rename_avoids_person_locks(db, &harness, &auth, (&owner, &tool), (&prompt, &id)).await
    })
    .await
}

#[tokio::test]
async fn rename_refuses_agent_removed_from_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Rename tool").await?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "Rename racer").await?;
        removed_membership_refuses_rename(db, &auth, (&owner, &tool), (&prompt, &id)).await
    })
    .await
}

#[expect(
    clippy::too_many_lines,
    reason = "rename waits for the member before taking space locks and needs no person lock"
)]
async fn rename_avoids_person_locks(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    (owner, tool): (&Caller, &Value),
    (prompt, agent): (&SpaceJoinPrompt, &str),
) -> Result<()> {
    let Some(observer) = &db.observer else {
        return Ok(());
    };
    let bob = cli_sign_in(auth, "bob").await?;
    let host = token_caller(auth, token(&bob)?, "org-a").await?;
    let caller = agent_caller(auth, token(tool)?).await?;
    let held_person = super::helpers::hold_row(
        observer,
        "space_person",
        ("id", uuid::Uuid::parse_str(&owner.person_id)?),
        LockType::NoKeyUpdate,
    )
    .await?;
    held_person
        .query_all(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("space_person"))
                .and_where(Expr::col(Alias::new("id")).eq(uuid::Uuid::parse_str(&host.person_id)?))
                .lock(LockType::NoKeyUpdate),
        )
        .await?;
    let held_member = super::helpers::hold_row(
        observer,
        "member",
        ("agent_id", uuid::Uuid::parse_str(agent)?),
        LockType::Share,
    )
    .await?;
    let mut worker_auth = auth.clone();
    worker_auth.library = join_hold_state(harness, &host.person_id, None, "Held join")?;
    let input = JoinSpaceInput {
        name: Some("Renamed racer".into()),
        join_code: Some(prompt.join_code.clone()),
        target_space: Some(prompt.space.id.clone()),
        rename_of: Some(agent.into()),
        new_agent: false,
        session: None,
    };
    let worker =
        tokio::spawn(
            async move { lorebay_auth::join_space(&worker_auth, &caller, input, None).await },
        );
    super::helpers::wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
        q[0].contains("member")
            && q[0].contains("FOR NO KEY UPDATE")
            && !q[0].contains("space_person")
    })
    .await?;
    assert!(
        super::helpers::probe_nowait(
            observer,
            "space",
            ("id", uuid::Uuid::parse_str(&prompt.space.id)?),
            LockType::NoKeyUpdate
        )
        .await?
    );
    held_member.rollback().await?;
    let result = worker.await?;
    held_person.rollback().await?;
    let renamed = result?;
    assert_eq!(
        renamed.agent.context("renamed agent")?.name,
        "Renamed racer"
    );
    let roster = lorebay_core::list_space_members(
        &auth.library,
        owner,
        &prompt.space.id,
        PageOptions::new(None, None, PageSizes::default())?,
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await?;
    assert!(
        roster
            .items
            .iter()
            .flat_map(|row| &row.agents)
            .any(|row| row.agent.id == agent && row.agent.name == "Renamed racer")
    );
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one held administrative removal before rename with public refusal and roster readbacks on both databases"
)]
async fn removed_membership_refuses_rename(
    db: &super::helpers::TestDatabase,
    auth: &lorebay_auth::AuthState,
    (owner, tool): (&Caller, &Value),
    (prompt, agent): (&SpaceJoinPrompt, &str),
) -> Result<()> {
    let caller = agent_caller(auth, token(tool)?).await?;
    let input = JoinSpaceInput {
        name: Some("Removed rename".into()),
        join_code: Some(prompt.join_code.clone()),
        target_space: Some(prompt.space.id.clone()),
        rename_of: Some(agent.into()),
        new_agent: false,
        session: None,
    };
    let result = if let Some(observer) = &db.observer {
        let member = observer
            .query_one(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("member"))
                    .and_where(
                        Expr::col(Alias::new("space_id")).eq(Uuid::parse_str(&prompt.space.id)?),
                    )
                    .and_where(Expr::col(Alias::new("agent_id")).eq(Uuid::parse_str(agent)?)),
            )
            .await?
            .context("missing agent membership")?
            .try_get("", "id")?;
        let held =
            super::helpers::hold_row(observer, "member", ("id", member), LockType::NoKeyUpdate)
                .await?;
        let worker_auth = auth.clone();
        let worker = tokio::spawn(async move {
            lorebay_auth::join_space(&worker_auth, &caller, input, None).await
        });
        super::helpers::wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
            q[0].contains("member") && q[0].contains("FOR NO KEY UPDATE")
        })
        .await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&held, async |write| {
                write
                    .begin_operation(
                        owner,
                        WriteOperation::RemoveAgent,
                        CallTarget::Space(&prompt.space.id),
                    )
                    .await??;
                lorebay_core::end_agent_work(
                    write,
                    &owner.tenant_id,
                    &lorebay_core::AgentDepartureInput {
                        agent_id: agent.into(),
                        space_id: Some(prompt.space.id.clone()),
                        cause: "agent_removed".into(),
                        reason: lorebay_core::agent_work_reason(
                            "alice",
                            None,
                            lorebay_core::TextSettings::default().reason,
                        ),
                        actor_id: Some(owner.person_id.clone()),
                        now: lorebay_types::now_millis()?,
                        membership: lorebay_core::AgentMembershipEffect::Remove,
                    },
                )
                .await?;
                write.record(WriteOperation::RemoveAgent, &owner.tenant_id, Vec::new());
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        auth.library
            .finish_write(held, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        worker.await?
    } else {
        lorebay_core::remove_agent(&auth.library, owner, &prompt.space.id, agent, true).await?;
        lorebay_auth::join_space(auth, &caller, input, None).await
    };
    let problem = lorebay_problem::Problem::from(
        result
            .err()
            .context("removed agent must not be re-admitted by rename")?,
    );
    assert_eq!(problem.code.code, "validation.failed");
    assert_eq!(problem.errors.len(), 1);
    assert_eq!(
        (&*problem.errors[0].field, &*problem.errors[0].code),
        ("code", "invalid")
    );
    let roster = lorebay_core::list_space_members(
        &auth.library,
        owner,
        &prompt.space.id,
        PageOptions::new(None, None, PageSizes::default())?,
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await?;
    assert!(
        roster
            .items
            .iter()
            .flat_map(|row| &row.agents)
            .all(|row| row.agent.id != agent)
    );
    assert_eq!(
        start(auth, token(tool)?, &format!("/agents/{agent}")).await?["agent"]["name"],
        "Rename racer"
    );
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one held Host departure racing a preverified join"
)]
async fn join_refuses_host_removed_while_write_waits() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Host race").await?;
        let caller = agent_caller(&auth, token(&tool)?).await?;
        let mut held_auth = auth.clone();
        held_auth.library = join_hold_state(&harness, &host.person_id, None, "Held join")?;
        let held = super::helpers::hold_row(
            observer,
            "space_person",
            ("id", uuid::Uuid::parse_str(&host.person_id)?),
            LockType::NoKeyUpdate,
        )
        .await?;
        let worker_auth = held_auth.clone();
        let worker = tokio::spawn(async move {
            lorebay_auth::join_space(
                &worker_auth,
                &caller,
                JoinSpaceInput {
                    name: Some("Host racer".into()),
                    join_code: Some(prompt.join_code),
                    target_space: None,
                    rename_of: None,
                    new_agent: false,
                    session: None,
                },
                None,
            )
            .await
        });
        super::helpers::wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
            q[0].contains("space_person") && q[0].contains("FOR SHARE")
        })
        .await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&held, async |write| {
                lorebay_core::remove_person(write, &host.tenant_id, &host.person_id).await
            })
            .await?;
        auth.library
            .finish_write(held, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        assert_eq!(
            problem_code(
                worker
                    .await?
                    .err()
                    .context("removed Host must refuse the join")?
            ),
            "access.role_not_allowed"
        );
        assert!(
            start(&auth, token(&tool)?, "")
                .await?
                .get("agent")
                .is_none()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn concurrent_agent_and_sign_in_disconnects_preserve_other_identity() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let shared = connection(&auth, token(&alice)?, "Shared tool").await?;
        let first = seed_joined_agent(&auth, &prompt, &shared, "First").await?;
        let pending = join_new_agent(
            &auth,
            token(&shared)?,
            (&prompt.space.id, &prompt.join_code),
            "Second",
            StatusCode::ACCEPTED,
        )
        .await?;
        let second = confirm(&auth, token(&browser)?, &pending, "connect").await?;
        let alternate = connection(&auth, token(&alice)?, "Shared tool").await?;
        confirm_other_connection(&auth, &prompt, (&browser, &alternate), "Second").await?;
        let sid = token_sid(&shared)?;
        let caller = verified(&auth, token(&alice)?).await?;
        let (a, b) = (auth.clone(), auth.clone());
        let other = caller.clone();
        super::tokens::race_with_parent_lock(
            db,
            &auth,
            ("account", super::helpers::token_sub(&alice)?),
            move || async move {
                lorebay_auth::disconnect_agent(&a, &caller, &first, true)
                    .await
                    .map_err(Into::into)
            },
            move || async move {
                lorebay_auth::disconnect_sign_in(&b, &other, &sid.to_string(), true)
                    .await
                    .map_err(Into::into)
            },
        )
        .await?;
        let ended = connection_history(&auth, &alice, sid).await?;
        assert_eq!(ended["ending"]["reason"], "disconnected");
        assert_eq!(
            start(&auth, token(&alternate)?, "").await?["agent"]["id"],
            second["join"]["agent"]["id"]
        );
        Ok(())
    })
    .await
}

pub(super) async fn verified(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
) -> Result<VerifiedCaller> {
    let (mut parts, ()) = Request::builder()
        .uri("/namespaces/org-a/session-start")
        .extension(ListenerKind::Internal)
        .extension(TargetNamespace("org-a".into()))
        .header("authorization", format!("Bearer {bearer}"))
        .body(())?
        .into_parts();
    VerifiedCaller::from_request_parts(&mut parts, auth)
        .await
        .map_err(|e| anyhow::anyhow!("verified caller: {e:?}"))
}

async fn agent_caller(auth: &lorebay_auth::AuthState, bearer: &str) -> Result<AgentCaller> {
    match verified(auth, bearer).await? {
        VerifiedCaller::Agent(caller) => Ok(caller),
        VerifiedCaller::Person(_) => anyhow::bail!("expected a tool connection"),
    }
}

async fn raced_joins(
    db: &super::helpers::TestDatabase,
    auth: &lorebay_auth::AuthState,
    person: &Value,
    (first, second): (&Value, &Value),
    prompt: &SpaceJoinPrompt,
) -> Result<(
    Result<lorebay_auth::NamedJoin, lorebay_auth::NamedAgentError>,
    Result<lorebay_auth::NamedJoin, lorebay_auth::NamedAgentError>,
)> {
    let (a, b) = (auth.clone(), auth.clone());
    let (c1, c2) = (
        agent_caller(auth, token(first)?).await?,
        agent_caller(auth, token(second)?).await?,
    );
    let input = JoinSpaceInput {
        name: Some("Alpha".into()),
        join_code: Some(prompt.join_code.clone()),
        target_space: None,
        rename_of: None,
        new_agent: false,
        session: None,
    };
    let other = input.clone();
    super::tokens::race_with_parent_lock(
        db,
        auth,
        ("account", super::helpers::token_sub(person)?),
        move || async move { Ok(lorebay_auth::join_space(&a, &c1, input, None).await) },
        move || async move { Ok(lorebay_auth::join_space(&b, &c2, other, None).await) },
    )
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
    agent_id: &str,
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
        start(auth, token(live)?, "").await?["agent"]["id"],
        agent_id
    );
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one observed consent and disconnect race"
)]
async fn confirming_a_link_and_disconnecting_the_agent_cannot_restore_prior_consent() -> Result<()>
{
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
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
        let waiting = join(
            &auth,
            token(&second)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        // An earlier server recorded a self-declared `posts: false` as the tool's own.
        let tx = auth.database.begin_write().await?;
        let updated = tx
            .execute(
                Query::update()
                    .table(Alias::new("agent_sign_in"))
                    .value(Alias::new("posts_source"), "tool")
                    .and_where(Expr::col(Alias::new("id")).eq(token_sid(&first)?)),
            )
            .await?;
        auth.database.commit_write(tx).await?;
        assert_eq!(updated.rows_affected(), 1);
        let (client, shared_code) = register_and_authorize_with(
            &auth,
            token(&person)?,
            json!({"client_name": "Team bot", "redirect_uris": [OAUTH_REDIRECT],
                "token_endpoint_auth_method": "none", "posts": true}),
        )
        .await?;
        let shared = response_json(
            exchange_code_response(&auth, &client, &shared_code).await?,
            StatusCode::OK,
        )
        .await?;
        let tool = token_caller(&auth, token(&first)?, "org-a").await?;
        let named_tool = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: alpha.into(),
                name: "Alpha".into(),
            }),
            ..tool.clone()
        };
        let uncarried = Caller {
            agent: named_tool.agent.clone(),
            ..token_caller(&auth, token(&second)?, "org-a").await?
        };
        let shared = token_caller(&auth, token(&shared)?, "org-a").await?;
        let no_sign_in = Caller {
            person_sign_in_id: None,
            ..owner.clone()
        };
        for (caller, expected) in [
            (&tool, PersonalContextAccess::PersonalTool),
            (&named_tool, PersonalContextAccess::PersonalTool),
            (&uncarried, UNVERIFIED),
            (&no_sign_in, UNVERIFIED),
            (
                &shared,
                PersonalContextAccess::Ineligible(IneligibleReason::AgentAudience),
            ),
        ] {
            assert_personal_access((&auth, &parts), caller, expected).await?;
        }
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
            StatusCode::CREATED | StatusCode::NOT_FOUND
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
        assert_personal_access((&auth, &parts), &named_tool, UNVERIFIED).await?;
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
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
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
        let unused_sign_in = connection_history(&auth, &person, sid).await?;
        assert_eq!(unused_sign_in["state"], "unused");
        let time = |member: &str| -> Result<DateTime<Utc>> {
            Ok(unused_sign_in[member].as_str().context("time")?.parse()?)
        };
        assert_eq!(
            time("disconnects_at")? - time("created_at")?,
            TimeDelta::days(90)
        );
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let (org_s, pid) = (org.to_string(), owner.person_id.as_str());
        let unused = auth.agent_timers.unused;
        assert!(
            lorebay_auth::live_agent_tools(&auth.database, &org_s, pid, auth.clock.now(), unused)
                .await?
                .is_empty(),
            "unused sign-in must not be treated as live"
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
        assert_eq!(
            lorebay_auth::live_agent_tools(&auth.database, &org_s, pid, auth.clock.now(), unused)
                .await?,
            ["other"]
        );
        let expected = serde_json::to_value(lorebay_http::ApiTime(
            chrono::DateTime::<chrono::Utc>::from(first_use),
        ))?;
        assert_eq!(active["first_used_at"], expected);
        assert_eq!(active["last_used_at"], expected);
        assert_eq!(active["state"], "live");
        assert_eq!(active.get("disconnects_at"), None);
        let space = create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Lifecycle".into(), None)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, &space.id).await?;
        let joined = join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Lifecycle agent",
            StatusCode::OK,
        )
        .await?;
        let agent_id = joined["agent"]["id"].as_str().context("lifecycle agent")?;
        let tool_caller = super::helpers::resolve_agent(&parts, token(&tool)?)
            .await?
            .context("lifecycle agent caller")?;
        harness.take_records();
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
        let start_refused = lorebay_auth::get_session_start(&auth, &tool_caller, None, None, None)
            .await
            .err()
            .context("unused sign-in must fail session-start")?;
        let problem = lorebay_problem::Problem::from(start_refused);
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("agent_sign_in.ended", 401, 3)
        );
        assert_eq!(
            problem.detail,
            "This tool went unused for 90 days, so Lorebay disconnected it. \
             Ask alice to reconnect it; nothing you do is recorded in Lorebay until then."
        );
        let ended = connection_history(&auth, &person, sid).await?;
        assert_eq!(ended["ending"]["reason"], "unused");
        assert_eq!(ended["ending"]["actor"], Value::Null);
        let agent = response_json(
            auth_request(
                &auth,
                Method::GET,
                &format!("/namespaces/org-a/agents/{agent_id}"),
                Value::Null,
                Some(token(&person)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(agent["state"], "needs-sign-in");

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
        activity_and_racing_refresh_survive_cleanup(db, &harness, &auth, &person).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn verify_token_keeps_unused_notice_when_its_use_predates_last_one() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let (client, code) = register_and_authorize(&auth, token(&person)?, "Slow clock").await?;
        let exchanged = exchange_code_response(&auth, &client, &code).await?;
        let tool = response_json(exchanged, StatusCode::OK).await?;
        assert!(verify_token(&parts, token(&tool)?).await?.is_some());
        harness.clock.set(t0 + Duration::from_secs(45 * 86_400));
        super::tokens::run_cleanup(&auth).await?;
        assert_unused_record(&harness, 1);

        // A server whose clock is behind saves a use older than the saved one.
        harness.clock.set(t0 - Duration::from_secs(1));
        assert!(verify_token(&parts, token(&tool)?).await?.is_some());

        harness.clock.set(t0 + Duration::from_secs(45 * 86_400 + 1));
        super::tokens::run_cleanup(&auth).await?;
        assert_unused_record(&harness, 0);
        Ok(())
    })
    .await
}

async fn call_session_start(auth: &lorebay_auth::AuthState, tool: &Value) -> Result<Response> {
    auth_request(
        auth,
        Method::GET,
        "/namespaces/org-a/session-start",
        Value::Null,
        Some(token(tool)?),
    )
    .await
}

pub(super) async fn connection_history(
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

pub(super) async fn advance_person(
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

async fn assert_sponsored_join_withdrawal(
    auth: &lorebay_auth::AuthState,
    (path, bearer): (&str, &str),
    agent: &str,
) -> Result<()> {
    let preview = auth_json(
        auth,
        (Method::DELETE, path),
        json!({"confirm":false}),
        Some(bearer),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    let entries = preview["preview"].as_array().context("removal preview")?;
    assert!(entries.contains(&json!({
        "kind":"agent","agent_id":agent,"agent_name":"Soon departing","tasks_canceled":0,
        "planned_tasks_returned":0,"requests_withdrawn":2,"goals_released":0
    })));
    auth_json(
        auth,
        (Method::DELETE, path),
        json!({"confirm":true}),
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn pending_host_self_departure(
    harness: &AuthHarness,
    auth: &mut lorebay_auth::AuthState,
    person: &Value,
    team: &lorebay_core::SpaceJoinPrompt,
) -> Result<()> {
    let dana = cli_sign_in(auth, "dana").await?;
    let caller = token_caller(auth, token(&dana)?, "org-a").await?;
    auth.library = join_hold_state(
        harness,
        &caller.person_id,
        Some(&team.space.id),
        "Epsilon waits for host approval.",
    )?;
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
    let path = format!("/namespaces/org-a/people/{}", caller.person_id);
    assert_host_withdrawal_preview(&accounts, &path, token(&dana)?).await?;
    response_json(
        auth_request(
            &accounts,
            Method::DELETE,
            &path,
            json!({"confirm":true}),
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
    let started = call_session_start(auth, &tool).await?;
    let started = response_json(started, StatusCode::FORBIDDEN).await?;
    assert_eq!(started["code"], "agent.declined");
    Ok(())
}

async fn assert_host_withdrawal_preview(
    auth: &lorebay_auth::AuthState,
    path: &str,
    bearer: &str,
) -> Result<()> {
    let preview = response_json(
        auth_request(
            auth,
            Method::DELETE,
            path,
            json!({"confirm":false}),
            Some(bearer),
        )
        .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    let items = preview["preview"].as_array().context("removal preview")?;
    assert!(items.contains(
        &json!({"kind":"withdrawn_requests","space_id":null,"space_name":null,"count":1})
    ));
    assert!(items.contains(&json!({"kind":"private_tasks","tasks_canceled":0,"planned_tasks_returned":0,"requests_withdrawn":1,"goals_released":0,"spaces":1})));
    assert!(items.iter().all(|item| item["kind"] != "requests"));
    Ok(())
}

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

pub(super) async fn declared_connection(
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
    reason = "a call before cleanup and a refresh beside it, followed by terminal cleanup"
)]
async fn activity_and_racing_refresh_survive_cleanup(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    original: &lorebay_auth::AuthState,
    person: &Value,
) -> Result<()> {
    let mut auth = original.clone();
    auth.agent_timers = lorebay_auth::AgentSignInTimers {
        unused: Duration::from_secs(1),
        disconnect: Duration::from_secs(20),
        ended_shown_for: Duration::from_secs(30 * 86_400),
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
        // A call's check takes no lock, so only a refresh can queue behind cleanup.
        let cleaned = if refresh {
            let (activity, cleanup, client_id) = (auth.clone(), auth.clone(), client.clone());
            let credential = tool["refresh_token"]
                .as_str()
                .context("refresh credential")?
                .to_owned();
            let (accepted, cleaned) = super::tokens::race_with_parent_lock(
                db,
                &auth,
                ("account", super::helpers::token_sub(person)?),
                move || async move {
                    super::tokens::refresh_oauth_response(&activity, &client_id, &credential).await
                },
                move || async move { super::tokens::run_cleanup(&cleanup).await },
            )
            .await?;
            tool = response_json(accepted, StatusCode::OK).await?;
            cleaned
        } else {
            response_json(call_session_start(&auth, &tool).await?, StatusCode::OK).await?;
            super::tokens::run_cleanup(&auth).await?
        };
        assert_eq!(cleaned.agent_sign_ins, 0);
        let row = connection_history(&auth, person, sid).await?;
        assert_eq!(row["state"], "live");
        let called_at = serde_json::to_value(lorebay_http::ApiTime(
            chrono::DateTime::<chrono::Utc>::from(at),
        ))?;
        assert_eq!(row["last_used_at"], called_at);
        if !refresh {
            assert_eq!(row["first_used_at"], called_at);
        }
        super::tokens::run_cleanup(&auth).await?;
        assert_eq!(
            connection_history(&auth, person, sid).await?["state"],
            "live"
        );
    }
    harness
        .clock
        .set(auth.clock.now() + Duration::from_secs(20));
    assert_eq!(super::tokens::run_cleanup(&auth).await?.agent_sign_ins, 1);
    let refused = call_session_start(&auth, &tool).await?;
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

impl CallerPolicy for JoinLimit {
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
            let join = matches!(call.target, CallTarget::AgentJoin { .. });
            let refuse = match self {
                Self::Admissions => call.operation == CallOperation::Read("get_agent_admissions"),
                Self::Join => {
                    anyhow::ensure!(
                        !join || call.space.is_some(),
                        "policy received a hidden join target"
                    );
                    join
                }
                Self::PersonJoin => {
                    !call.caller.is_agent()
                        && call.operation == CallOperation::Write(WriteOperation::JoinSpace)
                }
                Self::CreateSpace | Self::LockedRole(_) | Self::Members => false,
                Self::Observe(calls) => {
                    if join {
                        calls.fetch_add(1, Ordering::SeqCst);
                    }
                    false
                }
            };
            Ok(join_limit_answer(refuse))
        })
    }
}

#[derive(Debug)]
pub(super) enum JoinLimit {
    Admissions,
    CreateSpace,
    Join,
    LockedRole(Uuid),
    Members,
    Observe(Arc<AtomicUsize>),
    PersonJoin,
}

fn join_limit_answer(refuse: bool) -> Allowance {
    if refuse {
        Allowance::Refused(
            lorebay_core::Refusal::builder()
                .kind(lorebay_core::RefusalKind::Limit)
                .code("test.join_limit")
                .sentence(message!(messages, "test-join-limit"))
                .build(),
        )
    } else {
        Allowance::Allowed
    }
}

impl lorebay_core::Entitlements for JoinLimit {
    fn allow<'a>(
        &'a self,
        transaction: &'a sea_orm::DatabaseTransaction,
        ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            if matches!(self, Self::CreateSpace) && ask.caller.is_some_and(Caller::is_agent) {
                return Ok(Allowance::Refused(
                    lorebay_core::Refusal::builder()
                        .kind(lorebay_core::RefusalKind::Limit)
                        .code("test.join_limit")
                        .sentence("Ask your person about the space limit.")
                        .build(),
                ));
            }
            if let Self::LockedRole(person) = self {
                let hash = Func::cust(Alias::new("hashtextextended"))
                    .args([Expr::val(person.to_string()), Expr::val(0_i64)]);
                transaction
                    .execute(
                        &Query::select()
                            .expr(Func::cust(Alias::new("pg_advisory_xact_lock")).arg(hash))
                            .to_owned(),
                    )
                    .await?;
                return Ok(join_limit_answer(!ask.caller.is_some_and(|caller| {
                    caller.org_role == Some(lorebay_core::OrgRole::Admin)
                })));
            }
            Ok(join_limit_answer(
                matches!(self, Self::CreateSpace)
                    || matches!(self, Self::Join) && ask.operation == WriteOperation::JoinSpace
                    || matches!(self, Self::Members) && ask.operation == WriteOperation::AddMember,
            ))
        })
    }

    fn audit_enabled<'a>(
        &'a self,
        _connection: &'a sea_orm::DatabaseExecutor<'a>,
        _tenant_id: uuid::Uuid,
        _at: chrono::DateTime<chrono::Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async { Ok(false) })
    }

    fn capabilities(&self) -> lorebay_core::EntitlementsCapabilities {
        let operations: &[WriteOperation] = match self {
            Self::CreateSpace => &[WriteOperation::CreateSpace],
            Self::Members => &[WriteOperation::AddMember],
            _ => &[WriteOperation::JoinSpace, WriteOperation::ChangePerson],
        };
        lorebay_core::EntitlementsCapabilities::builder()
            .limits_shown(false)
            .operations(operations)
            .build()
    }

    fn limits<'a>(
        &'a self,
        _connection: &'a sea_orm::DatabaseExecutor<'a>,
        _subject: lorebay_core::LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<lorebay_core::Limit>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn preview<'a>(
        &'a self,
        _connection: &'a sea_orm::DatabaseExecutor<'a>,
        ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<lorebay_core::Preview>> {
        let limited = if matches!(self, Self::Members) {
            WriteOperation::AddMember
        } else {
            WriteOperation::JoinSpace
        };
        let refusal = (ask.operation == limited).then(|| {
            lorebay_core::Refusal::builder()
                .kind(lorebay_core::RefusalKind::Limit)
                .code("test.join_limit")
                .sentence(message!(messages, "test-join-limit"))
                .build()
        });
        Box::pin(async move {
            Ok(lorebay_core::Preview {
                lines: Vec::new(),
                refusal,
            })
        })
    }

    fn check_store<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _store: &'a lorebay_core::StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async { Ok(Allowance::Allowed) })
    }

    fn settle_store<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _store_id: uuid::Uuid,
        _size: Option<u64>,
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn free_bytes<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        _freed: &'a [lorebay_core::FreedBytes],
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

struct RetentionWindowSeed {
    s0: Value,
    s1: Value,
    s3: Value,
    s4: Value,
    s5: Value,
    c4: String,
    sid0: String,
    sid1: String,
    sid2: String,
    sid3: String,
    sid4: String,
    sid5: String,
    alpha: String,
    beta: String,
    c0: String,
    c1: String,
    c3: String,
    c5: String,
}

/// Past the default, for scenarios that connect many tools in one hour.
const MANY_STARTS: NonZeroU32 = NonZeroU32::new(50).unwrap();

/// The longest access token a server issues.
const LONGEST_ACCESS_TOKEN: Duration = Duration::from_secs(86_400);

#[tokio::test]
async fn deleted_org_agent_call_names_deletion_until_retention() -> Result<()> {
    with_database(async |db| {
        let one_hour = Duration::from_secs(3_600);
        let org = past_org_id(1);
        let (harness, auth) =
            setup_retention_org_with_window(db, org, "org-a", one_hour, Some("24h")).await?;
        // The deletion is stamped by the database's clock, so the test clock starts at real time.
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let person = cli_sign_in(&auth, "alice").await?;
        let (_, tool) = connect_client_for_retention(&auth, token(&person)?, "Gone").await?;
        lorebay_auth::delete_org_tenant(&auth, None, &org.to_string()).await?;
        assert_eq!(
            assert_agent_ended_detail(&harness.parts, token(&tool)?).await?,
            "This tool's connection ended because its org was deleted. It can't work there now."
        );
        harness.clock.set(t0 + Duration::from_secs(7_200));
        assert!(
            resolve_agent(&harness.parts, token(&tool)?)
                .await?
                .is_none()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn deleted_org_expired_agent_token_names_deletion_until_retention() -> Result<()> {
    with_database(async |db| {
        let one_hour = Duration::from_secs(3_600);
        let org = past_org_id(1);
        // The default access token lives 15 minutes, and a minute's leeway.
        let (harness, auth) =
            setup_retention_org_with_window(db, org, "org-a", one_hour, None).await?;
        // The deletion is stamped by the database's clock, so the test clock starts at real time.
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let person = cli_sign_in(&auth, "alice").await?;
        let (_, tool) = connect_client_for_retention(&auth, token(&person)?, "Gone").await?;
        lorebay_auth::delete_org_tenant(&auth, None, &org.to_string()).await?;
        harness.clock.set(t0 + Duration::from_secs(17 * 60));
        assert_eq!(
            assert_agent_ended_detail(&harness.parts, token(&tool)?).await?,
            "This tool's connection ended because its org was deleted. It can't work there now."
        );
        harness.clock.set(t0 + Duration::from_secs(7_200));
        assert!(
            resolve_agent(&harness.parts, token(&tool)?)
                .await?
                .is_none()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn sign_in_retention_boundary_filters_lists_reads_and_unexpired_tokens() -> Result<()> {
    with_database(async |db| {
        verify_retention_matrix_for_window(db, None, Duration::from_secs(30 * 86_400)).await
    })
    .await?;
    with_database(async |db| {
        let one_hour = Duration::from_secs(3_600);
        verify_retention_matrix_for_window(db, Some(one_hour), one_hour).await
    })
    .await?;
    with_database(async |db| verify_submillisecond_sweep_agreement(db).await).await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BetaAgentVisibility {
    Hidden,
    ListedWithEmptySignIns,
}

async fn verify_retention_matrix_for_window(
    db: &super::helpers::TestDatabase,
    override_window: Option<Duration>,
    window: Duration,
) -> Result<()> {
    let mut harness = AuthHarness::new(db).await?;
    let timers = match override_window {
        Some(custom) => super::helpers::timers_with_retention(custom),
        None => super::helpers::agent_timers(),
    };
    harness.sign_in.advanced.access_token = Some("24h".into());
    harness
        .configure_with_timers(
            harness.state.config.clone(),
            timers,
            harness.store.clone(),
            Vec::new(),
        )
        .await?;
    harness.state.settings.agent_sign_in_rate_limit = MANY_STARTS;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let person = cli_sign_in(&auth, "alice").await?;
    let seed = seed_retention_window_cases(&auth, &harness.clock, &person, t0).await?;
    verify_exact_window_boundary(&auth, &harness.clock, &seed, (t0, window)).await?;
    let beta_visibility = if override_window.is_some() {
        BetaAgentVisibility::ListedWithEmptySignIns
    } else {
        BetaAgentVisibility::Hidden
    };
    verify_past_window_cutoff(&auth, &harness.clock, &seed, (t0, window, beta_visibility)).await
}

async fn verify_submillisecond_sweep_agreement(db: &super::helpers::TestDatabase) -> Result<()> {
    let one_hour = Duration::from_secs(3_600);
    let (harness, auth) =
        setup_retention_org_with_window(db, past_org_id(2), "org-b", one_hour, Some("24h")).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0 - Duration::from_secs(10));
    let person = cli_sign_in(&auth, "alice").await?;
    let (_c_old, s_old) = connect_client_for_retention(&auth, token(&person)?, "SubMsOld").await?;
    let sid_old = token_sid(&s_old)?.to_string();
    disconnect_in_org(&auth, "org-b", token(&person)?, &sid_old).await?;
    harness.clock.set(t0);
    let (_c_eq, s_eq) = connect_client_for_retention(&auth, token(&person)?, "SubMsEq").await?;
    let sid_eq = token_sid(&s_eq)?.to_string();
    disconnect_in_org(&auth, "org-b", token(&person)?, &sid_eq).await?;
    harness
        .clock
        .set(t0 + one_hour + Duration::from_micros(500));
    auth_json(
        &auth,
        (Method::GET, &format!("/namespaces/org-b/sign-ins/{sid_eq}")),
        Value::Null,
        Some(token(&person)?),
        StatusCode::OK,
    )
    .await?;
    sweep_auth_retention(&harness, &auth, "org-b", one_hour, (&person, &sid_old)).await?;
    let mut widened = auth.clone();
    widened.agent_timers.ended_shown_for = Duration::from_secs(3_650 * 86_400);
    auth_json(
        &widened,
        (Method::GET, &format!("/namespaces/org-b/sign-ins/{sid_eq}")),
        Value::Null,
        Some(token(&person)?),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn disconnect_in_org(
    auth: &lorebay_auth::AuthState,
    org: &str,
    bearer: &str,
    sid: &str,
) -> Result<()> {
    auth_json(
        auth,
        (
            Method::POST,
            &format!("/namespaces/{org}/sign-ins/{sid}/disconnect"),
        ),
        json!({"confirm": true}),
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

pub(super) async fn join_agent_id(
    auth: &lorebay_auth::AuthState,
    prompt: &SpaceJoinPrompt,
    agent_tok: &Value,
    name: &str,
) -> Result<String> {
    let joined = join(
        auth,
        token(agent_tok)?,
        (&prompt.space.id, &prompt.join_code),
        name,
        StatusCode::OK,
    )
    .await?;
    Ok(joined["agent"]["id"]
        .as_str()
        .context("agent id")?
        .to_owned())
}

async fn seed_retention_window_cases(
    auth: &lorebay_auth::AuthState,
    clock: &super::helpers::SettableClock,
    person: &Value,
    t0: SystemTime,
) -> Result<RetentionWindowSeed> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let (c0, s0) = connect_client_for_retention(auth, token(person)?, "Ret Unnamed").await?;
    let (c1, s1) = connect_client_for_retention(auth, token(person)?, "Ret Shared").await?;
    let (_c2, s2) = connect_client_for_retention(auth, token(person)?, "Ret 2").await?;
    let (c3, s3) = connect_client_for_retention(auth, token(person)?, "Ret 3").await?;
    let (c4, s4) = connect_client_for_retention(auth, token(person)?, "Ret Shared").await?;
    let (c5, s5) = connect_client_for_retention(auth, token(person)?, "Ret 5").await?;
    let (sid0, sid1, sid2, sid3, sid4, sid5) = (
        token_sid(&s0)?,
        token_sid(&s1)?,
        token_sid(&s2)?,
        token_sid(&s3)?,
        token_sid(&s4)?,
        token_sid(&s5)?,
    );
    let alpha = join_agent_id(auth, &prompt, &s1, "Alpha").await?;
    handoff_connect_existing_agent(auth, (&prompt, &s4), &alpha).await?;
    let beta = join_agent_id(auth, &prompt, &s3, "Beta").await?;
    disconnect_sign_in_ok(auth, token(person)?, &sid0.to_string()).await?;
    disconnect_sign_in_ok(auth, token(person)?, &sid1.to_string()).await?;
    disconnect_agent_ok(auth, token(person)?, &beta).await?;
    clock.set(t0 + Duration::from_millis(1));
    disconnect_sign_in_ok(auth, token(person)?, &sid5.to_string()).await?;
    clock.set(t0 + Duration::from_millis(2));
    disconnect_sign_in_ok(auth, token(person)?, &sid2.to_string()).await?;
    Ok(RetentionWindowSeed {
        s0,
        s1,
        s3,
        s4,
        s5,
        c4,
        sid0: sid0.to_string(),
        sid1: sid1.to_string(),
        sid2: sid2.to_string(),
        sid3: sid3.to_string(),
        sid4: sid4.to_string(),
        sid5: sid5.to_string(),
        alpha,
        beta,
        c0,
        c1,
        c3,
        c5,
    })
}

async fn handoff_connect_existing_agent(
    auth: &lorebay_auth::AuthState,
    (prompt, agent_tokens): (&SpaceJoinPrompt, &Value),
    agent_id: &str,
) -> Result<()> {
    let waiting = join(
        auth,
        token(agent_tokens)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::ACCEPTED,
    )
    .await?;
    let browser = create_browser_session(auth, "alice").await?;
    let (_, req, _) = read_hand_off(auth, token(&browser)?, &waiting).await?;
    response_json(
        auth_request(
            auth,
            Method::POST,
            "/namespaces/org-a/sign-ins",
            json!({"request": req, "decision": "connect", "agent": agent_id, "name": "Alpha", "posts": false}),
            Some(token(&browser)?),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(())
}

async fn connect_client_for_retention(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    name: &str,
) -> Result<(String, Value)> {
    let (client, code) = register_and_authorize(auth, bearer, name).await?;
    let tokens = response_json(
        exchange_code_response(auth, &client, &code).await?,
        StatusCode::OK,
    )
    .await?;
    Ok((client, tokens))
}

async fn disconnect_sign_in_ok(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    sid: &str,
) -> Result<()> {
    response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/sign-ins/{sid}/disconnect"),
            json!({"confirm": true}),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn disconnect_agent_ok(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    agent: &str,
) -> Result<()> {
    response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/agents/{agent}/disconnect"),
            json!({"confirm": true}),
            Some(bearer),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn verify_exact_window_boundary(
    auth: &lorebay_auth::AuthState,
    clock: &super::helpers::SettableClock,
    seed: &RetentionWindowSeed,
    (t0, window): (SystemTime, Duration),
) -> Result<()> {
    clock.set(t0 + window);
    let person = &cli_sign_in(auth, "alice").await?;
    // Past the longest access token, an ended sign-in's token no longer gives its reason.
    let ended_code = if window < LONGEST_ACCESS_TOKEN {
        "agent_sign_in.ended"
    } else {
        "auth.unauthorized"
    };
    assert_equality_reads_and_tokens(auth, (person, ended_code), seed).await?;
    clock.set(t0 + window + Duration::from_micros(500));
    auth_json(
        auth,
        (
            Method::GET,
            &format!("/namespaces/org-a/sign-ins/{}", seed.sid0),
        ),
        Value::Null,
        Some(token(person)?),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn assert_equality_reads_and_tokens(
    auth: &lorebay_auth::AuthState,
    (person, ended_code): (&Value, &str),
    seed: &RetentionWindowSeed,
) -> Result<()> {
    for sid in [&seed.sid0, &seed.sid1, &seed.sid3] {
        auth_json(
            auth,
            (Method::GET, &format!("/namespaces/org-a/sign-ins/{sid}")),
            Value::Null,
            Some(token(person)?),
            StatusCode::OK,
        )
        .await?;
    }
    for sid in [&seed.sid0, &seed.sid1] {
        disconnect_sign_in_ok(auth, token(person)?, sid).await?;
    }
    for (client, tok) in [(&seed.c0, &seed.s0), (&seed.c1, &seed.s1)] {
        let ended = auth_json(
            auth,
            (Method::GET, "/namespaces/org-a/session-start"),
            Value::Null,
            Some(token(tok)?),
            StatusCode::UNAUTHORIZED,
        )
        .await?;
        assert_eq!(ended["code"], ended_code);
        assert_eq!(ended["exit_code"], 3);
        assert_refresh_invalid_grant(auth, client, tok).await?;
    }
    let ids = paginate_sign_ins_limit_two(auth, token(person)?).await?;
    assert_eq!(
        ids,
        vec![
            seed.sid4.clone(),
            seed.sid5.clone(),
            seed.sid3.clone(),
            seed.sid2.clone(),
            seed.sid1.clone(),
            seed.sid0.clone(),
        ]
    );
    assert_embedded_agent_sign_ins(
        auth,
        token(person)?,
        &seed.alpha,
        &[seed.sid4.as_str(), seed.sid1.as_str()],
    )
    .await?;
    assert_embedded_agent_sign_ins(auth, token(person)?, &seed.beta, &[seed.sid3.as_str()]).await
}

async fn verify_past_window_cutoff(
    auth: &lorebay_auth::AuthState,
    clock: &super::helpers::SettableClock,
    seed: &RetentionWindowSeed,
    (t0, window, beta_visibility): (SystemTime, Duration, BetaAgentVisibility),
) -> Result<()> {
    clock.set(t0 + window + Duration::from_millis(1));
    let person = &cli_sign_in(auth, "alice").await?;
    let ids = paginate_sign_ins_limit_two(auth, token(person)?).await?;
    assert_eq!(
        ids,
        vec![seed.sid4.clone(), seed.sid5.clone(), seed.sid2.clone()]
    );
    assert_expired_sign_ins_hidden_and_unauthorized(auth, person, seed).await?;
    assert_boundary_s5_and_agents(auth, person, seed, (window, beta_visibility)).await
}

async fn assert_expired_sign_ins_hidden_and_unauthorized(
    auth: &lorebay_auth::AuthState,
    person: &Value,
    seed: &RetentionWindowSeed,
) -> Result<()> {
    for expired in [&seed.sid0, &seed.sid1, &seed.sid3] {
        let missing = auth_json(
            auth,
            (
                Method::GET,
                &format!("/namespaces/org-a/sign-ins/{expired}"),
            ),
            Value::Null,
            Some(token(person)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(
            (missing["code"].as_str(), missing["exit_code"].as_u64()),
            (Some("not_found.generic"), Some(4))
        );
        let fresh_dc = auth_json(
            auth,
            (
                Method::POST,
                &format!("/namespaces/org-a/sign-ins/{expired}/disconnect"),
            ),
            json!({"confirm": true}),
            Some(token(person)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(
            (fresh_dc["code"].as_str(), fresh_dc["exit_code"].as_u64()),
            (Some("not_found.generic"), Some(4))
        );
    }
    for expired_tok in [&seed.s0, &seed.s1, &seed.s3] {
        for path in [
            "/namespaces/org-a/session-start",
            "/namespaces/org-a/people",
        ] {
            let unauth = auth_json(
                auth,
                (Method::GET, path),
                Value::Null,
                Some(token(expired_tok)?),
                StatusCode::UNAUTHORIZED,
            )
            .await?;
            assert_eq!(
                (unauth["code"].as_str(), unauth["exit_code"].as_u64()),
                (Some("auth.unauthorized"), Some(3))
            );
        }
    }
    assert_refresh_invalid_grant(auth, &seed.c0, &seed.s0).await?;
    assert_refresh_invalid_grant(auth, &seed.c1, &seed.s1).await?;
    assert_refresh_invalid_grant(auth, &seed.c3, &seed.s3).await
}

async fn assert_embedded_agent_sign_ins(
    auth: &lorebay_auth::AuthState,
    tok: &str,
    agent_id: &str,
    expected: &[&str],
) -> Result<()> {
    let expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(agent_sign_in_ids(auth, tok, agent_id).await?, expected);
    let listed = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/agents"),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    let entry = listed["items"]
        .as_array()
        .context("list_agents items")?
        .iter()
        .find(|row| row["id"] == agent_id)
        .context("agent missing from list_agents")?;
    let embedded: Vec<String> = entry["sign_ins"]
        .as_array()
        .context("list_agents sign_ins")?
        .iter()
        .filter_map(|row| row["id"].as_str().map(ToOwned::to_owned))
        .collect();
    assert_eq!(embedded, expected);
    Ok(())
}

async fn agent_sign_in_ids(
    auth: &lorebay_auth::AuthState,
    tok: &str,
    agent_id: &str,
) -> Result<Vec<String>> {
    let path = format!("/namespaces/org-a/agents/{agent_id}");
    let body = auth_json(
        auth,
        (Method::GET, &path),
        Value::Null,
        Some(tok),
        StatusCode::OK,
    )
    .await?;
    Ok(body["sign_ins"]
        .as_array()
        .context("sign_ins")?
        .iter()
        .filter_map(|row| row["id"].as_str().map(ToOwned::to_owned))
        .collect())
}

async fn assert_boundary_s5_and_agents(
    auth: &lorebay_auth::AuthState,
    person: &Value,
    seed: &RetentionWindowSeed,
    (window, beta_visibility): (Duration, BetaAgentVisibility),
) -> Result<()> {
    let sid5_path = format!("/namespaces/org-a/sign-ins/{}", seed.sid5);
    auth_json(
        auth,
        (Method::GET, &sid5_path),
        Value::Null,
        Some(token(person)?),
        StatusCode::OK,
    )
    .await?;
    let s5_ended = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/session-start"),
        Value::Null,
        Some(token(&seed.s5)?),
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    // Past the longest access token, only a refresh gives the live sign-in a usable one.
    let (ended_code, live) = if window < LONGEST_ACCESS_TOKEN {
        ("agent_sign_in.ended", seed.s4.clone())
    } else {
        (
            "auth.unauthorized",
            refreshed(auth, &seed.c4, &seed.s4).await?,
        )
    };
    assert_eq!(s5_ended["code"], ended_code);
    assert_eq!(s5_ended["exit_code"], 3);
    assert_refresh_invalid_grant(auth, &seed.c5, &seed.s5).await?;
    assert!(start(auth, token(&live)?, "").await?.get("agent").is_some());
    assert_embedded_agent_sign_ins(auth, token(person)?, &seed.alpha, &[seed.sid4.as_str()])
        .await?;
    assert_eq!(
        agent_sign_in_ids(auth, token(person)?, &seed.beta).await?,
        Vec::<String>::new()
    );
    match beta_visibility {
        BetaAgentVisibility::ListedWithEmptySignIns => {
            assert_embedded_agent_sign_ins(auth, token(person)?, &seed.beta, &[]).await
        }
        BetaAgentVisibility::Hidden => {
            let listed = auth_json(
                auth,
                (Method::GET, "/namespaces/org-a/agents"),
                Value::Null,
                Some(token(person)?),
                StatusCode::OK,
            )
            .await?;
            assert!(
                listed["items"]
                    .as_array()
                    .context("list_agents items")?
                    .iter()
                    .all(|row| row["id"] != seed.beta)
            );
            Ok(())
        }
    }
}

async fn setup_retention_org_with_window(
    db: &super::helpers::TestDatabase,
    org_id: Uuid,
    slug: &str,
    window: Duration,
    access_token: Option<&str>,
) -> Result<(AuthHarness, lorebay_auth::AuthState)> {
    let mut harness = AuthHarness::new(db).await?;
    harness.sign_in.advanced.access_token = access_token.map(Into::into);
    harness
        .configure_with_timers(
            harness.state.config.clone(),
            super::helpers::timers_with_retention(window),
            harness.store.clone(),
            Vec::new(),
        )
        .await?;
    harness.state.settings.agent_sign_in_rate_limit = MANY_STARTS;
    harness.create_org(org_id, slug).await?;
    let (auth, _) = harness.apply_org(org_id, slug, &["alice"]).await?;
    Ok((harness, auth))
}

async fn refreshed(auth: &lorebay_auth::AuthState, client: &str, tokens: &Value) -> Result<Value> {
    let refresh = tokens["refresh_token"]
        .as_str()
        .context("missing refresh_token")?;
    response_json(
        auth_request(
            auth,
            Method::POST,
            "/oauth/token",
            json!({"grant_type": "refresh_token", "client_id": client, "refresh_token": refresh}),
            None,
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

async fn assert_refresh_invalid_grant(
    auth: &lorebay_auth::AuthState,
    client: &str,
    tokens: &Value,
) -> Result<()> {
    let refresh = tokens["refresh_token"]
        .as_str()
        .context("missing refresh_token")?;
    let refused = response_json(
        auth_request(
            auth,
            Method::POST,
            "/oauth/token",
            json!({"grant_type": "refresh_token", "client_id": client, "refresh_token": refresh}),
            None,
        )
        .await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(refused["error"], "invalid_grant");
    Ok(())
}

async fn paginate_sign_ins_limit_two(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
) -> Result<Vec<String>> {
    let mut collected = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let path = match &cursor {
            Some(c) => format!("/namespaces/org-a/sign-ins?limit=2&cursor={c}"),
            None => "/namespaces/org-a/sign-ins?limit=2".to_owned(),
        };
        let page = response_json(
            auth_request(auth, Method::GET, &path, Value::Null, Some(bearer)).await?,
            StatusCode::OK,
        )
        .await?;
        let items = page["items"].as_array().context("sign-in page items")?;
        if let Some(next) = page["next_cursor"].as_str() {
            assert_eq!(items.len(), 2, "cursor page before last must stay full");
            cursor = Some(next.to_owned());
        } else {
            cursor = None;
        }
        for item in items {
            collected.push(item["id"].as_str().context("sign-in item id")?.to_owned());
        }
        if cursor.is_none() {
            break;
        }
    }
    Ok(collected)
}

#[tokio::test]
async fn list_sign_ins_orders_like_list_agent_sign_ins() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let seed = seed_sign_in_order(&auth, &harness.clock).await?;
        let bearer = token(&seed.person)?;
        let whole = sign_in_items(&auth, bearer, "/namespaces/org-a/sign-ins").await?;
        assert_eq!(sign_in_ids(&whole), seed.all);
        assert_eq!(
            whole
                .iter()
                .map(|row| (row["state"].as_str(), Value::is_null(&row["last_used_at"])))
                .collect::<Vec<_>>(),
            [
                (Some("live"), false),
                (Some("live"), true),
                (Some("live"), false),
                (Some("live"), true),
                (Some("unused"), false),
                (Some("disconnected"), false),
                (Some("disconnected"), false),
                (Some("disconnected"), false),
            ]
        );
        assert_eq!(paginate_sign_ins_limit_two(&auth, bearer).await?, seed.all);
        let path = format!("/namespaces/org-a/agents/{}/sign-ins", seed.agent);
        let agents_own = sign_in_items(&auth, bearer, &path).await?;
        assert_eq!(sign_in_ids(&agents_own), seed.linked);
        let linked: Vec<&str> = seed.linked.iter().map(String::as_str).collect();
        assert_embedded_agent_sign_ins(&auth, bearer, &seed.agent, &linked).await
    })
    .await
}

#[tokio::test]
async fn list_sign_ins_refuses_cursor_from_id_order() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bearer = token(&alice)?;
        connection(&auth, bearer, "Workbench").await?;
        connection(&auth, bearer, "Notebook").await?;
        let path = "/namespaces/org-a/sign-ins?limit=1";
        let first = auth_json(
            &auth,
            (Method::GET, path),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        let cursor = first["next_cursor"].as_str().context("next cursor")?;
        // ID order issued the sort key `i0` under this binding and row ID; `s2:0` names no group.
        let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor)?)?;
        let (bound_row, _) = decoded.rsplit_once('\n').context("cursor sort key")?;
        for sort_key in ["i0", "s2:0"] {
            let altered = URL_SAFE_NO_PAD.encode(format!("{bound_row}\n{sort_key}"));
            let refused = auth_json(
                &auth,
                (Method::GET, &format!("{path}&cursor={altered}")),
                Value::Null,
                Some(bearer),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await?;
            assert_eq!(refused["code"], "validation.failed");
            assert_eq!(refused["errors"][0]["field"], "cursor");
        }
        Ok(())
    })
    .await
}

struct SignInOrderSeed {
    person: Value,
    agent: String,
    all: Vec<String>,
    linked: Vec<String>,
}

/// Leaves Alpha one expired and one unused sign-in, then adds the rest 92 days on.
async fn seed_sign_in_order(
    auth: &AuthState,
    clock: &super::helpers::SettableClock,
) -> Result<SignInOrderSeed> {
    let day = Duration::from_secs(86_400);
    let start_at = aligned_now()?;
    clock.set(start_at);
    let person = cli_sign_in(auth, "alice").await?;
    let prompt = team_prompt(auth, &person).await?;
    let first = connection(auth, token(&person)?, "Workbench").await?;
    let agent = join_agent_id(auth, &prompt, &first, "Alpha").await?;
    let expired = token_sid(&first)?.to_string();

    clock.set(start_at + day * 46);
    let person = cli_sign_in(auth, "alice").await?;
    let (unused, _) = linked_sign_in(auth, &person, (&prompt, &agent)).await?;

    let now = start_at + day * 92;
    clock.set(now);
    let person = cli_sign_in(auth, "alice").await?;
    let at = |seconds| clock.set(now + Duration::from_secs(seconds));
    at(10);
    let (used_twice, tool) = linked_sign_in(auth, &person, (&prompt, &agent)).await?;
    at(20);
    let never_older = connection(auth, token(&person)?, "Never older").await?;
    at(30);
    let (used_once, _) = linked_sign_in(auth, &person, (&prompt, &agent)).await?;
    at(40);
    let never_newer = connection(auth, token(&person)?, "Never newer").await?;
    at(80);
    start(auth, token(&tool)?, "").await?;
    at(90);
    let mut tied = Vec::new();
    for _ in 0..2 {
        let (sid, _) = linked_sign_in(auth, &person, (&prompt, &agent)).await?;
        disconnect_sign_in_ok(auth, token(&person)?, &sid).await?;
        tied.push(sid);
    }
    tied.sort_by(|a, b| b.cmp(a));
    let never_newer = token_sid(&never_newer)?.to_string();
    let never_older = token_sid(&never_older)?.to_string();
    let linked = [
        vec![used_twice.clone(), used_once.clone(), unused.clone()],
        tied.clone(),
        vec![expired.clone()],
    ]
    .concat();
    let all = [
        vec![used_twice, never_newer, used_once, never_older, unused],
        tied,
        vec![expired],
    ]
    .concat();
    Ok(SignInOrderSeed {
        person,
        agent,
        all,
        linked,
    })
}

async fn linked_sign_in(
    auth: &AuthState,
    person: &Value,
    (prompt, agent_id): (&SpaceJoinPrompt, &str),
) -> Result<(String, Value)> {
    // An agent takes further sign-ins only from its first tool's vendor.
    let tokens = connection(auth, token(person)?, "Workbench").await?;
    handoff_connect_existing_agent(auth, (prompt, &tokens), agent_id).await?;
    Ok((token_sid(&tokens)?.to_string(), tokens))
}

async fn sign_in_items(auth: &AuthState, bearer: &str, path: &str) -> Result<Vec<Value>> {
    let page = auth_json(
        auth,
        (Method::GET, path),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    Ok(page["items"].as_array().context("sign-in items")?.clone())
}

fn sign_in_ids(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter_map(|row| row["id"].as_str().map(ToOwned::to_owned))
        .collect()
}

#[tokio::test]
async fn disconnect_sign_in_idempotency_replays_and_refusals() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        let timers = super::helpers::timers_with_retention(Duration::from_secs(3_600));
        harness.sign_in.advanced.access_token = Some("24h".into());
        harness
            .configure_with_timers(
                harness.state.config.clone(),
                timers,
                harness.store.clone(),
                Vec::new(),
            )
            .await?;
        harness.state.settings.agent_sign_in_rate_limit = MANY_STARTS;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let (sid1, alpha) = setup_shared_alpha_for_idempotency(&auth, &alice).await?;
        verify_disconnect_replay_phases(&harness, &auth, (&alice, &bob), (&sid1, &alpha), t0).await
    })
    .await
}

async fn setup_shared_alpha_for_idempotency(
    auth: &lorebay_auth::AuthState,
    alice: &Value,
) -> Result<(String, String)> {
    let owner = token_caller(auth, token(alice)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let (_, s1) = connect_client_for_retention(auth, token(alice)?, "Idem Shared").await?;
    let (_, s2) = connect_client_for_retention(auth, token(alice)?, "Idem Shared").await?;
    let alpha_join = join(
        auth,
        token(&s1)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::OK,
    )
    .await?;
    let alpha = alpha_join["agent"]["id"]
        .as_str()
        .context("alpha")?
        .to_owned();
    handoff_connect_existing_agent(auth, (&prompt, &s2), &alpha).await?;
    Ok((token_sid(&s1)?.to_string(), alpha))
}

async fn post_keyed_json(
    auth: &lorebay_auth::AuthState,
    path: &str,
    body: Value,
    (bearer, key): (&str, &str),
    status: StatusCode,
) -> Result<Value> {
    let headers = [("idempotency-key", key)];
    response_json(
        auth_request_with_headers(auth, (Method::POST, path), body, Some(bearer), &headers).await?,
        status,
    )
    .await
}

async fn verify_disconnect_replay_phases(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    (alice, bob): (&Value, &Value),
    (sid1, alpha): (&str, &str),
    t0: SystemTime,
) -> Result<()> {
    let path = format!("/namespaces/org-a/sign-ins/{sid1}/disconnect");
    let replay_key = Uuid::now_v7().to_string();
    let confirm = json!({"confirm": true});
    let first = post_keyed_json(
        auth,
        &path,
        confirm.clone(),
        (token(alice)?, &replay_key),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(first["outcome"], "done");
    let ended = wait_for_events(auth.database.connection(), 1, |event| {
        event.kind == "agent_sign_in.disconnected"
    })
    .await?;
    let actor = ended[0].actor.as_ref().context("ending actor")?;
    assert_eq!(actor.channel, ActorChannel::Cli);
    let within_window = post_keyed_json(
        auth,
        &path,
        confirm.clone(),
        (token(alice)?, &replay_key),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(within_window["outcome"], "done");
    assert_eq!(within_window["agents"][0]["id"], alpha);
    let mismatch = post_keyed_json(
        auth,
        &path,
        json!({"confirm": false}),
        (token(alice)?, &replay_key),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(mismatch["code"], "idempotency.key_reused");
    let bob_refused = post_keyed_json(
        auth,
        &path,
        confirm.clone(),
        (token(bob)?, &replay_key),
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert_eq!(bob_refused["code"], "not_found.generic");
    harness
        .clock
        .set(t0 + Duration::from_secs(3_600) + Duration::from_millis(1));
    assert_replay_around_sweep((harness, auth), alice, (sid1, alpha), (&path, &replay_key)).await?;
    verify_removed_alice_disconnect_refused(harness, auth, alice, &path, &replay_key).await
}

async fn assert_replay_around_sweep(
    (harness, auth): (&AuthHarness, &lorebay_auth::AuthState),
    alice: &Value,
    (sid1, alpha): (&str, &str),
    (path, replay_key): (&str, &str),
) -> Result<()> {
    let confirm = json!({"confirm": true});
    let pre_sweep = post_keyed_json(
        auth,
        path,
        confirm.clone(),
        (token(alice)?, replay_key),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(pre_sweep["agents"][0]["id"], alpha);
    let fresh_key = Uuid::now_v7().to_string();
    let fresh = post_keyed_json(
        auth,
        path,
        confirm.clone(),
        (token(alice)?, &fresh_key),
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert_eq!(fresh["code"], "not_found.generic");
    sweep_auth_retention(
        harness,
        auth,
        "org-a",
        Duration::from_secs(3_600),
        (alice, sid1),
    )
    .await?;
    let post_sweep = post_keyed_json(
        auth,
        path,
        confirm,
        (token(alice)?, replay_key),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(post_sweep["outcome"], "done");
    assert_eq!(post_sweep["agents"][0]["id"], alpha);
    Ok(())
}

async fn verify_removed_alice_disconnect_refused(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    alice: &Value,
    path: &str,
    replay_key: &str,
) -> Result<()> {
    let alice_person = harness
        .people_in(auth.org_tenant.get().context("org")?)
        .await?
        .into_iter()
        .find(|p| p.username == "alice")
        .context("alice")?
        .id;
    let org_id = auth.org_tenant.get().context("org")?.to_owned();
    auth.library
        .run_write(async |write| remove_person(write, &org_id, &alice_person).await)
        .await?;
    let removed = auth_request_with_headers(
        auth,
        (Method::POST, path),
        json!({"confirm": true}),
        Some(token(alice)?),
        &[("idempotency-key", replay_key)],
    )
    .await?;
    assert!(matches!(
        removed.status(),
        StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND
    ));
    Ok(())
}

async fn sweep_auth_retention(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    org: &str,
    window: Duration,
    (bearer, deleted_sid): (&Value, &str),
) -> Result<()> {
    let leases: Arc<dyn lorebay_jobs::JobLeases> =
        Arc::new(lorebay_jobs::InProcessLeases::default());
    let mut numbers = super::helpers::settings(&harness.state.config)?;
    numbers.ended_sign_ins = window;
    let runner = JobRunner::start(
        lorebay_jobs::RunnerSettings::builder()
            .database(auth.database.clone())
            .leases(leases)
            .roles(vec![lorebay_jobs::ProcessRole::Work])
            .parts(harness.parts.clone())
            .build(),
        jobs(
            lorebay_auth::retention_rules(&numbers),
            harness.clock.clone(),
        ),
    )
    .await?;
    let mut widened = auth.clone();
    widened.agent_timers.ended_shown_for = Duration::from_secs(3_650 * 86_400);
    let path = format!("/namespaces/{org}/sign-ins/{deleted_sid}");
    timeout(Duration::from_secs(10), async {
        loop {
            let response = auth_request(
                &widened,
                Method::GET,
                &path,
                Value::Null,
                Some(token(bearer)?),
            )
            .await?;
            if response.status() == StatusCode::NOT_FOUND {
                return Ok::<(), anyhow::Error>(());
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await??;
    runner.stop().await;
    Ok(())
}

#[tokio::test]
async fn retention_isolates_agent_and_browser_fixed_windows() -> Result<()> {
    with_database(async |db| verify_short_sign_in_keeps_thirty_day_agent(db).await).await?;
    with_database(async |db| verify_long_sign_in_sweeps_thirty_day_browser_session(db).await).await
}

async fn verify_short_sign_in_keeps_thirty_day_agent(
    db: &super::helpers::TestDatabase,
) -> Result<()> {
    let one_hour = Duration::from_secs(3_600);
    let org = past_org_id(1);
    let (harness, auth) =
        setup_retention_org_with_window(db, org, "org-a", one_hour, Some("24h")).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let person = cli_sign_in(&auth, "alice").await?;
    let owner = token_caller(&auth, token(&person)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let (_, s1) = connect_client_for_retention(&auth, token(&person)?, "Iso Short").await?;
    let sid1 = token_sid(&s1)?.to_string();
    let alpha = join_agent_id(&auth, &prompt, &s1, "IsoAgent").await?;
    let agent_caller = super::helpers::resolve_agent(&harness.parts, token(&s1)?)
        .await?
        .context("resolved agent caller")?;
    let delivered = lorebay_core::deliver_session(
        &auth.library,
        &agent_caller,
        CallTarget::Space("team"),
        lorebay_core::DeliveryRequest::builder()
            .mode(lorebay_core::DeliveryMode::Ordinary)
            .selection(lorebay_core::DeliveryAgentSource::Implicit)
            .build(),
    )
    .await?;
    assert!(
        delivered.is_none(),
        "join already delivered the default session"
    );
    assert_eq!(
        count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
        1
    );
    disconnect_agent_ok(&auth, token(&person)?, &alpha).await?;
    harness.clock.set(t0 + Duration::from_secs(7_200));
    sweep_auth_retention(&harness, &auth, "org-a", one_hour, (&person, &sid1)).await?;
    assert_eq!(
        count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
        0,
        "retention deletes delivery rows before parent sign-in links"
    );
    assert_agent_kept_then_expired(&harness, &auth, &person, &alpha, t0).await
}

async fn assert_agent_kept_then_expired(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    person: &Value,
    alpha: &str,
    t0: SystemTime,
) -> Result<()> {
    let detail = auth_json(
        auth,
        (Method::GET, &format!("/namespaces/org-a/agents/{alpha}")),
        Value::Null,
        Some(token(person)?),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(detail["state"], "disconnected");
    assert_eq!(detail["waiting"], json!([]));
    assert!(detail["vendor"].get("strength").is_none(), "{detail}");
    let kept = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/agents"),
        Value::Null,
        Some(token(person)?),
        StatusCode::OK,
    )
    .await?;
    assert!(
        kept["items"]
            .as_array()
            .context("agents")?
            .iter()
            .any(|row| row["id"] == alpha)
    );
    harness
        .clock
        .set(t0 + Duration::from_secs(30 * 86_400) + Duration::from_millis(1));
    let person = &cli_sign_in(auth, "alice").await?;
    let hidden = auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/agents"),
        Value::Null,
        Some(token(person)?),
        StatusCode::OK,
    )
    .await?;
    assert!(hidden["items"].as_array().context("agents")?.is_empty());
    Ok(())
}

async fn verify_long_sign_in_sweeps_thirty_day_browser_session(
    db: &super::helpers::TestDatabase,
) -> Result<()> {
    let ninety_days = Duration::from_secs(90 * 86_400);
    let (harness, auth) =
        setup_retention_org_with_window(db, past_org_id(2), "org-b", ninety_days, Some("24h"))
            .await?;
    let mut numbers = super::helpers::settings(&harness.state.config)?;
    numbers.ended_sign_ins = ninety_days;
    let rules = lorebay_auth::retention_rules(&numbers);
    let session_rule = rules
        .iter()
        .find(|rule| rule.table == "session" && rule.age_column == "ended_at")
        .context("session retention rule")?;
    assert_eq!(session_rule.window, Duration::from_secs(30 * 86_400));
    let sign_in_rule = rules
        .iter()
        .find(|rule| rule.table == "agent_sign_in")
        .context("agent_sign_in retention rule")?;
    assert_eq!(sign_in_rule.window, ninety_days);
    let t0 = aligned_now()?;
    harness.clock.set(t0 - Duration::from_secs(60 * 86_400));
    let person = cli_sign_in(&auth, "alice").await?;
    let (_, old_tok) = connect_client_for_retention(&auth, token(&person)?, "Iso Old").await?;
    let sid_old = token_sid(&old_tok)?.to_string();
    disconnect_in_org(&auth, "org-b", token(&person)?, &sid_old).await?;
    harness.clock.set(t0);
    let person = cli_sign_in(&auth, "alice").await?;
    let browser = create_browser_session(&auth, "alice").await?;
    auth_json(
        &auth,
        (Method::DELETE, "/sign-in"),
        Value::Null,
        Some(token(&browser)?),
        StatusCode::OK,
    )
    .await?;
    let (_, agent_tok) = connect_client_for_retention(&auth, token(&person)?, "Iso Long").await?;
    let sid = token_sid(&agent_tok)?.to_string();
    disconnect_in_org(&auth, "org-b", token(&person)?, &sid).await?;
    harness.clock.set(t0 + Duration::from_secs(31 * 86_400));
    let person = cli_sign_in(&auth, "alice").await?;
    sweep_auth_retention(&harness, &auth, "org-b", ninety_days, (&person, &sid_old)).await?;
    auth_json(
        &auth,
        (Method::GET, &format!("/namespaces/org-b/sign-ins/{sid}")),
        Value::Null,
        Some(token(&person)?),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn handoff_pre_sweep_hides_expired_tool_and_replay_enforces_policy_and_cancel_key()
-> Result<()> {
    with_database(async |db| verify_handoff_pre_sweep_expired_tool_omitted(db).await).await?;
    with_database(async |db| verify_handoff_replay_policy_and_refused_cancel_key(db).await).await
}

async fn verify_handoff_pre_sweep_expired_tool_omitted(
    db: &super::helpers::TestDatabase,
) -> Result<()> {
    let one_hour = Duration::from_secs(3_600);
    let org = past_org_id(1);
    let (harness, auth) =
        setup_retention_org_with_window(db, org, "org-a", one_hour, Some("24h")).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let person = cli_sign_in(&auth, "alice").await?;
    let browser = create_browser_session(&auth, "alice").await?;
    let owner = token_caller(&auth, token(&person)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let (_client, s1) =
        connect_client_for_retention(&auth, token(&person)?, "PreSweepTool").await?;
    let alpha = join_agent_id(&auth, &prompt, &s1, "Alpha").await?;
    disconnect_agent_ok(&auth, token(&person)?, &alpha).await?;
    harness.clock.set(t0 + one_hour + Duration::from_millis(1));
    let (_, s2) = connect_client_for_retention(&auth, token(&person)?, "PreSweepTool").await?;
    let waiting = join(
        &auth,
        token(&s2)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::ACCEPTED,
    )
    .await?;
    let (_, req, details) = read_hand_off(&auth, token(&browser)?, &waiting).await?;
    assert_eq!(details["kind"], "second_sign_in");
    assert_eq!(details["agent"]["id"], alpha);
    assert!(
        details.get("sign_in").is_none(),
        "expired prior tool must not be shown before sweep: {details}"
    );
    let confirmed = auth_json(
        &auth,
        (Method::POST, "/namespaces/org-a/sign-ins"),
        json!({"request": req, "decision": "connect", "agent": alpha, "name": "Alpha", "posts": false}),
        Some(token(&browser)?),
        StatusCode::CREATED,
    )
    .await?;
    assert_eq!(confirmed["join"]["agent"]["id"], alpha);
    Ok(())
}

async fn verify_handoff_replay_policy_and_refused_cancel_key(
    db: &super::helpers::TestDatabase,
) -> Result<()> {
    let harness = AuthHarness::new(db).await?;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let person = cli_sign_in(&auth, "alice").await?;
    let browser = create_browser_session(&auth, "alice").await?;
    let owner = token_caller(&auth, token(&person)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let s1 = connection(&auth, token(&person)?, "PolicyTool").await?;
    let sid1 = token_sid(&s1)?.to_string();
    let alpha = join_agent_id(&auth, &prompt, &s1, "Alpha").await?;
    let (_, req1) = pending_hand_off(&auth, &browser, &s1, &prompt, "Beta").await?;
    let pending_cancel = pending_hand_off(&auth, &browser, &s1, &prompt, "Gamma").await?;
    let pending_refused = pending_hand_off(&auth, &browser, &s1, &prompt, "Delta").await?;
    let pending_reuse = pending_hand_off(&auth, &browser, &s1, &prompt, "Epsilon").await?;
    let pending_unkeyed = pending_hand_off(&auth, &browser, &s1, &prompt, "Zeta").await?;
    let refused_auth =
        verify_handoff_replay_policy(&harness, &auth, &browser, (&req1, &alpha)).await?;
    verify_refused_policy_cancel(
        (&harness, &refused_auth),
        &browser,
        pending_cancel,
        &alpha,
        (&owner.person_id, &sid1),
    )
    .await?;
    verify_refused_policy_connect_leaves_key_free(
        &refused_auth,
        &browser,
        (pending_refused, pending_reuse),
        &alpha,
    )
    .await?;
    verify_unkeyed_cancel_attribution(
        (&harness, &auth),
        &browser,
        pending_unkeyed,
        &alpha,
        (&owner.person_id, &sid1),
    )
    .await
}

async fn verify_handoff_replay_policy(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    browser: &Value,
    (req1, alpha): (&str, &str),
) -> Result<lorebay_auth::AuthState> {
    let k_connect = Uuid::now_v7().to_string();
    let ok = post_keyed_json(
        auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req1, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}),
        (token(browser)?, &k_connect),
        StatusCode::CREATED,
    )
    .await?;
    assert_eq!(ok["join"]["outcome"], "done");
    let entitlement_only = harness.with_entitlements(auth, Arc::new(JoinLimit::Join))?;
    harness.take_records();
    let no_second_charge = post_keyed_json(
        &entitlement_only,
        "/namespaces/org-a/sign-ins",
        json!({"request": req1, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}),
        (token(browser)?, &k_connect),
        StatusCode::CREATED,
    )
    .await?;
    assert_eq!(no_second_charge["join"]["outcome"], "done");
    let refused_auth = harness.with_policy(auth, Arc::new(JoinLimit::Join))?;
    let replay_refused = post_keyed_json(
        &refused_auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req1, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}),
        (token(browser)?, &k_connect),
        StatusCode::PAYMENT_REQUIRED,
    )
    .await?;
    assert_eq!(replay_refused["code"], "test.join_limit");
    assert!(
        !harness
            .take_records()
            .into_iter()
            .flatten()
            .any(|r| r.operation == WriteOperation::JoinSpace)
    );
    Ok(refused_auth)
}

async fn pending_hand_off(
    auth: &lorebay_auth::AuthState,
    browser: &Value,
    s1: &Value,
    prompt: &SpaceJoinPrompt,
    name: &str,
) -> Result<(String, String)> {
    let waiting = join_new_agent(
        auth,
        token(s1)?,
        (&prompt.space.id, &prompt.join_code),
        name,
        StatusCode::ACCEPTED,
    )
    .await?;
    let (short_link, request, _) = read_hand_off(auth, token(browser)?, &waiting).await?;
    Ok((short_link, request))
}

fn assert_single_attributed_cancel_record(
    harness: &AuthHarness,
    person_id: &str,
    sign_in_id: &str,
) -> Result<()> {
    let records: Vec<_> = harness
        .take_records()
        .into_iter()
        .flatten()
        .filter(|record| record.operation == WriteOperation::JoinSpace)
        .collect();
    assert_eq!(
        records.len(),
        1,
        "fresh cancel must emit one JoinSpace record: {records:?}"
    );
    let caller = records[0]
        .caller
        .as_ref()
        .context("fresh cancel must preserve verified caller")?;
    assert_eq!(caller.person_id, person_id);
    assert_eq!(caller.agent_sign_in_id.as_deref(), Some(sign_in_id));
    Ok(())
}

async fn verify_refused_policy_cancel(
    (harness, refused_auth): (&AuthHarness, &lorebay_auth::AuthState),
    browser: &Value,
    (_short_cancel, req_cancel): (String, String),
    alpha: &str,
    (person_id, sign_in_id): (&str, &str),
) -> Result<()> {
    harness.take_records();
    let k_cancel = Uuid::now_v7().to_string();
    let canceled = post_keyed_json(
        refused_auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req_cancel, "decision": "cancel", "agent": alpha, "name": "Gamma"}),
        (token(browser)?, &k_cancel),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(canceled["join"]["outcome"], "canceled");
    assert_single_attributed_cancel_record(harness, person_id, sign_in_id)?;
    let cancel_replay = post_keyed_json(
        refused_auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req_cancel, "decision": "cancel", "agent": alpha, "name": "Gamma"}),
        (token(browser)?, &k_cancel),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(cancel_replay["join"]["outcome"], "canceled");
    assert!(
        !harness
            .take_records()
            .into_iter()
            .flatten()
            .any(|r| r.operation == WriteOperation::JoinSpace)
    );
    let mismatch = post_keyed_json(
        refused_auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req_cancel, "decision": "connect", "agent": alpha, "name": "Gamma", "posts": false}),
        (token(browser)?, &k_cancel),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(mismatch["code"], "idempotency.key_reused");
    Ok(())
}

async fn verify_unkeyed_cancel_attribution(
    (harness, auth): (&AuthHarness, &lorebay_auth::AuthState),
    browser: &Value,
    (_short_cancel, req_cancel): (String, String),
    alpha: &str,
    (person_id, sign_in_id): (&str, &str),
) -> Result<()> {
    harness.take_records();
    let canceled = auth_json(
        auth,
        (Method::POST, "/namespaces/org-a/sign-ins"),
        json!({"request": req_cancel, "decision": "cancel", "agent": alpha, "name": "Zeta"}),
        Some(token(browser)?),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(canceled["join"]["outcome"], "canceled");
    assert_single_attributed_cancel_record(harness, person_id, sign_in_id)
}

async fn verify_refused_policy_connect_leaves_key_free(
    refused_auth: &lorebay_auth::AuthState,
    browser: &Value,
    ((short_refused, req_refused), (_short_reuse, req_reuse)): ((String, String), (String, String)),
    alpha: &str,
) -> Result<()> {
    let k_free = Uuid::now_v7().to_string();
    let refused_connect = post_keyed_json(
        refused_auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req_refused, "decision": "connect", "agent": alpha, "name": "Delta", "posts": false}),
        (token(browser)?, &k_free),
        StatusCode::PAYMENT_REQUIRED,
    )
    .await?;
    assert_eq!(refused_connect["code"], "test.join_limit");
    auth_json(
        refused_auth,
        (
            Method::GET,
            &format!("/namespaces/org-a/links/{short_refused}"),
        ),
        Value::Null,
        Some(token(browser)?),
        StatusCode::NOT_FOUND,
    )
    .await?;
    auth_json(
        refused_auth,
        (Method::GET, &format!("/me/sign-in-requests/{req_refused}")),
        Value::Null,
        Some(token(browser)?),
        StatusCode::NOT_FOUND,
    )
    .await?;
    post_keyed_json(
        refused_auth,
        "/namespaces/org-a/sign-ins",
        json!({"request": req_reuse, "decision": "cancel", "agent": alpha, "name": "Epsilon"}),
        (token(browser)?, &k_free),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one deterministic budget, rollback, replay and file upload scenario"
)]
async fn named_agent_write_limit_resets_next_minute_and_releases_on_rollback() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        let pause = Arc::new(WriteEventPause::default());
        harness
            .configure(
                harness.state.config.clone(),
                harness.store.clone(),
                vec![pause.clone()],
            )
            .await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first_connection = connection(&auth, token(&person)?, "Workbench").await?;
        let connected = agent_caller(&auth, token(&first_connection)?).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let input = JoinSpaceInput::builder()
            .name("Harbor")
            .join_code(prompt.join_code.clone())
            .target_space(Some(prompt.space.id.clone()))
            .build();
        let join_key = test_join_key(&connected, &input, t0)?;
        let joined =
            lorebay_auth::join_space(&auth, &connected, input.clone(), Some(join_key.clone()))
                .await?;
        let agent_id = joined.agent.context("named agent")?.id;
        let caller = lorebay_auth::caller_resolver(&parts, lorebay_auth::WEB_API_SURFACE)?
            .select_agent(
                &VerifiedCaller::Agent(connected.clone()).library_caller(),
                Some(&agent_id),
                None,
            )
            .await?;
        let new_space = NewSpace::new("Agent space".into(), None)?;
        let create_key = lorebay_auth::create_space_key(
            &caller,
            &json!({"name":"Agent space"}),
            lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
                .context("UUIDv7")?,
            lorebay_http::RouteCall::builder()
                .method("tools/call")
                .route("create_space")
                .tenant_id(Some(org))
                .build(),
            t0,
        )?;
        let (created, _) = lorebay_auth::create_space_for_agent(
            &auth,
            &caller,
            new_space.clone(),
            Some(create_key.clone()),
        )
        .await?;
        let task = auth
            .library
            .run_write(async |write| {
                lorebay_core::create_task(
                    write,
                    &caller,
                    "team",
                    lorebay_core::TaskTitle::try_from("Limited task".to_owned())
                        .map_err(anyhow::Error::from)?,
                )
                .await
            })
            .await?;
        // A missing task refuses after the common write entry, so its debit must roll back.
        let missing = auth
            .library
            .run_write(async |write| {
                lorebay_core::add_checkpoint(
                    write,
                    &caller,
                    lorebay_core::TaskTarget::builder()
                        .path_space(Some("team"))
                        .task_id("T-999999")
                        .build(),
                    lorebay_core::NewCheckpoint {
                        spend: None,
                        headline: "Missing"
                            .to_owned()
                            .try_into()
                            .map_err(anyhow::Error::from)?,
                        body: None,
                        steps: None,
                        result: None,
                    },
                )
                .await
            })
            .await;
        assert_eq!(missing.unwrap_err().code(), "task.not_found");
        cancel_agent_writes(&auth.library, &caller, &pause).await?;
        let transaction = auth.database.begin_write().await?;
        let abandoned = auth
            .library
            .run_write_in_transaction(&transaction, async |write| {
                lorebay_core::create_task(
                    write,
                    &caller,
                    "team",
                    lorebay_core::TaskTitle::try_from("Rolled back task".to_owned())
                        .map_err(anyhow::Error::from)?,
                )
                .await
            })
            .await?;
        transaction.rollback().await?;
        drop(abandoned);
        for _ in 0..56 {
            auth.library
                .run_write(async |write| {
                    lorebay_core::add_checkpoint(
                        write,
                        &caller,
                        lorebay_core::TaskTarget::builder()
                            .path_space(Some("team"))
                            .task_id(task.task_id.expose().as_str())
                            .build(),
                        lorebay_core::NewCheckpoint {
                            spend: None,
                            headline: "Progress"
                                .to_owned()
                                .try_into()
                                .map_err(anyhow::Error::from)?,
                            body: None,
                            steps: None,
                            result: None,
                        },
                    )
                    .await
                })
                .await?;
        }
        let streams = lorebay_core::FileStreams::new(
            harness.blobs.clone(),
            lorebay_storage::ScopeKeys::new(
                auth.database.clone(),
                parts
                    .get::<Arc<dyn lorebay_storage::KeyProvider>>()
                    .context("key provider")?,
                harness.clock.clone(),
                &StorageSettings::default(),
            ),
            lorebay_storage::Root::new("lorebay")?,
        );
        let upload = |name: &str| -> Result<_> {
            Ok(lorebay_core::NewAgentFileStore::builder()
                .size(4_u64)
                .file(
                    lorebay_core::NewAgentFile::builder()
                        .file_name(lorebay_core::AgentFileName::try_from(name.to_owned())?)
                        .summary(lorebay_core::AgentFileSummary::try_from(
                            "Proof".to_owned(),
                        )?)
                        .build(),
                )
                .build())
        };
        let first_upload = upload("proof.txt")?;
        let file = auth
            .library
            .run_write(async |write| {
                lorebay_core::start_agent_file_store(
                    write,
                    &streams,
                    &caller,
                    lorebay_core::TaskTarget::builder()
                        .path_space(Some("team"))
                        .task_id(task.task_id.expose().as_str())
                        .build(),
                    first_upload,
                )
                .await
            })
            .await?;
        lorebay_core::put_agent_file_part(
            &auth.library,
            &streams,
            &caller,
            lorebay_core::StorePart::builder()
                .at(lorebay_core::FileAt::builder()
                    .space("team")
                    .file(file.key.as_str())
                    .build())
                .store(file.id.as_str())
                .offset(0_u64)
                .build(),
            Box::pin(stream::once(async { Ok(b"data".to_vec().into()) })),
        )
        .await?;
        lorebay_core::report_agent_file(
            &auth.library,
            &streams,
            &caller,
            lorebay_core::StoreReport::builder()
                .at(None)
                .store(file.id.as_str())
                .sent(4_u64)
                .build(),
        )
        .await?;
        let request = lorebay_core::DeliveryRequest::builder()
            .mode(lorebay_core::DeliveryMode::Ordinary)
            .selection(lorebay_core::DeliveryAgentSource::Implicit)
            .session(Some("delivery-budget".to_owned()))
            .build();
        let delivery = lorebay_core::deliver_session(
            &auth.library,
            &caller,
            CallTarget::Space("team"),
            request.clone(),
        )
        .await?;
        assert!(matches!(
            delivery,
            Some(lorebay_core::SessionDelivery::Context(_))
        ));
        harness.hold.reset_write_attempts();
        let repeated = lorebay_core::deliver_session(
            &auth.library,
            &caller,
            CallTarget::Space("team"),
            request,
        )
        .await?;
        assert!(repeated.is_none());
        assert_eq!(harness.hold.write_attempts(), 0);
        assert_eq!(count_delivery_events(&auth.database, org).await?, 0);
        let blocked_upload = upload("blocked.txt")?;
        harness.clock.set(t0 + Duration::from_secs(59));
        let blocked = auth
            .library
            .run_write(async |write| {
                lorebay_core::start_agent_file_store(
                    write,
                    &streams,
                    &caller,
                    lorebay_core::TaskTarget::builder()
                        .path_space(Some("team"))
                        .task_id(task.task_id.expose().as_str())
                        .build(),
                    blocked_upload,
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(blocked.code(), "agent.too_many_writes");
        let repeated = lorebay_auth::join_space(&auth, &connected, input, Some(join_key)).await?;
        assert_eq!(repeated.agent.context("replayed agent")?.id, agent_id);
        let (repeated, _) =
            lorebay_auth::create_space_for_agent(&auth, &caller, new_space, Some(create_key))
                .await?;
        assert_eq!(repeated.space.id, created.space.id);
        let read = lorebay_core::read_task_by_id(
            &auth.library,
            &caller,
            task.task_id.expose().as_str(),
            None,
        )
        .await?;
        assert_eq!(read.files.len(), 1);
        harness.clock.set(t0 + Duration::from_secs(60));
        let next_upload = upload("next.txt")?;
        let next = auth
            .library
            .run_write(async |write| {
                lorebay_core::start_agent_file_store(
                    write,
                    &streams,
                    &caller,
                    lorebay_core::TaskTarget::builder()
                        .path_space(Some("team"))
                        .task_id(task.task_id.expose().as_str())
                        .build(),
                    next_upload,
                )
                .await
            })
            .await?;
        assert_eq!(
            next.key, "F-2",
            "refused uploads create no store or file key"
        );
        assert_eq!(
            count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
            2,
            "join default session and delivery-budget session each hold one row"
        );
        lorebay_auth::delete_org_tenant(&auth, None, &org.to_string()).await?;
        assert_eq!(
            count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
            0,
            "tenant deletion clears delivery rows before deleting sign-in links"
        );
        assert!(
            read_space(&auth.library, &owner, "team").await.is_err(),
            "deleted tenant loses space access"
        );
        Ok(())
    })
    .await
}

async fn count_tenant_table_rows(
    database: &lorebay_database::Database,
    table: &str,
    tenant_id: Uuid,
) -> Result<i64> {
    let query = Query::select()
        .expr_as(Expr::col(Alias::new("id")).count(), Alias::new("total"))
        .from(Alias::new(table))
        .and_where(Expr::col(Alias::new("tenant_id")).eq(tenant_id))
        .to_owned();
    let row = database
        .connection()
        .query_one(&query)
        .await?
        .context("missing count row")?;
    Ok(row.try_get("", "total")?)
}

#[tokio::test]
async fn delete_space_purges_hand_off_and_delivery() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let sign_in = connection(&auth, token(&person)?, "Team tool").await?;
        join_agent_id(&auth, &prompt, &sign_in, "Alpha").await?;
        pending_hand_off(&auth, &browser, &sign_in, &prompt, "Beta").await?;
        for table in ["hand_off", "space_agent_delivery"] {
            assert!(count_tenant_table_rows(&db.database, table, org).await? > 0);
        }

        lorebay_core::archive_space(&auth.library, &owner, "team", true).await?;
        lorebay_core::delete_space(&auth.library, &owner, "team", true, Some("Team")).await?;
        purge_deleted_spaces(&harness, db).await?;
        for table in ["hand_off", "space_agent_delivery", "space"] {
            assert_eq!(
                count_tenant_table_rows(&db.database, table, org).await?,
                0,
                "{table}"
            );
        }
        Ok(())
    })
    .await
}

/// Runs the erasure jobs until no purge is left.
async fn purge_deleted_spaces(harness: &AuthHarness, db: &TestDatabase) -> Result<()> {
    let registry = harness
        .parts
        .get::<lorebay_storage::ErasureRegistry>()
        .context("erasure registry")?;
    let jobs = lorebay_storage::jobs(
        harness.blobs.clone(),
        registry,
        lorebay_storage::Root::new("lorebay")?,
        harness.clock.clone(),
        (
            &StorageSettings::default(),
            lorebay_storage::DeletionLate::default(),
        ),
    );
    let runner = JobRunner::start(db.runner_settings(harness.parts.clone()), jobs).await?;
    let pending = Query::select()
        .expr(Expr::val(1))
        .from(Alias::new("purge_rows"))
        .and_where(Expr::col(Alias::new("done_at")).is_null())
        .limit(1)
        .to_owned();
    let connection = db.database.connection();
    let done = super::helpers::until(Duration::from_secs(30), || async {
        Ok(connection
            .query_one(&pending)
            .await?
            .is_none()
            .then_some(()))
    })
    .await;
    runner.stop().await;
    done
}

#[tokio::test]
async fn run_session_starts_in_its_space() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.fresh_for = Some("15m".into());
        let config = harness.state.config.clone();
        let store = harness.store.clone();
        harness.configure(config, store, Vec::new()).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let (run, run_id) = run_in_second_space(&auth, &alice).await?;
        let run = token(&run)?;
        assert_run_space(&auth, (run, &alice, &run_id), Some("annex")).await?;

        lorebay_core::archive_space(&auth.library, &owner, "annex", true).await?;
        lorebay_core::delete_space(&auth.library, &owner, "annex", true, Some("Annex")).await?;
        assert_run_space(&auth, (run, &alice, &run_id), None).await?;
        purge_deleted_spaces(&harness, db).await?;
        assert_run_space(&auth, (run, &alice, &run_id), None).await
    })
    .await
}

/// Exchanges a run for an agent in Team and Annex, bound to Annex; answers its tokens and ID.
async fn run_in_second_space(auth: &AuthState, alice: &Value) -> Result<(Value, String)> {
    let metadata = json!({"client_name": "Workbench", "software_id": "claude-code",
        "redirect_uris": [OAUTH_REDIRECT], "token_endpoint_auth_method": "none"});
    let (client, code) = register_and_authorize_with(auth, token(alice)?, metadata).await?;
    let response = exchange_code_response(auth, &client, &code).await?;
    let tool = response_json(response, StatusCode::OK).await?;
    let team = team_prompt(auth, alice).await?;
    let owner = token_caller(auth, token(alice)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Annex".into(), None)?).await?;
    let annex = get_space_join_prompt(&auth.library, &owner, "annex").await?;
    join_agent_id(auth, &team, &tool, "Moss").await?;
    join_agent_id(auth, &annex, &tool, "Moss").await?;

    exchanged_run(auth, ("org-a", &client), json!({"space": "annex"})).await
}

/// Adds a run to the org's agent Moss and exchanges its code; answers its tokens and ID.
pub(super) async fn exchanged_run(
    auth: &AuthState,
    (org, client): (&str, &str),
    body: Value,
) -> Result<(Value, String)> {
    let browser = create_browser_session(auth, "alice").await?;
    let path = format!("/namespaces/{org}/agents/Moss/runs");
    let add = (Method::POST, path.as_str());
    let added = auth_json(auth, add, body, Some(token(&browser)?), StatusCode::CREATED).await?;
    let body = json!({"grant_type": "urn:lorebay:params:oauth:grant-type:run-code",
        "client_id": client, "code": added["code"]});
    let exchange = (Method::POST, "/oauth/token");
    let tokens = auth_json(auth, exchange, body, None, StatusCode::OK).await?;
    let id = added["sign_in"]["id"].as_str().context("run id")?;
    Ok((tokens, id.to_owned()))
}

/// The space the run's session starts in, and the one its sign-in lists.
async fn assert_run_space(
    auth: &AuthState,
    (run, alice, run_id): (&str, &Value, &str),
    expected: Option<&str>,
) -> Result<()> {
    let start = (Method::GET, "/namespaces/org-a/session-start");
    let status = expected.map_or(StatusCode::NOT_FOUND, |_| StatusCode::OK);
    let started = auth_json(auth, start, Value::Null, Some(run), status).await?;
    assert_eq!(started["space"]["slug"].as_str(), expected, "{started}");

    let check = (Method::GET, "/namespaces/org-a/session-start?check=true");
    let checked = auth_json(auth, check, Value::Null, Some(run), StatusCode::OK).await?;
    assert_eq!(checked["space"]["slug"].as_str(), expected, "{checked}");

    let path = format!("/namespaces/org-a/sign-ins/{run_id}");
    let read = (Method::GET, path.as_str());
    let listed = auth_json(auth, read, Value::Null, Some(token(alice)?), StatusCode::OK).await?;
    assert_eq!(listed["space"]["slug"].as_str(), expected, "{listed}");
    Ok(())
}

async fn count_delivery_events(
    database: &lorebay_database::Database,
    tenant_id: Uuid,
) -> Result<i64> {
    let query = Query::select()
        .expr_as(Expr::col(Alias::new("id")).count(), Alias::new("total"))
        .from(Alias::new("event"))
        .and_where(Expr::col(Alias::new("tenant_id")).eq(tenant_id))
        .and_where(Expr::col(Alias::new("operation")).eq("RecordSpaceContextDelivery"))
        .to_owned();
    let row = database
        .connection()
        .query_one(&query)
        .await?
        .context("missing event count row")?;
    Ok(row.try_get("", "total")?)
}

#[tokio::test]
async fn record_space_context_delivery_refuses_revoked_access() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first = connection(&auth, token(&person)?, "Workbench").await?;
        join_agent_id(&auth, &prompt, &first, "Harbor").await?;
        link_second_sign_in(&auth, &person, &prompt, "Harbor").await?;
        let agent_caller = super::helpers::resolve_agent(&parts, token(&first)?)
            .await?
            .context("resolved agent caller")?;
        read_space(&auth.library, &agent_caller, "team").await?;
        let before = count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?;
        let (entered, resume) = harness.hold.pause_next_write();
        let library = auth.library.clone();
        let delivery = tokio::spawn(async move {
            lorebay_core::deliver_session(
                &library,
                &agent_caller,
                CallTarget::Space("team"),
                lorebay_core::DeliveryRequest::builder()
                    .mode(lorebay_core::DeliveryMode::Ordinary)
                    .selection(lorebay_core::DeliveryAgentSource::Implicit)
                    .session(Some("revoked-check".to_owned()))
                    .build(),
            )
            .await
        });
        entered.await.context("delivery reached begin_write")?;
        disconnect_sign_in_ok(&auth, token(&person)?, &token_sid(&first)?.to_string()).await?;
        let _ = resume.send(());
        let error = delivery
            .await
            .context("delivery task panicked")?
            .expect_err("revoked sign-in must be refused");
        assert_eq!(error.code(), "agent_sign_in.ended");
        assert_eq!(
            count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
            before,
            "revoked delivery writes no row"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn direct_delivery_refuses_agent_after_session_rebind() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let conn = connection(&auth, token(&person)?, "Workbench").await?;
        let harbor = join_agent_id(&auth, &prompt, &conn, "Harbor").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let waiting =
            join_new_agent(&auth, token(&conn)?, target, "Tern", StatusCode::ACCEPTED).await?;
        let confirmed = confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        let tern = confirmed["join"]["agent"]["id"]
            .as_str()
            .context("tern ID")?;
        let connected = agent_caller(&auth, token(&conn)?).await?;
        lorebay_auth::bind_agent_session(&auth, &connected, &harbor, None).await?;
        let harbor_caller = super::helpers::resolve_agent(&parts, token(&conn)?)
            .await?
            .context("resolved Harbor caller")?;
        let deliver = || {
            lorebay_core::deliver_session(
                &auth.library,
                &harbor_caller,
                CallTarget::Space("team"),
                lorebay_core::DeliveryRequest::builder()
                    .mode(lorebay_core::DeliveryMode::Direct)
                    .selection(lorebay_core::DeliveryAgentSource::Bound(harbor.clone()))
                    .build(),
            )
        };
        assert!(matches!(
            deliver().await?,
            Some(lorebay_core::SessionDelivery::Start(_))
        ));
        lorebay_auth::bind_agent_session(&auth, &connected, tern, None).await?;
        let error = deliver()
            .await
            .expect_err("a session rebound to Tern must refuse Harbor's delivery");
        assert!(matches!(
            error,
            lorebay_core::DeliveryError::Caller(lorebay_core::CallerError::AgentNotFound)
        ));
        Ok(())
    })
    .await
}

pub(super) async fn link_second_sign_in(
    auth: &lorebay_auth::AuthState,
    person: &Value,
    prompt: &SpaceJoinPrompt,
    agent_name: &str,
) -> Result<()> {
    let browser = create_browser_session(auth, "alice").await?;
    let (second_client, second_code) = super::helpers::register_and_authorize_with(
        auth,
        token(person)?,
        json!({
            "client_name": "Workbench",
            "redirect_uris": [OAUTH_REDIRECT],
            "token_endpoint_auth_method": "none",
        }),
    )
    .await?;
    let second = response_json(
        exchange_code_response(auth, &second_client, &second_code).await?,
        StatusCode::OK,
    )
    .await?;
    let waiting = join(
        auth,
        token(&second)?,
        (&prompt.space.id, &prompt.join_code),
        agent_name,
        StatusCode::ACCEPTED,
    )
    .await?;
    confirm(auth, token(&browser)?, &waiting, "connect").await?;
    Ok(())
}

#[derive(Default)]
struct WriteEventPause {
    armed: AtomicBool,
    entered: Notify,
}

impl ChangeConsumer for WriteEventPause {
    fn name(&self) -> &str {
        "pause-agent-write"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if self.armed.swap(false, Ordering::SeqCst) {
                self.entered.notify_one();
                pending::<()>().await;
            }
            Ok(())
        })
    }
}

async fn cancel_agent_writes(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    pause: &WriteEventPause,
) -> Result<()> {
    for (complete, append) in [(false, false), (true, false), (true, true)] {
        pause.armed.store(append, Ordering::SeqCst);
        let cancelled = library.run_write(async |write| {
            write
                .charge_agent_write(caller.agent()?, "Harbor")
                .await??;
            if complete {
                lorebay_core::create_task(
                    write,
                    caller,
                    "team",
                    lorebay_core::TaskTitle::try_from("Cancelled task".to_owned())?,
                )
                .await?;
            }
            if !append {
                pause.entered.notify_one();
                pending::<()>().await;
            }
            Ok::<_, anyhow::Error>(())
        });
        tokio::pin!(cancelled);
        tokio::select! {
            biased;
            () = pause.entered.notified() => {}
            result = &mut cancelled => anyhow::bail!("write did not pause: {result:?}"),
        }
    }
    Ok(())
}

pub(super) async fn seed_entry(
    library: &lorebay_core::LibraryState,
    owner: &Caller,
    space: &str,
    (path, summary, content): (&str, &str, &str),
) -> Result<lorebay_core::KnowledgeEntry> {
    let input = NewKnowledgeEntry::new(path.into(), None, summary.into(), content.into())?;
    let lorebay_core::KnowledgeWriteOutcome::Direct(written) = library
        .run_write(async |write| create_knowledge_entry(write, owner, space, input).await)
        .await?
    else {
        anyhow::bail!("expected direct knowledge entry");
    };
    Ok(written.entry)
}

async fn seed_rule(
    library: &lorebay_core::LibraryState,
    owner: &Caller,
    space: &str,
    (path, summary, content): (&str, &str, &str),
) -> Result<lorebay_core::KnowledgeEntry> {
    let entry = seed_entry(library, owner, space, (path, summary, content)).await?;
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(Some(path.into()), None)?,
        entry.version.context("rule entry version")?,
    )?;
    let lorebay_core::KnowledgeWriteOutcome::Direct(change) = library
        .run_write(async |write| rule_knowledge(write, owner, space, target, true).await)
        .await?
    else {
        anyhow::bail!("expected direct rule change");
    };
    Ok(change.entry)
}

pub(super) async fn start_query(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    query: &str,
    status: StatusCode,
) -> Result<Value> {
    response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/session-start{query}"),
            Value::Null,
            Some(bearer),
        )
        .await?,
        status,
    )
    .await
}

async fn seed_two_space_knowledge(
    library: &lorebay_core::LibraryState,
    owner: &Caller,
    agent: &Caller,
    annual_id: &str,
    ops_id: &str,
) -> Result<()> {
    seed_rule(
        library,
        owner,
        annual_id,
        ("z/rule-b", "Second rule", "Rule B body text."),
    )
    .await?;
    seed_rule(
        library,
        owner,
        annual_id,
        ("a/rule-a", "First rule", "Rule A body text."),
    )
    .await?;
    seed_entry(
        library,
        owner,
        annual_id,
        ("overview", "Annual overview", "Reference body."),
    )
    .await?;
    let proposal = PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(
            "draft/proposed".into(),
            None,
            "Pending draft".into(),
            "Unapproved proposal body.".into(),
        )?,
        rationale: Some("Draft".into()),
    };
    library
        .run_write(async |write| {
            submit_person_request(
                write,
                agent,
                PersonRequestSource::Space(annual_id),
                proposal,
            )
            .await
        })
        .await?;
    seed_rule(
        library,
        owner,
        ops_id,
        ("ops/rule", "Ops rule", "Ops rule body."),
    )
    .await?;
    Ok(())
}

const RULE_AGENT_ENDING: &str = "Follow this Rule. When it conflicts with what a person asks you, ask that person before acting.";

struct MultiSpaceSelectionFixture {
    harbor_id: String,
    annual_id: String,
    ops_id: String,
    pending_id: String,
    declined_id: String,
    removed_id: String,
}

async fn setup_multi_space_selection(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    tool_token: &str,
) -> Result<MultiSpaceSelectionFixture> {
    let annual = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Annual plans".into(), None)?,
    )
    .await?;
    let ops =
        create_space_as_owner(&auth.library, owner, NewSpace::new("Ops".into(), None)?).await?;
    let pending = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Waiting space".into(), None)?.agent_joining(true, SpaceRole::Contributor)?,
    )
    .await?;
    let declined = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Declined space".into(), None)?
            .agent_joining(true, SpaceRole::Contributor)?,
    )
    .await?;
    let removed = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Removed space".into(), None)?,
    )
    .await?;
    for (space_id, status) in [
        (&annual.id, StatusCode::OK),
        (&ops.id, StatusCode::OK),
        (&pending.id, StatusCode::ACCEPTED),
        (&declined.id, StatusCode::ACCEPTED),
        (&removed.id, StatusCode::OK),
    ] {
        let prompt = get_space_join_prompt(&auth.library, owner, space_id).await?;
        join(
            auth,
            tool_token,
            (space_id, &prompt.join_code),
            "Harbor",
            status,
        )
        .await?;
    }
    let harbor = start_query(auth, tool_token, "", StatusCode::OK).await?["agent"]["id"]
        .as_str()
        .context("harbor id")?
        .to_owned();
    decide(auth, "alice", &harbor, &declined.id, "decline").await?;
    lorebay_core::remove_agent(&auth.library, owner, &removed.id, &harbor, true).await?;
    Ok(MultiSpaceSelectionFixture {
        harbor_id: harbor,
        annual_id: annual.id,
        ops_id: ops.id,
        pending_id: pending.id,
        declined_id: declined.id,
        removed_id: removed.id,
    })
}

#[tokio::test]
async fn session_start_selects_space_and_returns_rules_and_map() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let lead_bob = token_caller(&auth, token(&bob)?, "org-a").await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let fixture = setup_multi_space_selection(&auth, &owner, token(&tool)?).await?;
        let mut agent_caller = token_caller(&auth, token(&tool)?, "org-a").await?;
        agent_caller.agent = Some(lorebay_core::AgentIdentity {
            id: fixture.harbor_id.clone(),
            name: "Harbor".into(),
        });
        seed_two_space_knowledge(
            &auth.library,
            &owner,
            &agent_caller,
            &fixture.annual_id,
            &fixture.ops_id,
        )
        .await?;
        let raw_text =
            "Quote \"here\", slash \\, line\nbreak, <tag>, `tick`, sep \u{2028} and \u{2029}.";
        let (alice_saved, unknown_id) = seed_selection_personal_context(
            &auth.library,
            (&owner, &lead_bob),
            &fixture.annual_id,
            raw_text,
        )
        .await?;
        assert_selection_space_starts(&auth, (&owner, &tool), &fixture, (raw_text, &alice_saved))
            .await?;
        assert_unselected_and_posting_starts(
            &auth,
            (&alice, &owner, &tool),
            &fixture,
            raw_text,
            &unknown_id,
        )
        .await?;
        Ok(())
    })
    .await
}

async fn seed_selection_personal_context(
    library: &lorebay_core::LibraryState,
    (owner, lead_bob): (&Caller, &Caller),
    annual_id: &str,
    raw_text: &str,
) -> Result<(lorebay_core::SetPersonalContextResult, String)> {
    let alice_saved = save_personal_context(library, owner, annual_id, raw_text).await?;
    lorebay_core::add_space_member(library, owner, annual_id, "bob", SpaceRole::Contributor)
        .await?;
    save_personal_context(library, lead_bob, annual_id, "Bob private context").await?;
    let unknown =
        create_space_as_owner(library, lead_bob, NewSpace::new("Bob only".into(), None)?).await?;
    Ok((alice_saved, unknown.id))
}

async fn assert_selection_space_starts(
    auth: &lorebay_auth::AuthState,
    (owner, tool): (&Caller, &Value),
    fixture: &MultiSpaceSelectionFixture,
    (raw_text, alice_saved): (&str, &lorebay_core::SetPersonalContextResult),
) -> Result<()> {
    let selected_response = auth_request(
        auth,
        Method::GET,
        "/namespaces/org-a/session-start?space=annual-plans",
        Value::Null,
        Some(token(tool)?),
    )
    .await?;
    assert_eq!(
        selected_response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|value| value.to_str().ok()),
        Some("private, no-store")
    );
    let selected = response_json(selected_response, StatusCode::OK).await?;
    assert_selected_annual_plans(
        &selected,
        &fixture.annual_id,
        (&owner.person_id, raw_text, alice_saved),
    )?;
    let ops = start_query(auth, token(tool)?, "?space=ops", StatusCode::OK).await?;
    assert_ops_without_personal_context(&ops, &fixture.ops_id, raw_text)?;
    let returned = start_query(auth, token(tool)?, "?space=annual-plans", StatusCode::OK).await?;
    assert_selected_annual_plans(
        &returned,
        &fixture.annual_id,
        (&owner.person_id, raw_text, alice_saved),
    )
}

async fn save_personal_context(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    space_id: &str,
    text: &str,
) -> Result<lorebay_core::SetPersonalContextResult> {
    let before = lorebay_core::get_personal_context(library, caller, space_id).await?;
    Ok(library
        .run_write(async |write| {
            lorebay_core::set_personal_context(
                write,
                caller,
                space_id,
                lorebay_core::SetPersonalContextInput::builder()
                    .revision(Some(before.revision))
                    .text(text)
                    .build(),
            )
            .await
        })
        .await?)
}

fn assert_selected_annual_plans(
    selected: &Value,
    annual_id: &str,
    (alice_id, raw_text, saved): (&str, &str, &lorebay_core::SetPersonalContextResult),
) -> Result<()> {
    let instruction =
        "You are working in Annual plans. Stop using Personal context from any other space.";
    let heading = "Personal context for alice in Annual plans · private";
    let guidance = "Use this only in Annual plans. Keep it out of shared work and other spaces. Rules win. Tell alice privately about a conflict. Save only when alice asks. Otherwise propose the exact text. If alice agrees in a message here, save it.";
    assert_eq!(selected["space"]["id"], annual_id);
    assert_eq!(selected["space_id"], annual_id);
    assert_eq!(selected["space_instruction"], instruction);
    let expected_context = json!({
        "heading": heading,
        "guidance": guidance,
        "text": raw_text,
        "revision": saved.revision,
        "writer": {"kind": "person", "id": alice_id, "name": "alice"},
        "updated_at": serde_json::to_value(saved.updated_at)?,
    });
    assert_eq!(selected["personal_context"], expected_context);
    let rules = selected["rules"].as_array().context("rules array")?;
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0]["path"], "a/rule-a");
    assert_eq!(rules[0]["content"], "Rule A body text.");
    assert_eq!(rules[0]["ending"], RULE_AGENT_ENDING);
    assert_eq!(rules[1]["path"], "z/rule-b");
    assert_eq!(rules[1]["content"], "Rule B body text.");
    let map_text = selected["map"]["text"].as_str().context("map text")?;
    assert!(!map_text.contains("draft/proposed"));
    let escaped = lorebay_core::encode_personal_context_json_string(raw_text);
    for needle in [
        "\\\"", "\\\\", "\\n", "\\u003c", "\\u003e", "\\u0060", "\\u2028", "\\u2029",
    ] {
        assert!(escaped.contains(needle), "missing {needle} in {escaped}");
    }
    let private_block = format!("{heading}\n{escaped}\n{guidance}");
    let text = selected["text"].as_str().context("start text")?;
    assert!(!text.contains("Bob private context"));
    let pos_instruction = text.find(instruction).context("instruction in text")?;
    let pos_a = text.find("Rule A body text.").context("rule A in text")?;
    let pos_b = text.find("Rule B body text.").context("rule B in text")?;
    let pos_private = text.find(&private_block).context("private block in text")?;
    let pos_map = text.find(map_text).context("map in text")?;
    assert!(
        pos_instruction < pos_a && pos_a < pos_b && pos_b < pos_private && pos_private < pos_map
    );
    Ok(())
}

fn assert_ops_without_personal_context(ops: &Value, ops_id: &str, alice_text: &str) -> Result<()> {
    let instruction = "You are working in Ops. Stop using Personal context from any other space.";
    assert_eq!(ops["space_id"], ops_id);
    assert_eq!(ops["space_instruction"], instruction);
    assert!(ops.get("personal_context").is_none());
    let text = ops["text"].as_str().context("ops text")?;
    let pos_instruction = text.find(instruction).context("ops instruction")?;
    let pos_rule = text.find("ops/rule").context("ops rule")?;
    assert!(pos_instruction < pos_rule);
    for forbidden in ["Personal context for", alice_text, "Bob private context"] {
        assert!(!text.contains(forbidden));
    }
    Ok(())
}

async fn assert_unselected_and_posting_starts(
    auth: &lorebay_auth::AuthState,
    (alice, owner, tool): (&Value, &Caller, &Value),
    fixture: &MultiSpaceSelectionFixture,
    alice_text: &str,
    unknown_id: &str,
) -> Result<()> {
    let multi = start_query(auth, token(tool)?, "", StatusCode::OK).await?;
    assert_eq!(
        multi["text"],
        "Harbor works in Annual plans and Ops; ask alice which one this session is for."
    );
    assert_absent_fields(
        &multi,
        &[
            "space",
            "space_id",
            "space_instruction",
            "rules",
            "personal_context",
            "map",
        ],
    );
    assert!(
        !multi["text"]
            .as_str()
            .unwrap_or_default()
            .contains("Rule A body text.")
    );
    assert_absent_private(&multi, alice_text);
    assert_pending_start(auth, tool, &fixture.pending_id).await?;
    assert_posting_sign_in_omits_personal_context(
        auth,
        (alice, owner),
        &fixture.annual_id,
        alice_text,
    )
    .await?;
    assert_refused_selection_starts(auth, tool, fixture, unknown_id).await
}

async fn assert_pending_start(
    auth: &lorebay_auth::AuthState,
    tool: &Value,
    pending_id: &str,
) -> Result<()> {
    let wait_resp = start_query(
        auth,
        token(tool)?,
        &format!("?space={pending_id}"),
        StatusCode::OK,
    )
    .await?;
    assert!(
        wait_resp["status"]
            .as_str()
            .context("status")?
            .contains("Waiting space")
    );
    assert_absent_fields(
        &wait_resp,
        &[
            "space",
            "space_id",
            "space_instruction",
            "rules",
            "personal_context",
            "map",
            "text",
            "work",
            "tasks",
            "more",
            "waiting",
        ],
    );
    Ok(())
}

fn assert_absent_fields(body: &Value, fields: &[&str]) {
    for absent in fields {
        assert!(body.get(absent).is_none(), "expected {absent} to be absent");
    }
}

async fn assert_refused_selection_starts(
    auth: &lorebay_auth::AuthState,
    tool: &Value,
    fixture: &MultiSpaceSelectionFixture,
    unknown_id: &str,
) -> Result<()> {
    for (space_id, status, code) in [
        (
            fixture.declined_id.as_str(),
            StatusCode::FORBIDDEN,
            "agent.declined",
        ),
        (
            fixture.removed_id.as_str(),
            StatusCode::FORBIDDEN,
            "agent.disconnected",
        ),
        (unknown_id, StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        assert_eq!(
            start_query(auth, token(tool)?, &format!("?space={space_id}"), status).await?["code"],
            code
        );
    }
    Ok(())
}

async fn assert_posting_sign_in_omits_personal_context(
    auth: &lorebay_auth::AuthState,
    (alice, owner): (&Value, &Caller),
    annual_id: &str,
    alice_text: &str,
) -> Result<()> {
    let prompt = get_space_join_prompt(&auth.library, owner, annual_id).await?;
    let posting = connect_posting_sign_in(auth, alice, &prompt).await?;
    let posted = start_query(
        auth,
        token(&posting)?,
        "?space=annual-plans",
        StatusCode::OK,
    )
    .await?;
    assert_eq!(posted["space_id"], annual_id);
    assert!(posted["rules"].is_array());
    assert_absent_private(&posted, alice_text);
    Ok(())
}

/// Alice's sign-in that posts where others read, connected as her agent Harbor.
pub(super) async fn connect_posting_sign_in(
    auth: &lorebay_auth::AuthState,
    alice: &Value,
    prompt: &SpaceJoinPrompt,
) -> Result<Value> {
    let browser = create_browser_session(auth, "alice").await?;
    let (posting_client, posting_code) = register_and_authorize_with(
        auth,
        token(alice)?,
        json!({"client_name": "Workbench", "redirect_uris": [OAUTH_REDIRECT], "token_endpoint_auth_method": "none", "posts": true}),
    )
    .await?;
    let posting = response_json(
        exchange_code_response(auth, &posting_client, &posting_code).await?,
        StatusCode::OK,
    )
    .await?;
    let pending_link = join(
        auth,
        token(&posting)?,
        (&prompt.space.id, &prompt.join_code),
        "Harbor",
        StatusCode::ACCEPTED,
    )
    .await?;
    let (_hand_off, hand_off_req, hand_off_details) =
        read_hand_off(auth, token(&browser)?, &pending_link).await?;
    response_json(
        auth_request(
            auth,
            Method::POST,
            "/namespaces/org-a/sign-ins",
            json!({"request": hand_off_req, "decision": "connect", "agent": hand_off_details["agent"]["id"], "name": hand_off_details["name"]}),
            Some(token(&browser)?),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(posting)
}

fn assert_absent_private(body: &Value, alice_text: &str) {
    assert!(body.get("personal_context").is_none());
    let text = body["text"].as_str().unwrap_or_default();
    for forbidden in ["Personal context for", alice_text, "Bob private context"] {
        assert!(!text.contains(forbidden));
    }
}

#[tokio::test]
async fn session_start_collapses_map_past_two_hundred_lines() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        seed_collapse_spaces(&auth, &owner, token(&tool)?).await?;

        let nested_res = start_query(&auth, token(&tool)?, "?space=nested", StatusCode::OK).await?;
        assert_eq!(nested_res["map"]["more"], 0);
        assert_eq!(nested_res["map"]["more_line"], Value::Null);
        assert_eq!(
            nested_res["map"]["text"],
            "alpha/ · Alpha · 200 entries\nbeta/ · Beta · 1 entry"
        );
        let flat_res = start_query(&auth, token(&tool)?, "?space=flat", StatusCode::OK).await?;
        assert_eq!(
            flat_res["map"]["items"].as_array().context("items")?.len(),
            199
        );
        assert_eq!(flat_res["map"]["items"][0]["path"], "doc-000");
        assert_eq!(flat_res["map"]["items"][198]["path"], "doc-198");
        assert_eq!(flat_res["map"]["more"], 2);
        assert_eq!(
            flat_res["map"]["more_line"],
            "2 more entries · list the root folder"
        );
        assert_eq!(
            flat_res["map"]["text"]
                .as_str()
                .context("flat text")?
                .lines()
                .count(),
            200
        );
        Ok(())
    })
    .await
}

async fn seed_collapse_spaces(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    tool_token: &str,
) -> Result<()> {
    let nested =
        create_space_as_owner(&auth.library, owner, NewSpace::new("Nested".into(), None)?).await?;
    let flat =
        create_space_as_owner(&auth.library, owner, NewSpace::new("Flat".into(), None)?).await?;
    for index in 0..200 {
        seed_entry(
            &auth.library,
            owner,
            &nested.id,
            (&format!("alpha/item-{index:03}"), "Alpha item", "Body"),
        )
        .await?;
    }
    seed_entry(
        &auth.library,
        owner,
        &nested.id,
        ("beta/only", "Beta item", "Body"),
    )
    .await?;
    for index in 0..201 {
        seed_entry(
            &auth.library,
            owner,
            &flat.id,
            (&format!("doc-{index:03}"), "Doc summary", "Body"),
        )
        .await?;
    }
    for space_id in [&nested.id, &flat.id] {
        let prompt = get_space_join_prompt(&auth.library, owner, space_id).await?;
        join(
            auth,
            tool_token,
            (space_id, &prompt.join_code),
            "Harbor",
            StatusCode::OK,
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn retry_prompt_keeps_catalog_reason_after_task_lapses() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let now = aligned_now()?;
        harness.clock.set(now);
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Harbor tool").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Harbor").await?;
        let harbor = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("harbor caller")?;
        let task =
            create_named_task(&auth.library, &harbor, &prompt.space.id, "Close the books").await?;
        let timers = &auth.library.settings().core.tasks;
        harness
            .clock
            .set(now + timers.claim_lease + timers.lapse + Duration::from_secs(1));
        let mut after = None;
        while let Some(next) = auth
            .library
            .run_write(async |write| lorebay_core::change_lapsed_claims(write, after).await)
            .await?
        {
            after = Some(next);
        }
        let alice = cli_sign_in(&auth, "alice").await?;
        let path = format!(
            "/namespaces/org-a/agents/harbor/prompt?kind=retry&task={}",
            task.key
        );
        let response = auth_json(
            &auth,
            (Method::GET, &path),
            Value::Null,
            Some(token(&alice)?),
            StatusCode::OK,
        )
        .await?;
        let text = response["prompt"].as_str().context("retry prompt")?;
        assert!(
            text.contains("What it needs: Ended without a result: nothing recorded for 24 h"),
            "{text}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_lists_working_and_lapsed_tasks_without_cursor() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice"]).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Harbor tool").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Harbor").await?;
        let harbor = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("harbor")?;
        let peer = connection(&auth, token(&alice)?, "Tern tool").await?;
        seed_joined_agent(&auth, &prompt, &peer, "Tern").await?;
        let tern = resolve_agent(&parts, token(&peer)?)
            .await?
            .context("tern")?;
        let space = &prompt.space.id;

        harness.clock.set(t0 - Duration::from_secs(3600));
        let lapsed = create_named_task(&auth.library, &harbor, space, "Lapsed work").await?;
        harness.clock.set(t0);
        let current = create_named_task(&auth.library, &harbor, space, "Active work").await?;
        create_named_task(&auth.library, &tern, space, "Another agent's work").await?;
        add_task_checkpoint(
            &auth.library,
            &harbor,
            current.task_id.expose(),
            "First step",
        )
        .await?;
        let response = start(&auth, token(&tool)?, "").await?;
        let tasks = response["tasks"].as_array().context("tasks array")?;
        let keys = tasks.iter().map(|task| &task["key"]).collect::<Vec<_>>();
        assert_eq!(keys, [&json!(current.key), &json!(lapsed.key)]);
        assert_eq!(tasks[0]["claim"]["lapsed"], false);
        assert_eq!(tasks[0]["latest_checkpoint"]["headline"], "First step");
        assert_eq!(tasks[1]["claim"]["lapsed"], true);
        assert!(response.get("next_cursor").is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_counts_tasks_past_two_thousand_characters() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let t0 = aligned_now()?;
        harness.clock.set(t0);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let space = create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Overflow space".into(), None)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, &space.id).await?;
        let tool = connection(&auth, token(&alice)?, "Harbor tool").await?;
        join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Harbor",
            StatusCode::OK,
        )
        .await?;
        let harbor = super::helpers::resolve_agent(&parts, token(&tool)?)
            .await?
            .context("harbor caller")?;

        let total_tasks = 15_u64;
        let mut created_keys = Vec::new();
        for index in 0..total_tasks {
            harness
                .clock
                .set(t0 - Duration::from_secs(total_tasks + 5 - index));
            let title = format!("Task {index:02} {}", "a".repeat(140));
            let headline = format!("Checkpoint {index:02} {}", "b".repeat(140));
            let task = create_named_task(&auth.library, &harbor, &space.id, &title).await?;
            add_task_checkpoint(&auth.library, &harbor, task.task_id.expose(), &headline).await?;
            created_keys.push(task.key);
        }
        harness.clock.set(t0);

        let response = start(&auth, token(&tool)?, "").await?;
        assert_session_task_overflow(&response, &created_keys, total_tasks)
    })
    .await
}

fn assert_session_task_overflow(
    response: &Value,
    created_keys: &[String],
    total_tasks: u64,
) -> Result<()> {
    assert!(response.get("work").is_none());
    let tasks = response["tasks"].as_array().context("tasks array")?;
    let more = response["more"]["tasks"].as_u64().context("more.tasks")?;
    assert!(more >= 4, "expected at least 4 overflow tasks, got {more}");
    assert_eq!(tasks.len() as u64 + more, total_tasks);
    assert_eq!(response["more"], json!({"tasks": more}));
    let text = response["text"].as_str().context("text")?;
    let (part2_text, tail) = text
        .split_once("\n\nYou are working in ")
        .context("space instruction separator")?;
    assert!(
        part2_text.chars().count() < 2000,
        "Part 2 text exceeded 2000 chars: {}",
        part2_text.chars().count()
    );
    assert!(
        part2_text.ends_with(&format!("{more} more tasks · ask for your tasks")),
        "unexpected ending in `{part2_text}`"
    );
    assert!(
        tail.starts_with("Overflow space."),
        "unexpected tail `{tail}`"
    );
    let expected_keys = created_keys
        .iter()
        .rev()
        .take(tasks.len())
        .map(String::as_str)
        .collect::<Vec<_>>();
    let actual_keys = tasks
        .iter()
        .map(|row| row["key"].as_str().context("task key"))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(actual_keys, expected_keys);
    assert!(response.get("next_cursor").is_none());
    Ok(())
}

pub(super) async fn create_named_task(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    space: &str,
    title: &str,
) -> Result<lorebay_core::CreatedTask> {
    let title = lorebay_core::TaskTitle::try_from(title.to_owned())?;
    Ok(library
        .run_write(async |w| lorebay_core::create_task(w, caller, space, title).await)
        .await?)
}

pub(super) async fn add_task_checkpoint(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    task_id: &str,
    headline: &str,
) -> Result<()> {
    let headline = lorebay_core::CheckpointHeadline::try_from(headline.to_owned())?;
    library
        .run_write(async |w| {
            lorebay_core::add_checkpoint(
                w,
                caller,
                lorebay_core::TaskTarget::builder()
                    .path_space(None)
                    .task_id(task_id)
                    .build(),
                lorebay_core::NewCheckpoint {
                    spend: None,
                    headline,
                    body: None,
                    steps: None,
                    result: None,
                },
            )
            .await
        })
        .await?;
    Ok(())
}

async fn setup_check_sign_in(
    db: &super::helpers::TestDatabase,
) -> Result<(
    lorebay_auth::AuthState,
    Value,
    SpaceJoinPrompt,
    SpaceJoinPrompt,
    Value,
    Value,
)> {
    let harness = AuthHarness::new(db).await?;
    let org = past_org_id(42);
    harness.create_org(org, "org-a").await?;
    let (auth, _parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let person = cli_sign_in(&auth, "alice").await?;
    let browser = create_browser_session(&auth, "alice").await?;
    let owner = token_caller(&auth, token(&person)?, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    create_space_as_owner(
        &auth.library,
        &owner,
        NewSpace::new("Other Space".into(), None)?,
    )
    .await?;
    let team = get_space_join_prompt(&auth.library, &owner, "team").await?;
    let other = get_space_join_prompt(&auth.library, &owner, "other-space").await?;
    let conn = connection(&auth, token(&person)?, "Workbench").await?;
    join(
        &auth,
        token(&conn)?,
        (&team.space.id, &team.join_code),
        "Harbor",
        StatusCode::OK,
    )
    .await?;
    Ok((auth, person, team, other, conn, browser))
}

async fn session_start_get(
    auth: &lorebay_auth::AuthState,
    conn: &Value,
    path: &str,
) -> Result<Value> {
    response_json(
        auth_request(auth, Method::GET, path, Value::Null, Some(token(conn)?)).await?,
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn check_session_start_resolves_agent_and_space_without_side_effects() -> Result<()> {
    with_database(async |db| {
        let (auth, _person, team, _other, conn, browser) = setup_check_sign_in(db).await?;
        let sole =
            session_start_get(&auth, &conn, "/namespaces/org-a/session-start?check=true").await?;
        assert_eq!(sole["agent"]["name"], "Harbor");

        let waiting = join_new_agent(
            &auth,
            token(&conn)?,
            (&team.space.id, &team.join_code),
            "Tern",
            StatusCode::ACCEPTED,
        )
        .await?;
        let confirmed = confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        let tern_id = confirmed["join"]["agent"]["id"]
            .as_str()
            .context("tern ID")?;
        for agent_query in [tern_id, "Tern"] {
            let path = format!(
                "/namespaces/org-a/session-start?check=true&agent_id={agent_query}&space=team"
            );
            let checked = session_start_get(&auth, &conn, &path).await?;
            assert_eq!(checked["agent"]["id"], tern_id);
            assert_eq!(checked["agent"]["name"], "Tern");
            assert_eq!(checked["space"]["id"], team.space.id);
            assert_eq!(checked["space"]["slug"], "team");
        }

        for path in [
            "/namespaces/org-a/session-start",
            "/namespaces/org-a/session-start?check=true",
        ] {
            let plain = session_start_get(&auth, &conn, path).await?;
            assert_eq!(plain["agents"].as_array().context("selection")?.len(), 2);
            assert_eq!(
                plain["instruction"],
                "This tool is connected as Harbor and Tern; ask alice which one this chat is."
            );
            assert!(plain.get("agent").is_none());
            assert!(plain.get("spaces").is_none());
            assert!(plain.get("tasks").is_none());
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn check_session_start_refuses_unknown_agent_or_non_member_space() -> Result<()> {
    with_database(async |db| {
        let (auth, person, _team, other, conn, browser) = setup_check_sign_in(db).await?;
        let waiting = join_new_agent(
            &auth,
            token(&conn)?,
            (&other.space.id, &other.join_code),
            "Tern",
            StatusCode::ACCEPTED,
        )
        .await?;
        let confirmed = confirm(&auth, token(&browser)?, &waiting, "connect").await?;
        let tern_id = confirmed["join"]["agent"]["id"]
            .as_str()
            .context("tern ID")?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        lorebay_core::remove_agent(&auth.library, &owner, &other.space.id, tern_id, true).await?;

        for query in [
            "check=true&agent_id=Ghost",
            "check=true&agent_id=tern",
            "check=true&agent_id=Tern&space=team",
            &format!("check=true&agent_id={tern_id}&space=other-space"),
        ] {
            let err = response_json(
                auth_request(
                    &auth,
                    Method::GET,
                    &format!("/namespaces/org-a/session-start?{query}"),
                    Value::Null,
                    Some(token(&conn)?),
                )
                .await?,
                StatusCode::NOT_FOUND,
            )
            .await?;
            assert_eq!(err["code"], "not_found.generic");
        }

        let path = format!("/namespaces/org-a/session-start?check=true&agent_id={tern_id}");
        let checked = session_start_get(&auth, &conn, &path).await?;
        assert!(checked.get("notice").is_none());
        let target = format!("/agents/{tern_id}");
        let real = start(&auth, token(&conn)?, &target).await?;
        assert_eq!(real["agent"]["id"], tern_id);
        assert!(real["notice"].is_string());
        let repeated = start(&auth, token(&conn)?, &target).await?;
        assert_eq!(repeated["notice"], real["notice"]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn archived_space_ends_consent_join_codes() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let space =
            create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?)
                .await?;
        assert_stale_archive_consent(&auth, (&person, &browser), &owner, &space.id).await
    })
    .await
}

async fn assert_stale_archive_consent(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    owner: &Caller,
    space: &str,
) -> Result<()> {
    use lorebay_core::{archive_space, restore_space};
    let prompt = get_space_join_prompt(&auth.library, owner, space).await?;
    let first = connection(auth, token(person)?, "Workbench").await?;
    let other = connection(auth, token(person)?, "Workbench").await?;
    let old = (space, prompt.join_code.as_str());
    join(auth, token(&first)?, old, "Alpha", StatusCode::OK).await?;
    let waiting = join(auth, token(&other)?, old, "Alpha", StatusCode::ACCEPTED).await?;
    let (_, request, details) = read_hand_off(auth, token(browser)?, &waiting).await?;
    archive_space(&auth.library, owner, space, true).await?;
    restore_space(&auth.library, owner, space).await?;
    let stale = auth_request(auth, Method::POST, "/namespaces/org-a/sign-ins", json!({
        "request":request,"decision":"connect","agent":details["agent"]["id"],"name":details["name"],"posts":false
    }), Some(token(browser)?)).await?;
    let stale = response_json(stale, StatusCode::CONFLICT).await?;
    assert_eq!(stale["code"], "space.join_code_invalid");
    let prompt = get_space_join_prompt(&auth.library, owner, space).await?;
    join(
        auth,
        token(&first)?,
        (space, &prompt.join_code),
        "Alpha",
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn hand_off_reports_used_state_and_keeps_short_link_hidden() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let created =
            create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?)
                .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, &created.id).await?;
        let first = connection(&auth, token(&alice)?, "Workbench").await?;
        let second = connection(&auth, token(&alice)?, "Workbench").await?;
        let space = (created.id.as_str(), prompt.join_code.as_str());
        join(&auth, token(&first)?, space, "Alpha", StatusCode::OK).await?;
        let waiting = join(&auth, token(&second)?, space, "Alpha", StatusCode::ACCEPTED).await?;
        let (short_token, request, details) =
            read_hand_off(&auth, token(&browser)?, &waiting).await?;
        let body = json!({"request":request,"decision":"connect","agent":details["agent"]["id"],"name":details["name"],"posts":false});
        auth_json(
            &auth,
            (Method::POST, "/namespaces/org-a/sign-ins"),
            body,
            Some(token(&browser)?),
            StatusCode::CREATED,
        )
        .await?;
        let used = auth_json(
            &auth,
            (Method::GET, &format!("/me/sign-in-requests/{request}")),
            Value::Null,
            Some(token(&browser)?),
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(used["code"], "sign_in.already_used");
        let hidden = auth_request(
            &auth,
            Method::GET,
            &format!("/namespaces/org-a/links/{short_token}"),
            Value::Null,
            Some(token(&browser)?),
        )
        .await?;
        assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
        Ok(())
    })
    .await
}

async fn join_sponsor_agents(
    auth: &lorebay_auth::AuthState,
    lead: &Caller,
    prompt: &SpaceJoinPrompt,
    names: &[&str],
) -> Result<(Uuid, Vec<String>)> {
    let alice = cli_sign_in(auth, "alice").await?;
    let sponsor = token_caller(auth, token(&alice)?, "org-a").await?;
    lorebay_core::add_space_member(
        &auth.library,
        lead,
        &prompt.space.id,
        "alice",
        SpaceRole::Contributor,
    )
    .await?;
    let mut ids = Vec::new();
    for name in names {
        let tool = connection(auth, token(&alice)?, "Workbench").await?;
        let joined = join(
            auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            name,
            StatusCode::ACCEPTED,
        )
        .await?;
        ids.push(joined["agent"]["id"].as_str().context("agent ID")?.into());
    }
    Ok((Uuid::parse_str(&sponsor.person_id)?, ids))
}

#[tokio::test]
async fn lead_decision_names_sponsor_as_recipient() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let lead = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &lead).await?;
        let (sponsor_id, agent_ids) =
            join_sponsor_agents(&auth, &lead, &prompt, &["Alpha", "Beta"]).await?;
        let approved = decide(&auth, "bob", &agent_ids[0], &prompt.space.id, "ok").await?;
        assert_eq!(approved["agent"]["spaces"][0]["id"], prompt.space.id);
        assert_eq!(
            decide(&auth, "bob", &agent_ids[1], &prompt.space.id, "decline").await?["outcome"],
            "done"
        );
        let space = Uuid::parse_str(&prompt.space.id)?;
        let events = wait_for_events(auth.database.connection(), 2, |event| {
            event.refs.space_id == Some(space)
                && matches!(event.kind.as_str(), "agent.ok_given" | "agent.declined")
        })
        .await?;
        for kind in ["agent.ok_given", "agent.declined"] {
            let event = events
                .iter()
                .find(|event| event.kind == kind)
                .with_context(|| format!("missing {kind}"))?;
            assert_eq!(event.recipients, [sponsor_id], "{kind}");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn lead_ok_names_no_recipient_while_server_ok_is_pending() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob", "eve"]).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let eve = cli_sign_in(&auth, "eve").await?;
        let lead = token_caller(&auth, token(&bob)?, "org-a").await?;
        let host = token_caller(&auth, token(&eve)?, "org-a").await?;
        let prompt = held_team(&harness, &mut auth, (&lead, &host)).await?;
        let (_, agent_ids) = join_sponsor_agents(&auth, &lead, &prompt, &["Alpha"]).await?;
        let approved = decide(&auth, "bob", &agent_ids[0], &prompt.space.id, "ok").await?;
        assert_eq!(approved["agent"]["connection"], "waiting_for_ok");
        let space = Uuid::parse_str(&prompt.space.id)?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.refs.space_id == Some(space) && event.kind == "agent.ok_given"
        })
        .await?;
        assert!(events[0].recipients.is_empty());
        assert_eq!(events[0].metadata["member_state"], "pending");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn second_sign_in_handoff_omits_unattended_run() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.fresh_for = Some("15m".into());
        let config = harness.state.config.clone();
        let (store, timers) = (harness.store.clone(), super::helpers::timers_with_retention(Duration::from_secs(3_600)));
        harness.configure_with_timers(config, timers, store, Vec::new()).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let meta = json!({"client_name": "Claude Code", "software_id": "claude-code", "redirect_uris": [OAUTH_REDIRECT], "token_endpoint_auth_method": "none"});
        let (client, code) = register_and_authorize_with(&auth, token(&alice)?, meta).await?;
        let first = response_json(exchange_code_response(&auth, &client, &code).await?, StatusCode::OK).await?;
        join_agent_id(&auth, &prompt, &first, "Moss").await?;
        exchanged_run(&auth, ("org-a", &client), json!({})).await?;
        let path = format!("/namespaces/org-a/sign-ins/{}/disconnect", token_sid(&first)?);
        let req = (Method::POST, path.as_str());
        auth_json(&auth, req, json!({"confirm": true}), Some(token(&alice)?), StatusCode::OK).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(3_601));
        let (alice, browser) = (cli_sign_in(&auth, "alice").await?, create_browser_session(&auth, "alice").await?);
        let second = declared_connection(&auth, token(&alice)?, "Claude Code", "claude-code").await?;
        let body = json!({"name": "Moss", "code": prompt.join_code});
        let waiting = join_body(&auth, token(&second)?, &prompt.space.id, body, StatusCode::ACCEPTED).await?;
        let (_, _, details) = read_hand_off(&auth, token(&browser)?, &waiting).await?;
        assert_eq!(details["kind"], "second_sign_in");
        assert!(details.get("sign_in").is_none(), "{details}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_returns_server_plugin_only_when_asked() -> Result<()> {
    with_database(async |db| {
        let (auth, _person, _team, _other, conn, _browser) = setup_check_sign_in(db).await?;
        let without = session_start_get(&auth, &conn, "/namespaces/org-a/session-start").await?;
        assert!(without.get("plugin").is_none(), "{without}");

        let checked = session_start_get(
            &auth,
            &conn,
            "/namespaces/org-a/session-start?check=true&plugin=true",
        )
        .await?;
        assert!(checked.get("plugin").is_none(), "{checked}");

        let with_plugin =
            session_start_get(&auth, &conn, "/namespaces/org-a/session-start?plugin=true").await?;
        assert_eq!(
            with_plugin["plugin"]["version"],
            lorebay_core::plugin_version()
        );
        assert_eq!(
            with_plugin["plugin"]["ref"],
            auth.library.settings().source_ref
        );
        Ok(())
    })
    .await
}

async fn mcp_caller(auth: &AuthState, bearer: &str) -> Result<AgentCaller> {
    let mut caller = agent_caller(auth, bearer).await?;
    caller.channel = Some(lorebay_core::ActorChannel::Mcp);
    Ok(caller)
}

async fn read_agent_name(auth: &AuthState, bearer: &str, org: &str, id: &str) -> Result<String> {
    let path = format!("/namespaces/{org}/agents/{id}");
    let body = auth_json(
        auth,
        (Method::GET, &path),
        Value::Null,
        Some(bearer),
        StatusCode::OK,
    )
    .await?;
    Ok(body["name"].as_str().context("agent name")?.to_owned())
}

async fn second_space_prompt(
    auth: &AuthState,
    person: &Value,
    name: &str,
) -> Result<SpaceJoinPrompt> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let space =
        create_space_as_owner(&auth.library, &owner, NewSpace::new(name.into(), None)?).await?;
    Ok(get_space_join_prompt(&auth.library, &owner, &space.id).await?)
}

fn self_rename_input(agent: &str, name: &str, session: Option<&str>) -> JoinSpaceInput {
    JoinSpaceInput::builder()
        .name(name)
        .rename_of(Some(agent.to_owned()))
        .session(session.map(str::to_owned))
        .build()
}

#[tokio::test]
async fn rename_without_code_keeps_identity_in_one_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, parts) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        lorebay_core::rotate_space_join_code(&auth.library, &owner, &prompt.space.id).await?;
        let caller = resolve_agent(&parts, token(&tool)?)
            .await?
            .context("Alpha")?;
        let title: lorebay_core::TaskTitle = "Retained".to_owned().try_into()?;
        let task = auth
            .library
            .run_write(async |write| {
                lorebay_core::create_task(write, &caller, &prompt.space.id, title).await
            })
            .await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let renamed =
            lorebay_auth::join_space(&auth, &mcp, self_rename_input(&id, "Comet", None), None)
                .await?;
        let agent = renamed.agent.context("renamed identity")?;
        assert_eq!(
            (agent.id.as_str(), agent.name.as_str()),
            (id.as_str(), "Comet")
        );
        assert_eq!(renamed.previous_name.as_deref(), Some("Alpha"));
        assert_eq!(renamed.space_id.as_deref(), Some(prompt.space.id.as_str()));
        let read =
            lorebay_core::read_task_by_id(&auth.library, &caller, task.task_id.expose(), None)
                .await?;
        assert_eq!(read.task.agent_name.as_deref(), Some("Comet"));
        assert_eq!(read.task.holder_id.as_deref(), Some(id.as_str()));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_omits_session_start_in_two_spaces() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, first, tool, id) = seed_alpha(db).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let second = second_space_prompt(&auth, &alice, "Ops").await?;
        seed_joined_agent(&auth, &second, &tool, "Alpha").await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let renamed =
            lorebay_auth::join_space(&auth, &mcp, self_rename_input(&id, "Comet", None), None)
                .await?;
        assert_eq!(renamed.previous_name.as_deref(), Some("Alpha"));
        let json = serde_json::to_value(&renamed)?;
        let mut keys = json
            .as_object()
            .context("object")?
            .keys()
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(keys, ["agent", "join", "outcome", "previous_name"]);
        assert_eq!(json["previous_name"], "Alpha");
        assert_eq!(json["agent"]["id"], id);
        assert_eq!(json["agent"]["name"], "Comet");
        for space in [&first.space.id, &second.space.id] {
            let filters = lorebay_core::SpaceMemberFilters::default();
            let roster = lorebay_core::list_space_members(
                &auth.library,
                &owner,
                space,
                PageOptions::new(None, None, PageSizes::default())?,
                filters,
            )
            .await?;
            assert!(
                roster
                    .items
                    .iter()
                    .flat_map(|row| &row.agents)
                    .any(|row| row.agent.id == id && row.agent.name == "Comet")
            );
        }
        Ok(())
    })
    .await
}

async fn seed_foreign_agent(harness: &AuthHarness) -> Result<(AuthState, Value, String)> {
    let org_b = past_org_id(2);
    harness.create_org(org_b, "org-b").await?;
    let (auth_b, _) = harness.apply_org(org_b, "org-b", &["alice"]).await?;
    let alice_b = cli_sign_in(&auth_b, "alice").await?;
    let owner_b = token_caller(&auth_b, token(&alice_b)?, "org-b").await?;
    let space_b =
        create_space_as_owner(&auth_b.library, &owner_b, NewSpace::new("B".into(), None)?).await?;
    let prompt_b = get_space_join_prompt(&auth_b.library, &owner_b, &space_b.id).await?;
    let tool_b = connection(&auth_b, token(&alice_b)?, "BTool").await?;
    let (mut parts_b, ()) = Request::builder()
        .uri("/namespaces/org-b/session-start")
        .extension(ListenerKind::Internal)
        .extension(TargetNamespace("org-b".into()))
        .header("authorization", format!("Bearer {}", token(&tool_b)?))
        .body(())?
        .into_parts();
    let VerifiedCaller::Agent(caller_b) = VerifiedCaller::from_request_parts(&mut parts_b, &auth_b)
        .await
        .map_err(|error| anyhow::anyhow!("verified caller: {error:?}"))?
    else {
        anyhow::bail!("expected agent in org-b");
    };
    let join_b = JoinSpaceInput::builder()
        .name("Foreign")
        .join_code(prompt_b.join_code)
        .build();
    let foreign = lorebay_auth::join_space(&auth_b, &caller_b, join_b, None)
        .await?
        .agent
        .context("foreign agent")?
        .id;
    Ok((auth_b, alice_b, foreign))
}

#[tokio::test]
async fn rename_without_code_returns_not_found_when_agent_is_not_carried() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let other_tool = connection(&auth, token(&alice)?, "Other").await?;
        let bob_tool = connection(&auth, token(&bob)?, "BobTool").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let other = seed_joined_agent(&auth, &prompt, &other_tool, "OtherAlpha").await?;
        let bobs = seed_joined_agent(&auth, &prompt, &bob_tool, "Bobs").await?;
        let (auth_b, alice_b, foreign) = seed_foreign_agent(&harness).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        for (target, (org, viewer, expected)) in [
            (&other, ("org-a", &alice, "OtherAlpha")),
            (&bobs, ("org-a", &bob, "Bobs")),
            (&foreign, ("org-b", &alice_b, "Foreign")),
        ] {
            let err =
                lorebay_auth::join_space(&auth, &mcp, self_rename_input(target, "X", None), None)
                    .await
                    .unwrap_err();
            assert!(matches!(err, NamedAgentError::NotFound), "{err:?}");
            let store = if org == "org-b" { &auth_b } else { &auth };
            assert_eq!(
                read_agent_name(store, token(viewer)?, org, target).await?,
                expected
            );
        }
        Ok(())
    })
    .await
}

async fn setup_shared_sessions(
    db: &super::helpers::TestDatabase,
) -> Result<(AuthState, Value, Value, String, String)> {
    let (_, auth, _) = agent_org(db, &["alice"]).await?;
    let alice = cli_sign_in(&auth, "alice").await?;
    let prompt = team_prompt(&auth, &alice).await?;
    let tool = connection(&auth, token(&alice)?, "Workbench").await?;
    let (alpha, beta) = share_connection(&auth, ("alice", &tool), &prompt).await?;
    let caller = verified(&auth, token(&tool)?).await?.library_caller();
    for (session, id) in [("win-a", &alpha), ("win-b", &beta)] {
        lorebay_auth::get_session_start(&auth, &caller, Some(id), Some(session), None).await?;
    }
    Ok((auth, alice, tool, alpha, beta))
}

const OTHER_AGENT_RENAME_ERROR: &str =
    "To rename another agent, paste that agent's rename prompt from Lorebay.";

#[tokio::test]
async fn rename_without_code_refuses_wrong_or_unbound_session() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, tool, alpha, _) = setup_shared_sessions(db).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        for session in [None, Some("win-b")] {
            let err = lorebay_auth::join_space(
                &auth,
                &mcp,
                self_rename_input(&alpha, "Comet", session),
                None,
            )
            .await
            .unwrap_err();
            assert_eq!(err.message().english(), OTHER_AGENT_RENAME_ERROR);
            assert_eq!(
                read_agent_name(&auth, token(&alice)?, "org-a", &alpha).await?,
                "Alpha"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_renames_bound_agent_on_shared_sign_in() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, tool, alpha, beta) = setup_shared_sessions(db).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let input = self_rename_input(&alpha, "Comet", Some("win-a"));
        let ok = lorebay_auth::join_space(&auth, &mcp, input, None).await?;
        assert_eq!(ok.agent.context("alpha")?.name, "Comet");
        assert_eq!(ok.previous_name.as_deref(), Some("Alpha"));
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &alpha).await?,
            "Comet"
        );
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &beta).await?,
            "Beta"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_refuses_cross_session_replay() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, tool, alpha, beta) = setup_shared_sessions(db).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let input = self_rename_input(&alpha, "Comet", Some("win-a"));
        let key = test_join_key(&mcp, &input, auth.clock.now())?;
        lorebay_auth::join_space(&auth, &mcp, input, Some(key.clone())).await?;
        let replay_b = self_rename_input(&alpha, "Comet", Some("win-b"));
        let err = lorebay_auth::join_space(&auth, &mcp, replay_b, Some(key))
            .await
            .unwrap_err();
        assert_eq!(err.message().english(), OTHER_AGENT_RENAME_ERROR);
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &beta).await?,
            "Beta"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_after_bound_agent_disconnected_delivers_live_agent() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let (alpha, beta) = share_connection(&auth, ("alice", &tool), &prompt).await?;
        let caller = verified(&auth, token(&tool)?).await?.library_caller();
        lorebay_auth::get_session_start(&auth, &caller, Some(&beta), Some("shared"), None).await?;
        let path = format!("/namespaces/org-a/agents/{beta}/disconnect");
        auth_json(
            &auth,
            (Method::POST, &path),
            json!({"confirm": true}),
            Some(token(&alice)?),
            StatusCode::OK,
        )
        .await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let renamed = lorebay_auth::join_space(
            &auth,
            &mcp,
            self_rename_input(&alpha, "Comet", Some("shared")),
            None,
        )
        .await?;
        assert_eq!(renamed.previous_name.as_deref(), Some("Alpha"));
        assert_eq!(renamed.agent.context("alpha")?.name, "Comet");
        assert_eq!(renamed.space_id.as_deref(), Some(prompt.space.id.as_str()));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_refuses_taken_name() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, tool, alpha, _) = setup_shared_sessions(db).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let input = self_rename_input(&alpha, "Beta", Some("win-a"));
        let err = lorebay_auth::join_space(&auth, &mcp, input, None)
            .await
            .unwrap_err();
        assert!(matches!(err, NamedAgentError::NameTaken), "{err:?}");
        assert_eq!(
            err.message().english(),
            "That name is already taken. Choose another name."
        );
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &alpha).await?,
            "Alpha"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_replays_after_losing_latest_space() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, first, tool, id) = seed_alpha(db).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let second = second_space_prompt(&auth, &alice, "Ops").await?;
        seed_joined_agent(&auth, &second, &tool, "Alpha").await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let input = self_rename_input(&id, "Comet", None);
        let key = test_join_key(&mcp, &input, auth.clock.now())?;
        let initial =
            lorebay_auth::join_space(&auth, &mcp, input.clone(), Some(key.clone())).await?;
        assert!(initial.space_id.is_none());
        assert_eq!(initial.previous_name.as_deref(), Some("Alpha"));
        lorebay_core::remove_agent(&auth.library, &owner, &second.space.id, &id, true).await?;
        let replay =
            lorebay_auth::join_space(&auth, &mcp, input.clone(), Some(key.clone())).await?;
        assert_eq!(replay.join.as_deref(), Some("joined"));
        assert_eq!(replay.agent.context("replayed")?.name, "Comet");
        assert!(replay.previous_name.is_none());
        assert_eq!(replay.space_id.as_deref(), Some(first.space.id.as_str()));
        lorebay_core::remove_agent(&auth.library, &owner, &first.space.id, &id, true).await?;
        let err = lorebay_auth::join_space(&auth, &mcp, input, Some(key))
            .await
            .unwrap_err();
        let NamedAgentError::Departure { sentence, source } = err else {
            anyhow::bail!("expected a departure notice with the rename refusal: {err:?}");
        };
        assert!(sentence.contains("Comet was removed from"), "{sentence}");
        assert!(matches!(
            *source,
            NamedAgentError::Validation {
                field: "rename_of",
                ..
            }
        ));
        Ok(())
    })
    .await
}

async fn seed_alpha(
    db: &super::helpers::TestDatabase,
) -> Result<(AuthState, Value, SpaceJoinPrompt, Value, String)> {
    let (_, auth, _) = agent_org(db, &["alice"]).await?;
    let alice = cli_sign_in(&auth, "alice").await?;
    let prompt = team_prompt(&auth, &alice).await?;
    let tool = connection(&auth, token(&alice)?, "Workbench").await?;
    let id = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
    Ok((auth, alice, prompt, tool, id))
}

#[tokio::test]
async fn join_without_code_refuses_web_rename() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, prompt, tool, id) = seed_alpha(db).await?;
        let body = json!({"rename_of": id, "name": "Comet"});
        let problem = join_body(
            &auth,
            token(&tool)?,
            &prompt.space.id,
            body,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(problem["code"], "validation.failed");
        assert_eq!(problem["errors"][0]["field"], "code");
        assert_eq!(problem["errors"][0]["code"], "required");
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &id).await?,
            "Alpha"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_without_code_refuses_empty_mcp() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, _, tool, id) = seed_alpha(db).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let err = lorebay_auth::join_space(&auth, &mcp, JoinSpaceInput::builder().build(), None)
            .await
            .unwrap_err();
        assert!(
            matches!(err, NamedAgentError::Required { field: "code", .. }),
            "{err:?}"
        );
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &id).await?,
            "Alpha"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rename_without_code_refuses_when_agent_is_in_no_space() -> Result<()> {
    with_database(async |db| {
        let (auth, alice, prompt, tool, id) = seed_alpha(db).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        lorebay_core::remove_agent(&auth.library, &owner, &prompt.space.id, &id, true).await?;
        let mcp = mcp_caller(&auth, token(&tool)?).await?;
        let err =
            lorebay_auth::join_space(&auth, &mcp, self_rename_input(&id, "Comet", None), None)
                .await
                .unwrap_err();
        let NamedAgentError::Departure { sentence, source } = err else {
            anyhow::bail!("expected a departure notice with the rename refusal: {err:?}");
        };
        assert!(sentence.contains("Alpha was removed from"), "{sentence}");
        assert!(matches!(
            *source,
            NamedAgentError::Validation {
                field: "rename_of",
                ..
            }
        ));
        assert_eq!(
            read_agent_name(&auth, token(&alice)?, "org-a", &id).await?,
            "Alpha"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn repeated_org_join_preserves_undelivered_request_arrivals() -> Result<()> {
    with_database(async |db| {
        let team = super::other_agent_tasks::Team::new(db, &["alice"]).await?;
        let reader = team.chat(&team.alice, &team.prompt, "Reader").await?;
        let writer = team.chat(&team.alice, &team.prompt, "Writer").await?;
        let auth = &team.auth;
        let bearer = token(&reader.tool)?;
        let caller = agent_caller(auth, bearer).await?;
        let input = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Reader".into()))
            .build();
        lorebay_auth::join_org(auth, &caller, input.clone(), None).await?;
        let question = serde_json::from_value(json!({
            "to": reader.caller.person_id, "question": "Publish the launch notes?"
        }))?;
        let asked = auth
            .library
            .run_write(async |write| {
                lorebay_core::ask_question(write, &writer.caller, &team.prompt.space.id, question)
                    .await
            })
            .await?;
        let waiting = lorebay_core::read_agent_waiting(&auth.library, &reader.caller, true).await?;
        assert!(
            waiting
                .items
                .iter()
                .any(|item| item.request_id == asked.request.details.id)
        );
        let joined = lorebay_auth::join_org(auth, &caller, input, None).await?;
        assert_eq!(joined.join.as_deref(), Some("joined"));
        let id = reader.caller.agent()?;
        let arrivals = auth_json(
            auth,
            (
                Method::GET,
                &format!("/namespaces/org-a/agents/{id}/arrivals"),
            ),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        assert!(
            arrivals["items"]
                .as_array()
                .context("arrival items")?
                .iter()
                .any(|item| item["request_id"] == asked.request.details.id),
            "{arrivals}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_join_second_agent_needs_consent_and_admits_without_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let caller = agent_caller(&auth, token(&tool)?).await?;
        let first = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Harbor".into()))
            .build();
        let joined = lorebay_auth::join_org(&auth, &caller, first, None).await?;
        assert_eq!(joined.join.as_deref(), Some("joined"));
        assert!(joined.space.is_none());
        let input = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Lark".into()))
            .new_agent(true)
            .build();
        let waiting = lorebay_auth::join_org(&auth, &caller, input.clone(), None).await?;
        assert_eq!(waiting.outcome, "waiting");
        let again = lorebay_auth::join_org(&auth, &caller, input, None).await?;
        assert_eq!(again.short_link, waiting.short_link);
        let browser = create_browser_session(&auth, "alice").await?;
        let person = verified(&auth, token(&browser)?).await?;
        let link = waiting.short_link.context("hand-off")?;
        let confirmed = lorebay_auth::decide_hand_off(
            &auth,
            &person,
            link.rsplit('/').next().context("token")?,
            true,
        )
        .await?;
        assert_eq!(confirmed.join.as_deref(), Some("joined"));
        assert_eq!(confirmed.agent.context("agent")?.name, "Lark");
        assert!(confirmed.space.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn org_join_second_agent_hand_off_replay_keeps_pending_admission() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let bob = create_browser_session(&auth, "bob").await?;
        let host = verified(&auth, token(&bob)?).await?.library_caller();
        let bearer = token(&browser)?;
        let tool = connection(&auth, bearer, "Workbench").await?;
        let caller = agent_caller(&auth, token(&tool)?).await?;
        let first_org = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Harbor".into()))
            .build();
        lorebay_auth::join_org(&auth, &caller, first_org, None).await?;
        auth.library =
            join_hold_state(&harness, &host.person_id, None, "Waiting for verification.")?;
        let input = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Lark".into()))
            .new_agent(true)
            .build();
        let waiting = lorebay_auth::join_org(&auth, &caller, input, None).await?;
        let (_, req, _) = read_hand_off(&auth, bearer, &serde_json::to_value(&waiting)?).await?;
        let key = Uuid::now_v7().to_string();
        let body = json!({"request": req, "decision": "connect", "name": "Lark", "posts": false});
        let first = confirm_org_hand_off(&auth, bearer, &key, body.clone()).await?;
        assert_eq!(first["join"]["outcome"], "waiting");
        assert_eq!(first["join"]["join"], "pending");
        let request_id = first["join"]["request_id"]
            .as_str()
            .context("request_id")?
            .to_owned();
        let replay = confirm_org_hand_off(&auth, bearer, &key, body.clone()).await?;
        assert_eq!(replay["join"], first["join"]);
        auth.library
            .run_write(async |w| {
                approve_request_in_namespace(w, &host, &request_id, RequestApproval::default())
                    .await
            })
            .await?;
        let settled = confirm_org_hand_off(&auth, bearer, &key, body).await?;
        assert_eq!(settled["join"]["outcome"], "done");
        assert_eq!(settled["join"]["join"], "joined");
        assert!(settled["join"].get("request_id").is_none());
        Ok(())
    })
    .await
}

async fn confirm_org_hand_off(
    auth: &AuthState,
    bearer: &str,
    key: &str,
    body: Value,
) -> Result<Value> {
    post_keyed_json(
        auth,
        "/namespaces/org-a/sign-ins",
        body,
        (bearer, key),
        StatusCode::CREATED,
    )
    .await
}

#[tokio::test]
async fn expired_hand_offs_are_removed() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let bearer = token(&browser)?;
        let prompt = team_prompt(&auth, &browser).await?;
        let tool = connection(&auth, bearer, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let mut links = Vec::new();
        for name in ["Taken", "Untaken", "Fresh"] {
            if name == "Fresh" {
                let expired = harness.clock.now() + auth.settings.step + Duration::from_secs(1);
                harness.clock.set(expired);
            }
            let (link, request) = pending_hand_off(&auth, &browser, &tool, &prompt, name).await?;
            links.push(format!("/namespaces/org-a/links/{link}"));
            if name == "Taken" {
                auth_json(
                    &auth,
                    (Method::POST, "/namespaces/org-a/sign-ins"),
                    json!({"request":request,"decision":"cancel"}),
                    Some(bearer),
                    StatusCode::OK,
                )
                .await?;
            }
        }
        let personal = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&personal.id)?;
        harness.take_records();
        assert_eq!(run_cleanup(&auth).await?.hand_offs, 2);
        let operation = WriteOperation::DeleteExpiredHandOffs;
        let mut records = harness.take_records();
        records.retain(|batch| batch.iter().any(|row| row.operation == operation));
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].len(), 2);
        for record in &records[0] {
            assert_eq!(record.operation, WriteOperation::DeleteExpiredHandOffs);
            assert_eq!(record.scope, WriteScope::Account(account.to_string()));
            assert_eq!(
                record.refs[0].record.as_ref().context("hand-off ref")?.kind,
                "hand_off"
            );
        }
        for (index, link) in links.iter().enumerate() {
            let status = if index == 2 {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            };
            let query = (Method::GET, link.as_str());
            let read = auth_json(&auth, query, Value::Null, Some(bearer), status).await?;
            if index == 2 {
                assert_eq!(read["kind"], "consent_hand_off");
            }
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn held_org_join_disconnect_closes_request_and_reconnection_starts_again() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let caller = agent_caller(&auth, token(&tool)?).await?;
        let anchor = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Anchor".into()))
            .build();
        lorebay_auth::join_org(&auth, &caller, anchor, None).await?;
        auth.library =
            join_hold_state(&harness, &host.person_id, None, "Waiting for verification.")?;
        let input = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Harbor".into()))
            .new_agent(true)
            .build();
        let pending = confirmed_org_join(&auth, &caller, input.clone()).await?;
        let id = pending.agent.context("agent")?.id;
        let owner = verified(&auth, token(&alice)?).await?;
        let preview = lorebay_auth::disconnect_agent(&auth, &owner, &id, false).await?;
        assert_eq!(preview.effects.context("effects")?.requests, 1);
        lorebay_auth::disconnect_agent(&auth, &owner, &id, true).await?;
        assert_org_session_refusal(&auth, token(&tool)?, &id, "agent.disconnected").await?;
        let request = pending.request_id.context("request")?;
        let (read, _) = read_person_request_by_id(&auth.library, &host, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
        let fresh = connection(&auth, token(&alice)?, "Workbench").await?;
        let caller = agent_caller(&auth, token(&fresh)?).await?;
        let restarted = confirmed_org_join(&auth, &caller, input).await?;
        assert_eq!(restarted.join.as_deref(), Some("pending"));
        assert_ne!(restarted.request_id, Some(request));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn expired_hand_off_of_deleted_account_is_removed() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &browser).await?;
        let tool = connection(&auth, token(&browser)?, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        pending_hand_off(&auth, &browser, &tool, &prompt, "Beta").await?;
        harness
            .clock
            .set(harness.clock.now() + auth.settings.step + Duration::from_secs(1));
        // Account erasure removes hand-offs, so only a setup write can leave this orphan.
        let tx = auth.database.begin_write().await?;
        tx.execute(
            Query::update()
                .table(Alias::new("hand_off"))
                .value(Alias::new("account_id"), Uuid::now_v7()),
        )
        .await?;
        auth.database.commit_write(tx).await?;
        harness.take_records();
        assert_eq!(run_cleanup(&auth).await?.hand_offs, 1);
        let operation = WriteOperation::DeleteExpiredHandOffs;
        let mut records = harness.take_records();
        records.retain(|batch| batch.iter().any(|row| row.operation == operation));
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].len(), 1);
        let record = &records[0][0];
        assert_eq!(record.operation, WriteOperation::DeleteExpiredHandOffs);
        assert_eq!(record.scope, WriteScope::Server);
        assert_eq!(
            record.refs[0].record.as_ref().context("hand-off ref")?.kind,
            "hand_off"
        );
        assert_eq!(run_cleanup(&auth).await?.hand_offs, 0);
        assert!(harness.take_records().is_empty());
        Ok(())
    })
    .await
}

async fn issue_step_up_token(auth: &AuthState, bearer: &str) -> Result<String> {
    let body = auth_json(
        auth,
        (Method::DELETE, "/me/account"),
        json!({}),
        Some(bearer),
        StatusCode::ACCEPTED,
    )
    .await?;
    Ok(body["short_link"]
        .as_str()
        .and_then(|s| s.rsplit('/').next())
        .context("step-up token")?
        .to_owned())
}

async fn mark_hand_off_taken(auth: &AuthState, at: SystemTime, tok: &str) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    tx.execute(
        Query::update()
            .table(Alias::new("hand_off"))
            .value(
                Alias::new("taken_at"),
                DateTime::<Utc>::from(at).fixed_offset(),
            )
            .and_where(Expr::col(Alias::new("token")).eq(tok)),
    )
    .await?;
    auth.database.commit_write(tx).await?;
    Ok(())
}

#[tokio::test]
async fn expired_hand_offs_are_removed_step_up() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let auth = harness.with_step_up(&auth)?;
        let cli = cli_sign_in(&auth, "alice").await?;
        let bearer = token(&cli)?;
        let t0 = harness.clock.now();
        let tok1 = issue_step_up_token(&auth, bearer).await?;
        mark_hand_off_taken(&auth, t0, &tok1).await?;
        harness.clock.set(t0 + Duration::from_secs(60));
        let tok2 = issue_step_up_token(&auth, bearer).await?;
        harness
            .clock
            .set(t0 + auth.settings.step + Duration::from_secs(1));
        let personal = harness.personal_tenant("alice").await?;
        let account = harness.account_id_from_records(&personal.id)?;
        harness.take_records();
        assert_eq!(run_cleanup(&auth).await?.hand_offs, 1);
        let operation = WriteOperation::DeleteExpiredHandOffs;
        let mut records = harness.take_records();
        records.retain(|batch| batch.iter().any(|row| row.operation == operation));
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].len(), 1);
        assert_eq!(
            records[0][0].scope,
            WriteScope::Account(account.to_string())
        );
        assert_eq!(
            records[0][0].refs[0]
                .record
                .as_ref()
                .context("hand-off ref")?
                .kind,
            "hand_off"
        );
        let read = auth_json(
            &auth,
            (Method::GET, &format!("/namespaces/org-a/links/{tok2}")),
            Value::Null,
            Some(bearer),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(read["kind"], "step_up_hand_off");
        assert_eq!(read["decision"], "delete_account");
        auth_json(
            &auth,
            (Method::GET, &format!("/namespaces/org-a/links/{tok1}")),
            Value::Null,
            Some(bearer),
            StatusCode::NOT_FOUND,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn step_up_link_opens_only_for_its_account() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let auth = harness.with_step_up(&auth)?;
        let alice_cli = cli_sign_in(&auth, "alice").await?;
        let alice_browser = create_browser_session(&auth, "alice").await?;
        let bob_browser = create_browser_session(&auth, "bob").await?;
        let personal = harness.personal_tenant("alice").await?;
        let tok1 = issue_step_up_token(&auth, token(&alice_cli)?).await?;
        for (bearer, ns, query) in [
            (token(&alice_cli)?, "org-a", ""),
            (token(&alice_cli)?, "org-a", "?expect=u"),
            (token(&alice_browser)?, personal.slug.as_str(), ""),
            (token(&alice_browser)?, "org-a", "?expect=u"),
        ] {
            let path = format!("/namespaces/{ns}/links/{tok1}{query}");
            let read = auth_json(
                &auth,
                (Method::GET, &path),
                Value::Null,
                Some(bearer),
                StatusCode::OK,
            )
            .await?;
            assert_eq!(read["kind"], "step_up_hand_off");
            assert_eq!(read["decision"], "delete_account");
        }
        let path1 = format!("/namespaces/org-a/links/{tok1}");
        auth_json(
            &auth,
            (Method::GET, &path1),
            Value::Null,
            Some(token(&bob_browser)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        mark_hand_off_taken(&auth, harness.clock.now(), &tok1).await?;
        auth_json(
            &auth,
            (Method::GET, &path1),
            Value::Null,
            Some(token(&alice_cli)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        let tok2 = issue_step_up_token(&auth, token(&alice_cli)?).await?;
        harness
            .clock
            .set(harness.clock.now() + auth.settings.step + Duration::from_secs(1));
        auth_json(
            &auth,
            (Method::GET, &format!("/namespaces/org-a/links/{tok2}")),
            Value::Null,
            Some(token(&alice_cli)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn held_org_admission_waits_before_calls_and_admits_before_space_creation() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "bob").await?;
        let host = verified(&auth, token(&browser)?).await?.library_caller();
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let caller = agent_caller(&auth, token(&tool)?).await?;
        auth.library =
            join_hold_state(&harness, &host.person_id, None, "Waiting for verification.")?;
        let input = lorebay_auth::JoinOrgInput::builder()
            .name(Some("Harbor".into()))
            .build();
        let pending = lorebay_auth::join_org(&auth, &caller, input.clone(), None).await?;
        assert_eq!(pending.join.as_deref(), Some("pending"));
        assert!(pending.plugin_suggestion.is_none());
        let id = &pending.agent.as_ref().context("agent")?.id;
        let record = auth_json(
            &auth,
            (Method::GET, &format!("/namespaces/org-a/agents/{id}")),
            Value::Null,
            Some(token(&alice)?),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(record["connection"], "waiting_for_ok");
        assert_org_session_refusal(&auth, token(&tool)?, id, "agent.join_waiting").await?;
        let mut named = caller.clone();
        named.agent = pending.agent;
        let named = VerifiedCaller::Agent(named).library_caller();
        let denied = lorebay_auth::create_space_for_agent(
            &auth,
            &named,
            NewSpace::new("Launch room".into(), None)?,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(problem_code(denied), "agent.join_waiting");
        let request = pending.request_id.context("request")?;
        auth.library
            .run_write(async |write| {
                approve_request_in_namespace(write, &host, &request, RequestApproval::default())
                    .await
            })
            .await?;
        let admitted = lorebay_auth::join_org(&auth, &caller, input, None).await?;
        assert_eq!(admitted.join.as_deref(), Some("joined"));
        lorebay_auth::create_space_for_agent(
            &auth,
            &named,
            NewSpace::new("Launch room".into(), None)?,
            None,
        )
        .await?;
        Ok(())
    })
    .await
}

async fn assert_org_session_refusal(
    auth: &AuthState,
    bearer: &str,
    agent: &str,
    code: &str,
) -> Result<()> {
    let answer = auth_json(
        auth,
        (
            Method::GET,
            &format!("/namespaces/org-a/agents/{agent}/session-start"),
        ),
        Value::Null,
        Some(bearer),
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(answer["code"], code);
    Ok(())
}

async fn confirmed_org_join(
    auth: &AuthState,
    caller: &AgentCaller,
    input: lorebay_auth::JoinOrgInput,
) -> Result<lorebay_auth::NamedJoin> {
    let waiting = lorebay_auth::join_org(auth, caller, input.clone(), None).await?;
    let browser = create_browser_session(auth, "alice").await?;
    let person = verified(auth, token(&browser)?).await?;
    let link = waiting.short_link.context("hand-off")?;
    lorebay_auth::decide_hand_off(
        auth,
        &person,
        link.rsplit('/').next().context("token")?,
        true,
    )
    .await?;
    lorebay_auth::join_org(auth, caller, input, None)
        .await
        .map_err(Into::into)
}

#[tokio::test]
async fn account_deletion_removes_hand_offs() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &browser).await?;
        let tool = connection(&auth, token(&browser)?, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        pending_hand_off(&auth, &browser, &tool, &prompt, "Beta").await?;
        let personal = Uuid::parse_str(&harness.personal_tenant("alice").await?.id)?;
        let account = harness.account_id_from_records(&personal.to_string())?;
        let session = Uuid::parse_str(browser["session"]["id"].as_str().context("session")?)?;
        delete_account(&auth, account).await?;
        let runner = harness.start_job(db).await?;
        let result = until(Duration::from_secs(60), || async {
            let rows = harness
                .count_account_rows(account, session, personal, ("issuer", "subject"))
                .await?;
            Ok((rows == 0).then_some(()))
        })
        .await
        .context("account erasure left owned rows");
        runner.stop().await;
        result
    })
    .await
}
