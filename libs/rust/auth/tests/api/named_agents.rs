use axum::extract::FromRequestParts;
use axum::http::Request;
use futures_util::{FutureExt, future::BoxFuture, stream};
use lorebay_auth::{
    AgentCaller, AuthState, JoinOrgInput, JoinSpaceInput, NamedAgentError, VerifiedCaller,
    delete_account,
};
use lorebay_core::StorageOrigin;
use lorebay_http::{DEFAULT_WRITE_REPLAY, ListenerKind, PageSizes, TargetNamespace};
use lorebay_storage::Settings as StorageSettings;
use lorebay_types::{Clock, Parts, now_millis};
use std::future::pending;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode, header};
use chrono::{DateTime, Utc};
use lorebay_core::{
    ActorChannel, AgentDepartureInput, AgentMembershipEffect, AllowAll, Allowance,
    ApproveRequestOutcome, CallContext, CallOperation, CallTarget, Caller, CallerPolicy,
    ChangeConsumer, CreatedAgentSpace, DecidedRequest, Event, HeldJoin, HostRequestKind,
    KindDecision, KindDecisionAsk, KindOperation, KnowledgeTarget, NewKnowledgeEntry, NewSpace,
    PageOptions, PersonDetails, PersonRequestContent, PersonRequestSource, RequestApproval,
    RequestForm, RequestKinds, RouteAsk, SpaceAccessError, SpaceChanges, SpaceHoldInput,
    SpaceHoldScope, SpaceJoinPrompt, SpaceRole, SpaceVisibility, TenantKind, TextSettings,
    VersionedKnowledgeTarget, WaitingRequestFilters, Write, WriteOperation, WriteScope, add_person,
    agent_work_reason, approve_request_in_namespace, change_person, change_space,
    create_knowledge_entry, create_space_as_owner, end_agent_work, get_space_join_prompt,
    join_space_in, list_waiting_requests, read_space, rotate_space_join_code, rule_knowledge,
    submit_person_request,
};
use lorebay_jobs::{JobRunner, jobs};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::Problem;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, TestDatabase, agent_sign_in, aligned_now,
    assert_agent_ended_detail, auth_json, auth_request, auth_request_with_headers,
    authorize_registered_client, change_space_member_role, cli_sign_in, create_browser_session,
    hold_row, join_agent_setup, messages, past_org_id, preview_person_removal,
    register_and_authorize, register_and_authorize_with, remove_person_confirmed, resolve_agent,
    response_json, token, token_sid, until, verbatim, wait_for_database_lock_waiters,
    wait_for_events, with_database,
};
use super::tokens::{exchange_code_response, register_named_client, run_cleanup, token_caller};

#[tokio::test]
async fn first_join_requires_name_and_reuses_identity_across_case() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let bearer = token(&tool)?;
        let start = start_query(&auth, bearer, "", StatusCode::OK).await?;
        assert!(
            start["next_step"]
                .as_str()
                .unwrap_or_default()
                .contains("join prompt")
        );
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
async fn first_join_refuses_name_that_looks_like_org_person() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "nina"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let bearer = token(&tool)?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let expected = StatusCode::UNPROCESSABLE_ENTITY;
        for name in ["\u{039d} i n a", "\u{039d}INA"] {
            let refused = join(&auth, bearer, target, name, expected).await?;
            assert_eq!(refused["code"], "validation.failed");
        }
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
async fn second_sign_in_consent_reports_both_supplied_tool_names() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let bearer = token(&browser)?;
        let prompt = team_prompt(&auth, &alice).await?;
        let earlier = "Lorebay Studio (editing)";
        let incoming = "Lorebay Studio (reviewing)";
        let mut sign_ins = Vec::new();
        for name in [earlier, incoming] {
            let client = register_named_client(&auth, name).await?;
            let code = authorize_registered_client(
                &auth,
                bearer,
                &client,
                &json!("Unverified tool"),
                OAUTH_REDIRECT,
            )
            .await?;
            sign_ins.push(
                response_json(
                    exchange_code_response(&auth, &client, &code).await?,
                    StatusCode::OK,
                )
                .await?,
            );
        }
        let [first, second] = sign_ins.as_slice() else {
            anyhow::bail!("expected two sign-ins");
        };
        join_agent_id(&auth, &prompt, first, "Alpha").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let pending = join(&auth, token(second)?, target, "Alpha", StatusCode::ACCEPTED).await?;
        let (_, _, details) = read_hand_off(&auth, bearer, &pending).await?;
        for (field, name) in [("sign_in", earlier), ("tool", incoming)] {
            assert_eq!(details[field]["name"], "Unverified tool");
            assert_eq!(details[field]["reported_name"], name);
        }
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
async fn second_agent_approval_refuses_name_that_became_confusable() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let pending = join_new_agent(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "\u{0415}ve",
            StatusCode::ACCEPTED,
        )
        .await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let (_, request, details) = read_hand_off(&auth, token(&browser)?, &pending).await?;
        let sponsor = token_caller(&auth, token(&alice)?, "org-a").await?;
        let renamed = PersonDetails::new("alice".into(), "Eve".into())?;
        auth.library
            .run_write(async |write| {
                change_person(write, &sponsor.tenant_id, &sponsor.person_id, renamed).await
            })
            .await?;

        let approval = json!({
            "request": request, "decision": "connect", "name": details["name"], "posts": false,
        });
        let refusal = auth_json(
            &auth,
            (Method::POST, "/namespaces/org-a/sign-ins"),
            approval,
            Some(token(&browser)?),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(refusal["code"], "validation.failed");
        Ok(())
    })
    .await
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
                    .sentence(verbatim("Admins may not run sponsored controls."))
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
                    .sentence(verbatim("Only admins may create spaces."))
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

#[tokio::test]
async fn continue_link_in_wrong_account_returns_wrong_account() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "eve"]).await?;
        let alice = create_browser_session(&auth, "alice").await?;
        let eve = create_browser_session(&auth, "eve").await?;
        let (alice_tok, eve_tok) = (token(&alice)?, token(&eve)?);
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, alice_tok, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let waiting = join_new_agent(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Beta",
            StatusCode::ACCEPTED,
        )
        .await?;
        let (tok, _, _) = read_hand_off(&auth, alice_tok, &waiting).await?;
        let path = format!("/me/sign-in-requests/{tok}");
        let alice_slug = harness.personal_tenant("alice").await?.slug;
        let alice_post = format!("/namespaces/{alice_slug}/sign-ins");
        let decision = json!({"request": tok, "decision": "connect"});
        let get = || (Method::GET, path.as_str());
        let post = (Method::POST, "/namespaces/org-a/sign-ins");
        let reqs = [
            (get(), Value::Null),
            (post, decision.clone()),
            ((Method::POST, alice_post.as_str()), decision),
        ];
        auth_json(&auth, get(), Value::Null, Some(alice_tok), StatusCode::OK).await?;
        for (req, body) in reqs {
            let err = auth_json(&auth, req, body, Some(eve_tok), StatusCode::FORBIDDEN).await?;
            assert_eq!(err["code"], "sign_in.wrong_account");
            assert!(err["detail"].as_str().context("detail")?.contains("eve"));
        }
        confirm(&auth, alice_tok, &waiting, "connect").await?;
        let used = auth_json(
            &auth,
            get(),
            Value::Null,
            Some(alice_tok),
            StatusCode::CONFLICT,
        )
        .await?;
        assert_eq!(used["code"], "sign_in.already_used");
        let err = auth_json(
            &auth,
            get(),
            Value::Null,
            Some(eve_tok),
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(err["code"], "sign_in.wrong_account");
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
    remove_person_confirmed(
        &accounts,
        &format!("/namespaces/org-a/people/{}", sponsor),
        actor,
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
async fn removed_sponsor_cannot_join_or_confirm_before_host_check() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, alice, _, tool) = nonmember_sponsor(db).await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let agent = join_agent_id(&auth, &prompt, &tool, "Alpha").await?;
        let browser = create_browser_session(&auth, "eve").await?;
        let (_, request) =
            pending_hand_off(&auth, &browser, &tool, &prompt, "Another agent").await?;
        super::helpers::remove_space_member_confirmed(
            &auth.library,
            &owner,
            &prompt.space.id,
            "eve",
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
        assert!(detail.contains("about adding eve back."));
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
        super::helpers::leave_space_confirmed(&auth.library, &sponsor, space).await?;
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
        super::helpers::archive_space_confirmed(&auth.library, &owner, space).await?;
        let shut = start(&auth, token(&tool)?, "").await?;
        let shut = shut["notice"].as_str().context("departure notice")?;
        assert!(shut.starts_with("eve is back in Team."), "{shut}");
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
        let session_token = token(&session)?;
        let confirmation = preview_person_removal(
            &auth,
            &format!("/namespaces/org-a/people/{eve}"),
            session_token,
        )
        .await?;
        let removed = auth_request_with_headers(
            &auth,
            (Method::DELETE, &format!("/namespaces/org-a/people/{eve}")),
            json!({"confirm": true, "confirmation": confirmation}),
            Some(session_token),
            &[("idempotency-key", &Uuid::now_v7().to_string())],
        )
        .await?;
        response_json(removed, StatusCode::OK).await?;
        let path = "/namespaces/org-a/session-start";
        let bearer = Some(token(&tool)?);
        let refused = auth_request(&auth, Method::GET, path, Value::Null, bearer).await?;
        let refused = response_json(refused, StatusCode::UNAUTHORIZED).await?;
        let detail = refused["detail"].as_str().context("ended sign-in")?;
        assert!(detail.ends_with("An Owner or Admin of the organization can invite eve back."));

        let details = PersonDetails::new("eve".into(), "eve".into())?;
        auth.library
            .run_write(async |write| {
                add_person(write, org, TenantKind::Org, eve, details.clone()).await
            })
            .await?;
        let refused = auth_request(&auth, Method::GET, path, Value::Null, bearer).await?;
        let refused = response_json(refused, StatusCode::UNAUTHORIZED).await?;
        let detail = refused["detail"].as_str().context("ended sign-in")?;
        assert!(detail.starts_with("eve is back in "), "{detail}");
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
    ) -> BoxFuture<'a, Result<Option<Uuid>>> {
        let id = Uuid::parse_str(&self.0);
        async move { id.map(Some).map_err(anyhow::Error::from) }.boxed()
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
async fn consent_link_expires_and_rejoin_issues_new_link() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let other = connection(&auth, token(&alice)?, "Workbench").await?;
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
        auth_json(
            &auth,
            (
                Method::GET,
                &format!("/namespaces/org-a/links/{prior_token}"),
            ),
            Value::Null,
            Some(token(&browser)?),
            StatusCode::NOT_FOUND,
        )
        .await?;
        let rejoined = join(
            &auth,
            token(&other)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        let base = auth.bases.web.as_str().trim_end_matches('/');
        assert_ne!(rejoined["short_link"], format!("{base}/c/{prior_token}"));
        confirm(&auth, token(&browser)?, &rejoined, "connect").await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rotated_join_code_refuses_stale_code_and_accepts_new_code() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        let first_id = seed_joined_agent(&auth, &prompt, &tool, "Alpha").await?;
        let rotated = rotate_space_join_code(&auth.library, &owner, "team").await?;
        let rename = join_body(
            &auth,
            token(&tool)?,
            &prompt.space.id,
            json!({"name": "Rotated rename", "code": prompt.join_code, "rename_of": first_id}),
            StatusCode::CONFLICT,
        )
        .await?;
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
        assert_eq!(repeat["agent"]["id"], first_id);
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

struct RemovedRenameCase {
    auth: AuthState,
    owner: Caller,
    prompt: SpaceJoinPrompt,
    tool: Value,
    id: String,
    caller: AgentCaller,
    input: JoinSpaceInput,
}

async fn setup_removed_rename_case(db: &TestDatabase) -> Result<RemovedRenameCase> {
    let (_, auth, _) = agent_org(db, &["alice"]).await?;
    let alice = cli_sign_in(&auth, "alice").await?;
    let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
    let prompt = team_prompt(&auth, &alice).await?;
    let tool = connection(&auth, token(&alice)?, "Rename tool").await?;
    let id = seed_joined_agent(&auth, &prompt, &tool, "Rename racer").await?;
    let caller = agent_caller(&auth, token(&tool)?).await?;
    let input = JoinSpaceInput {
        name: Some("Removed rename".into()),
        join_code: Some(prompt.join_code.clone()),
        target_space: Some(prompt.space.id.clone()),
        rename_of: Some(id.clone()),
        new_agent: false,
        session: None,
    };
    Ok(RemovedRenameCase {
        auth,
        owner,
        prompt,
        tool,
        id,
        caller,
        input,
    })
}

async fn assert_removed_rename_refused(
    case: &RemovedRenameCase,
    result: Result<lorebay_auth::NamedJoin, NamedAgentError>,
) -> Result<()> {
    let problem = Problem::from(result.err().context("removed agent must not rename")?);
    assert_eq!(problem.code.code, "validation.failed");
    assert_eq!(problem.errors.len(), 1);
    assert_eq!(
        (&*problem.errors[0].field, &*problem.errors[0].code),
        ("code", "invalid")
    );
    let page = PageOptions::new(None, None, PageSizes::default())?;
    let roster = lorebay_core::list_space_members(
        &case.auth.library,
        &case.owner,
        &case.prompt.space.id,
        page,
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await?;
    assert!(
        roster
            .items
            .iter()
            .flat_map(|r| &r.agents)
            .all(|r| r.agent.id != case.id)
    );
    let agent = start(
        &case.auth,
        token(&case.tool)?,
        &format!("/agents/{}", case.id),
    )
    .await?;
    assert_eq!(agent["agent"]["name"], "Rename racer");
    Ok(())
}

#[tokio::test]
async fn rename_refuses_agent_removed_from_space() -> Result<()> {
    with_database(async |db| {
        let case = setup_removed_rename_case(db).await?;
        lorebay_core::remove_agent(
            &case.auth.library,
            &case.owner,
            &case.prompt.space.id,
            &case.id,
            true,
        )
        .await?;
        let result =
            lorebay_auth::join_space(&case.auth, &case.caller, case.input.clone(), None).await;
        assert_removed_rename_refused(&case, result).await
    })
    .await
}

#[tokio::test]
async fn rename_refuses_when_membership_removed_concurrently() -> Result<()> {
    with_database(async |db| {
        let Some(observer) = &db.observer else {
            return Ok(());
        };
        let case = setup_removed_rename_case(db).await?;
        let (space, lib) = (&case.prompt.space.id, &case.auth.library);
        let q = Query::select()
            .column(Alias::new("id"))
            .from(Alias::new("member"))
            .and_where(Expr::col(Alias::new("space_id")).eq(Uuid::parse_str(space)?))
            .and_where(Expr::col(Alias::new("agent_id")).eq(Uuid::parse_str(&case.id)?))
            .to_owned();
        let member = observer
            .query_one(&q)
            .await?
            .context("member")?
            .try_get("", "id")?;
        let held = hold_row(observer, "member", ("id", member), LockType::NoKeyUpdate).await?;
        let (auth, caller, input) = (case.auth.clone(), case.caller.clone(), case.input.clone());
        let worker =
            tokio::spawn(
                async move { lorebay_auth::join_space(&auth, &caller, input, None).await },
            );
        wait_for_database_lock_waiters(case.auth.database.connection(), 1, |q| {
            q[0].contains("member") && q[0].contains("FOR NO KEY UPDATE")
        })
        .await?;
        let reason = agent_work_reason("alice", None, TextSettings::default().reason);
        let departure = AgentDepartureInput {
            agent_id: case.id.clone(),
            space_id: Some(space.clone()),
            cause: "agent_removed".into(),
            reason,
            actor_id: Some(case.owner.person_id.clone()),
            now: now_millis()?,
            membership: AgentMembershipEffect::Remove,
        };
        let outcome = lib
            .run_write_in_transaction(&held, async |w| {
                w.begin_operation(
                    &case.owner,
                    WriteOperation::RemoveAgent,
                    CallTarget::Space(space),
                )
                .await??;
                end_agent_work(w, &case.owner.tenant_id, &departure).await?;
                w.record(
                    WriteOperation::RemoveAgent,
                    &case.owner.tenant_id,
                    Vec::new(),
                );
                Ok::<_, anyhow::Error>(())
            })
            .await?;
        lib.finish_write(held, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        assert_removed_rename_refused(&case, worker.await?).await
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
                Self::PersonJoin => {
                    !call.caller.is_agent()
                        && call.operation == CallOperation::Write(WriteOperation::JoinSpace)
                }
                Self::CreateSpace => false,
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
    CreateSpace,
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
        _transaction: &'a sea_orm::DatabaseTransaction,
        ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            if matches!(self, Self::CreateSpace) && ask.caller.is_some_and(Caller::is_agent) {
                return Ok(Allowance::Refused(
                    lorebay_core::Refusal::builder()
                        .kind(lorebay_core::RefusalKind::Limit)
                        .code("test.join_limit")
                        .sentence(verbatim("Ask your person about the space limit."))
                        .build(),
                ));
            }
            Ok(join_limit_answer(matches!(self, Self::CreateSpace)))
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
        let limited = WriteOperation::JoinSpace;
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

struct HarborSpace {
    harness: AuthHarness,
    auth: AuthState,
    parts: Parts,
    alice_token: String,
    owner: Caller,
    prompt: SpaceJoinPrompt,
}

async fn setup_harbor_space(
    db: &TestDatabase,
    pause: Option<Arc<WriteEventPause>>,
) -> Result<HarborSpace> {
    let mut harness = AuthHarness::new(db).await?;
    if let Some(pause) = pause {
        harness
            .configure(
                harness.state.config.clone(),
                harness.store.clone(),
                vec![pause],
            )
            .await?;
    }
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let person = cli_sign_in(&auth, "alice").await?;
    let alice_token = token(&person)?.to_owned();
    let owner = token_caller(&auth, &alice_token, "org-a").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
    Ok(HarborSpace {
        harness,
        auth,
        parts,
        alice_token,
        owner,
        prompt,
    })
}

async fn join_harbor_agent(
    space: &HarborSpace,
    at: SystemTime,
) -> Result<(
    AgentCaller,
    Caller,
    JoinSpaceInput,
    lorebay_http::KeyedWrite,
)> {
    let first_connection = connection(&space.auth, &space.alice_token, "Workbench").await?;
    let connected = agent_caller(&space.auth, token(&first_connection)?).await?;
    let input = JoinSpaceInput::builder()
        .name("Harbor")
        .join_code(space.prompt.join_code.clone())
        .target_space(Some(space.prompt.space.id.clone()))
        .build();
    let join_key = test_join_key(&connected, &input, at)?;
    let joined = lorebay_auth::join_space(
        &space.auth,
        &connected,
        input.clone(),
        Some(join_key.clone()),
    )
    .await?;
    let agent_id = joined.agent.context("named agent")?.id;
    let caller = lorebay_auth::caller_resolver(&space.parts, lorebay_auth::WEB_API_SURFACE)?
        .select_agent(
            &VerifiedCaller::Agent(connected.clone()).library_caller(),
            Some(&agent_id),
            None,
        )
        .await?;
    Ok((connected, caller, input, join_key))
}

async fn create_harbor_task(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    title: &str,
) -> Result<String> {
    let task = library
        .run_write(async |write| {
            let title =
                lorebay_core::TaskTitle::try_from(title.to_owned()).map_err(anyhow::Error::from)?;
            lorebay_core::create_task(write, caller, "team", title).await
        })
        .await?;
    Ok(task.task_id.expose().to_owned())
}

async fn add_harbor_checkpoint(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    task_id: &str,
    headline: &str,
) -> Result<(), lorebay_core::TaskError> {
    library
        .run_write(async |write| {
            let target = lorebay_core::TaskTarget::builder()
                .path_space(Some("team"))
                .task_id(task_id)
                .build();
            let checkpoint = lorebay_core::NewCheckpoint {
                used: Vec::new(),
                spend: None,
                headline: headline
                    .to_owned()
                    .try_into()
                    .map_err(anyhow::Error::from)?,
                body: None,
                steps: None,
                result: None,
            };
            lorebay_core::add_checkpoint(write, caller, target, checkpoint).await
        })
        .await
        .map(|_| ())
}

fn harbor_file_streams(
    harness: &AuthHarness,
    auth: &AuthState,
    parts: &Parts,
) -> Result<lorebay_core::FileStreams> {
    let key_provider = parts
        .get::<Arc<dyn lorebay_storage::KeyProvider>>()
        .context("key provider")?;
    let scope_keys = lorebay_storage::ScopeKeys::new(
        auth.database.clone(),
        key_provider,
        harness.clock.clone(),
        &StorageSettings::default(),
    );
    Ok(lorebay_core::FileStreams::new(
        harness.blobs.clone(),
        scope_keys,
        lorebay_storage::Root::new("lorebay")?,
    ))
}

async fn start_harbor_upload(
    library: &lorebay_core::LibraryState,
    streams: &lorebay_core::FileStreams,
    caller: &Caller,
    task_id: &str,
    name: &str,
) -> Result<lorebay_core::AgentFileStore, lorebay_core::AgentFileError> {
    let upload = lorebay_core::NewAgentFileStore::builder()
        .size(4_u64)
        .file(
            lorebay_core::NewAgentFile::builder()
                .file_name(
                    lorebay_core::AgentFileName::try_from(name.to_owned())
                        .map_err(anyhow::Error::from)?,
                )
                .summary(
                    lorebay_core::AgentFileSummary::try_from("Proof".to_owned())
                        .map_err(anyhow::Error::from)?,
                )
                .build(),
        )
        .build();
    let target = lorebay_core::TaskTarget::builder()
        .path_space(Some("team"))
        .task_id(task_id)
        .build();
    library
        .run_write(async |w| {
            lorebay_core::start_agent_file_store(w, streams, caller, target, upload).await
        })
        .await
}

#[tokio::test]
async fn named_agent_write_limit_blocks_over_budget_and_resets_next_minute() -> Result<()> {
    with_database(async |db| {
        let space = setup_harbor_space(db, None).await?;
        let t0 = aligned_now()?;
        space.harness.clock.set(t0);
        let (connected, caller, input, join_key) = join_harbor_agent(&space, t0).await?;
        let (harness, auth) = (&space.harness, &space.auth);
        let org = caller.tenant_id.parse()?;
        let new_space = NewSpace::new("Agent space".into(), None)?;
        let key =
            lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
                .context("UUIDv7")?;
        let route = lorebay_http::RouteCall::builder()
            .method("tools/call")
            .route("create_space")
            .tenant_id(Some(org))
            .build();
        let create_key = lorebay_auth::create_space_key(
            &caller,
            &json!({"name": "Agent space"}),
            key,
            route,
            t0,
        )?;
        let (created, _) = lorebay_auth::create_space_for_agent(
            auth,
            &caller,
            new_space.clone(),
            Some(create_key.clone()),
        )
        .await?;
        let task_id = create_harbor_task(&auth.library, &caller, "Limited task").await?;
        for _ in 0..57 {
            add_harbor_checkpoint(&auth.library, &caller, &task_id, "Progress").await?;
        }
        harness.clock.set(t0 + Duration::from_secs(59));
        let blocked = add_harbor_checkpoint(&auth.library, &caller, &task_id, "Blocked")
            .await
            .unwrap_err();
        assert_eq!(blocked.code(), "agent.too_many_writes");
        let replayed = lorebay_auth::join_space(auth, &connected, input, Some(join_key)).await?;
        assert_eq!(
            replayed.agent.context("replayed agent")?.id,
            caller.agent()?
        );
        let (replayed_space, _) =
            lorebay_auth::create_space_for_agent(auth, &caller, new_space, Some(create_key))
                .await?;
        assert_eq!(replayed_space.space.id, created.space.id);
        harness.clock.set(t0 + Duration::from_secs(60));
        add_harbor_checkpoint(&auth.library, &caller, &task_id, "Reset").await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn named_agent_write_limit_releases_debit_on_rollback_and_cancel() -> Result<()> {
    with_database(async |db| {
        let pause = Arc::new(WriteEventPause::default());
        let space = setup_harbor_space(db, Some(pause.clone())).await?;
        let t0 = aligned_now()?;
        space.harness.clock.set(t0);
        let (_, caller, _, _) = join_harbor_agent(&space, t0).await?;
        let auth = &space.auth;
        let task_id = create_harbor_task(&auth.library, &caller, "Limited task").await?;
        // A missing task refuses after the common write entry, so its debit must roll back.
        let missing = add_harbor_checkpoint(&auth.library, &caller, "T-999999", "Missing")
            .await
            .unwrap_err();
        assert_eq!(missing.code(), "task.not_found");
        cancel_agent_writes(&auth.library, &caller, &pause).await?;
        let transaction = auth.database.begin_write().await?;
        let abandoned = auth
            .library
            .run_write_in_transaction(&transaction, async |write| {
                let title = lorebay_core::TaskTitle::try_from("Rolled back task".to_owned())
                    .map_err(anyhow::Error::from)?;
                lorebay_core::create_task(write, &caller, "team", title).await
            })
            .await?;
        transaction.rollback().await?;
        drop(abandoned);
        for _ in 0..58 {
            add_harbor_checkpoint(&auth.library, &caller, &task_id, "Progress").await?;
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn agent_file_upload_completes_at_write_limit() -> Result<()> {
    with_database(async |db| {
        let space = setup_harbor_space(db, None).await?;
        let t0 = aligned_now()?;
        space.harness.clock.set(t0);
        let (_, caller, _, _) = join_harbor_agent(&space, t0).await?;
        let auth = &space.auth;
        let task_id = create_harbor_task(&auth.library, &caller, "Upload task").await?;
        let streams = harbor_file_streams(&space.harness, auth, &space.parts)?;
        for _ in 0..57 {
            add_harbor_checkpoint(&auth.library, &caller, &task_id, "Progress").await?;
        }
        let file =
            start_harbor_upload(&auth.library, &streams, &caller, &task_id, "proof.txt").await?;
        let part = lorebay_core::StorePart::builder()
            .at(lorebay_core::FileAt::builder()
                .space("team")
                .file(file.key.as_str())
                .build())
            .store(file.id.as_str())
            .offset(0_u64)
            .build();
        lorebay_core::put_agent_file_part(
            &auth.library,
            &streams,
            &caller,
            part,
            Box::pin(stream::once(async { Ok(b"data".to_vec().into()) })),
        )
        .await?;
        let report = lorebay_core::StoreReport::builder()
            .at(None)
            .store(file.id.as_str())
            .sent(4_u64)
            .build();
        lorebay_core::report_agent_file(&auth.library, &streams, &caller, report).await?;
        let files = lorebay_core::read_task_by_id(&auth.library, &caller, &task_id, None)
            .await?
            .files;
        assert_eq!(files.len(), 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn refused_agent_file_upload_at_write_limit_keeps_next_file_key() -> Result<()> {
    with_database(async |db| {
        let space = setup_harbor_space(db, None).await?;
        let t0 = aligned_now()?;
        space.harness.clock.set(t0);
        let (_, caller, _, _) = join_harbor_agent(&space, t0).await?;
        let (harness, auth) = (&space.harness, &space.auth);
        let task_id = create_harbor_task(&auth.library, &caller, "Upload task").await?;
        let streams = harbor_file_streams(harness, auth, &space.parts)?;
        for _ in 0..58 {
            add_harbor_checkpoint(&auth.library, &caller, &task_id, "Progress").await?;
        }
        harness.clock.set(t0 + Duration::from_secs(59));
        let blocked =
            start_harbor_upload(&auth.library, &streams, &caller, &task_id, "blocked.txt")
                .await
                .unwrap_err();
        assert_eq!(blocked.code(), "agent.too_many_writes");
        let files = lorebay_core::read_task_by_id(&auth.library, &caller, &task_id, None)
            .await?
            .files;
        assert!(files.is_empty());
        harness.clock.set(t0 + Duration::from_secs(60));
        let next =
            start_harbor_upload(&auth.library, &streams, &caller, &task_id, "next.txt").await?;
        assert_eq!(
            next.key, "F-1",
            "refused uploads create no store or file key"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn deliver_session_skips_repeat_write_and_delete_org_clears_delivery_rows() -> Result<()> {
    with_database(async |db| {
        let space = setup_harbor_space(db, None).await?;
        let t0 = aligned_now()?;
        space.harness.clock.set(t0);
        let (_, caller, _, _) = join_harbor_agent(&space, t0).await?;
        let (harness, auth, owner) = (&space.harness, &space.auth, &space.owner);
        let task_id = create_harbor_task(&auth.library, &caller, "Delivery task").await?;
        for _ in 0..58 {
            add_harbor_checkpoint(&auth.library, &caller, &task_id, "Progress").await?;
        }
        let org = caller.tenant_id.parse()?;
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
        assert_eq!(
            count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
            2
        );
        lorebay_auth::delete_org_tenant(auth, None, &org.to_string()).await?;
        assert_eq!(
            count_tenant_table_rows(&auth.database, "space_agent_delivery", org).await?,
            0
        );
        assert!(read_space(&auth.library, owner, "team").await.is_err());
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

        super::helpers::archive_space_confirmed(&auth.library, &owner, "team").await?;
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
        let owner = (caller.tenant_id.parse()?, caller.person_id.parse()?);
        let cancelled = library.run_write(async |write| {
            write
                .charge_agent_write(owner, caller.agent()?, "Harbor")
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
async fn session_start_names_archived_space() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let prompt = team_prompt(&auth, &person).await?;
        let tool = connection(&auth, token(&person)?, "Workbench").await?;
        let agent = join_agent_id(&auth, &prompt, &tool, "Alpha").await?;
        super::helpers::archive_space_confirmed(&auth.library, &owner, &prompt.space.id).await?;

        let caller = token_caller(&auth, token(&tool)?, "org-a").await?;
        let start =
            lorebay_auth::get_session_start(&auth, &caller, Some(&agent), None, None).await?;
        assert_eq!(
            start["notice"],
            "Team is archived and only an Owner can restore it."
        );
        let next_step = start["next_step"].as_str().context("next step")?;
        assert!(next_step.contains("join prompt"), "{start}");
        let raw = agent_caller(&auth, token(&tool)?).await?;
        let rejoin = lorebay_auth::join_org(
            &auth,
            &raw,
            JoinOrgInput::builder().name(Some("Alpha".into())).build(),
            None,
        )
        .await?;
        assert_eq!(rejoin.next_step.as_deref(), Some(next_step));
        assert_eq!(rejoin.notice.as_deref(), start["notice"].as_str());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_hides_a_private_rename_when_a_pending_return_is_archived() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let team = NewSpace::new("Team".into(), None)?.with_visibility(SpaceVisibility::Private);
        let team = create_space_as_owner(&auth.library, &owner, team).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, &team.id).await?;
        let tool = connection(&auth, token(&person)?, "Workbench").await?;
        let agent = join_agent_id(&auth, &prompt, &tool, "Alpha").await?;
        let bearer = token(&tool)?;
        lorebay_core::remove_agent(&auth.library, &owner, &team.id, &agent, true).await?;
        let changes = SpaceChanges::new(Some("New plans".into()), None, None, Some(true), None)?;
        auth.library
            .run_write(async |write| change_space(write, &owner, &team.id, changes).await)
            .await?;
        let target = (team.id.as_str(), prompt.join_code.as_str());
        join(&auth, bearer, target, "Alpha", StatusCode::ACCEPTED).await?;
        super::helpers::archive_space_confirmed(&auth.library, &owner, &team.id).await?;

        let bare = start_query(&auth, bearer, "", StatusCode::OK).await?;
        assert_eq!(
            bare["notice"],
            "The space is archived. Ask an Owner to restore it in the space's Settings."
        );
        let query = format!("?space={}", team.id);
        let targeted = start_query(&auth, bearer, &query, StatusCode::CONFLICT).await?;
        let replay = join(&auth, bearer, target, "Alpha", StatusCode::CONFLICT).await?;
        for refusal in [targeted, replay] {
            assert_eq!(refusal["code"], "space.archived");
            assert!(!refusal.to_string().contains("New plans"), "{refusal}");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_after_space_restore_tells_why_agent_was_disconnected() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let team = NewSpace::new("Team".into(), None)?.with_visibility(SpaceVisibility::Private);
        create_space_as_owner(&auth.library, &owner, team).await?;
        let (agent, tool) = join_then_restore_team(&auth, &owner, token(&person)?).await?;
        let changes = SpaceChanges::new(Some("New plans".into()), None, None, None, None)?;
        auth.library
            .run_write(async |write| change_space(write, &owner, "team", changes).await)
            .await?;

        let caller = token_caller(&auth, token(&tool)?, "org-a").await?;
        let start =
            lorebay_auth::get_session_start(&auth, &caller, Some(&agent), None, None).await?;

        let notice = start["notice"].as_str().context("departure notice")?;
        assert!(notice.contains("Team"), "{notice}");
        assert!(!notice.contains("New plans"), "{notice}");
        let next_step = start["next_step"].as_str().unwrap_or("create_space");
        assert!(!next_step.contains("create_space"), "{start}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_after_space_restore_gives_no_notice_when_sponsor_was_removed() -> Result<()>
{
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let team = NewSpace::new("Team".into(), None)?.with_visibility(SpaceVisibility::Private);
        create_space_as_owner(&auth.library, &owner, team).await?;
        let role = SpaceRole::Contributor;
        lorebay_core::add_space_member(&auth.library, &owner, "team", "bob", role).await?;
        let (agent, tool) = join_then_restore_team(&auth, &owner, token(&bob)?).await?;
        super::helpers::remove_space_member_confirmed(&auth.library, &owner, "team", "bob").await?;

        let caller = token_caller(&auth, token(&tool)?, "org-a").await?;
        let start =
            lorebay_auth::get_session_start(&auth, &caller, Some(&agent), None, None).await?;

        assert_eq!(start["notice"], Value::Null, "{start}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_after_space_restore_gives_no_notice_when_space_is_held() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let team = NewSpace::new("Team".into(), None)?;
        let team = create_space_as_owner(&auth.library, &owner, team).await?;
        let (agent, tool) = join_then_restore_team(&auth, &owner, token(&person)?).await?;
        let hold = SpaceHoldInput::builder()
            .reason("review_required")
            .sentence(message!(messages, "review-required"))
            .build();
        let scope = SpaceHoldScope::Space(team.id.parse()?);
        lorebay_core::change_space_hold(&auth.library, &owner.tenant_id, scope, Some(hold)).await?;

        let caller = token_caller(&auth, token(&tool)?, "org-a").await?;
        let start =
            lorebay_auth::get_session_start(&auth, &caller, Some(&agent), None, None).await?;

        assert_eq!(start["notice"], Value::Null, "{start}");
        Ok(())
    })
    .await
}

/// Joins the sponsor's agent to Team, then archives and restores the space.
async fn join_then_restore_team(
    auth: &AuthState,
    owner: &Caller,
    sponsor: &str,
) -> Result<(String, Value)> {
    let prompt = get_space_join_prompt(&auth.library, owner, "team").await?;
    let tool = connection(auth, sponsor, "Team tool").await?;
    let agent = join_agent_id(auth, &prompt, &tool, "Alpha").await?;
    super::helpers::archive_space_confirmed(&auth.library, owner, "team").await?;
    lorebay_core::restore_space(&auth.library, owner, "team").await?;
    Ok((agent, tool))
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
    assert_eq!(multi["language"], "en");
    assert_eq!(
        multi["text"],
        "Harbor works in Annual plans and Ops; ask alice which one this session is for.\n\nWrite your questions, results and Knowledge for alice in English (en), unless the space or alice says otherwise."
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

#[tokio::test]
async fn session_start_check_checks_joined_and_unjoined_spaces() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let team = team_prompt(&auth, &alice).await?;
        let unjoined = create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Unjoined".into(), None)?,
        )
        .await?;
        let conn = connection(&auth, token(&alice)?, "Workbench").await?;
        seed_joined_agent(&auth, &team, &conn, "Harbor").await?;
        let _ = harness;

        let checked = start_query(
            &auth,
            token(&conn)?,
            "?check=true&space=team",
            StatusCode::OK,
        )
        .await?;
        assert_eq!(checked["space"]["id"], team.space.id);
        let refused = start_query(
            &auth,
            token(&conn)?,
            &format!("?check=true&space={}", unjoined.id),
            StatusCode::NOT_FOUND,
        )
        .await?;
        assert_eq!(refused["code"], "not_found.generic");
        Ok(())
    })
    .await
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
                    used: Vec::new(),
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

fn assert_admission_metadata(
    event: &Event,
    (tool, kind, vendor): (&str, &str, &str),
    sponsor: &str,
) {
    assert_eq!(event.metadata["tool_code"], tool, "{event:?}");
    assert_eq!(event.metadata["tool_kind"], kind, "{event:?}");
    assert_eq!(event.metadata["vendor_code"], vendor, "{event:?}");
    assert_eq!(event.metadata["sponsor_id"], sponsor, "{event:?}");
}

#[tokio::test]
async fn join_org_and_space_events_carry_tool_vendor_and_sponsor() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let sponsor = token_caller(&auth, token(&bob)?, "org-a").await?;
        let tool = declared_connection(&auth, token(&bob)?, "Claude Code", "claude-code").await?;
        let raw = agent_caller(&auth, token(&tool)?).await?;
        let org_join = lorebay_auth::join_org(
            &auth,
            &raw,
            JoinOrgInput::builder().name(Some("Alpha".into())).build(),
            None,
        )
        .await?;
        let agent = Uuid::parse_str(org_join.agent.as_ref().context("agent")?.id.as_str())?;
        let space_id = Uuid::parse_str(&prompt.space.id)?;
        join(
            &auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::OK,
        )
        .await?;
        let org_events = wait_for_events(auth.database.connection(), 1, |e| {
            e.kind.as_str() == "agent.joined"
                && e.refs.record.as_ref().is_some_and(|r| r.id == agent)
        })
        .await?;
        assert_eq!(org_events[0].metadata["state"], "admitted");
        assert_admission_metadata(
            &org_events[0],
            ("claude-code", "coding_tool", "claude"),
            &sponsor.person_id,
        );
        let joined = wait_for_events(auth.database.connection(), 2, |e| {
            e.kind.as_str() == "member.joined" && e.refs.space_id == Some(space_id)
        })
        .await?;
        let agent_joined = joined
            .iter()
            .find(|e| e.refs.record.as_ref().is_some_and(|r| r.kind == "agent"))
            .context("agent member.joined")?;
        assert_admission_metadata(
            agent_joined,
            ("claude-code", "coding_tool", "claude"),
            &sponsor.person_id,
        );
        let person_joined = joined
            .iter()
            .find(|e| e.refs.record.as_ref().is_some_and(|r| r.kind == "person"))
            .context("sponsor member.joined")?;
        assert!(person_joined.metadata.get("tool_code").is_none());
        assert!(person_joined.metadata.get("sponsor_id").is_none());
        Ok(())
    })
    .await
}

async fn wait_for_agent_event(
    auth: &AuthState,
    kind: &str,
    agent_id: Uuid,
    state: Option<(&str, &str)>,
) -> Result<Event> {
    let events = wait_for_events(auth.database.connection(), 1, |e| {
        e.kind.as_str() == kind
            && e.refs.record.as_ref().is_some_and(|r| r.id == agent_id)
            && state.is_none_or(|(key, value)| {
                e.metadata
                    .get(key)
                    .is_some_and(|item| item == value || item["state"] == value)
            })
    })
    .await?;
    Ok(events[0].clone())
}

#[tokio::test]
async fn ok_agent_and_held_join_approval_carry_tool_vendor_and_sponsor() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let (alice, bob) = (
            cli_sign_in(&auth, "alice").await?,
            cli_sign_in(&auth, "bob").await?,
        );
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = team_requiring_lead(&auth, &owner).await?;
        auth.library = join_hold_state(&harness, &host.person_id, None, "Waits for bob.")?;
        let tool = declared_connection(&auth, token(&alice)?, "Claude", "claude-app").await?;
        let raw = agent_caller(&auth, token(&tool)?).await?;
        let input = JoinOrgInput::builder().name(Some("Alpha".into())).build();
        let held_org = lorebay_auth::join_org(&auth, &raw, input, None).await?;
        let alpha = held_org.agent.as_ref().context("alpha")?.id.clone();
        let org_req = agent_host_request(&auth.library, &host, &alpha).await?;
        approve_host_request(&auth.library, &host, &org_req).await?;
        let alpha_id = Uuid::parse_str(&alpha)?;
        let expected = ("claude-app", "chat_app", "claude");
        for state in ["pending", "admitted"] {
            let ev = wait_for_agent_event(&auth, "agent.joined", alpha_id, Some(("state", state)))
                .await?;
            assert_admission_metadata(&ev, expected, &owner.person_id);
        }
        let tool2 = declared_connection(&auth, token(&alice)?, "Claude", "claude-app").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let held_space = join(&auth, token(&tool2)?, target, "Beta", StatusCode::ACCEPTED).await?;
        let beta = held_space["agent"]["id"].as_str().context("beta")?;
        let beta_id = Uuid::parse_str(beta)?;
        let space_req = agent_host_request(&auth.library, &host, beta).await?;
        decide(&auth, "alice", beta, &prompt.space.id, "ok").await?;
        approve_host_request(&auth.library, &host, &space_req).await?;
        let ok_ev = wait_for_agent_event(&auth, "agent.ok_given", beta_id, None).await?;
        assert_admission_metadata(&ok_ev, expected, &owner.person_id);
        let changed =
            wait_for_agent_event(&auth, "member.changed", beta_id, Some(("after", "active")))
                .await?;
        assert_admission_metadata(&changed, expected, &owner.person_id);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn held_join_approval_prefers_live_tool_over_expired_sign_in() -> Result<()> {
    with_database(async |db| {
        let (harness, mut auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        let host = token_caller(&auth, token(&bob)?, "org-a").await?;
        let prompt = held_team(&harness, &mut auth, (&owner, &host)).await?;
        let first = declared_connection(&auth, token(&alice)?, "Claude", "claude-app").await?;
        let second =
            declared_connection(&auth, token(&alice)?, "Claude Code", "claude-code").await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let held = join(&auth, token(&first)?, target, "Alpha", StatusCode::ACCEPTED).await?;
        let alpha = held["agent"]["id"].as_str().context("alpha")?;
        let alpha_id = Uuid::parse_str(alpha)?;
        let link = join(
            &auth,
            token(&second)?,
            target,
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await?;
        confirm(&auth, token(&browser)?, &link, "connect").await?;
        let epoch: chrono::DateTime<chrono::FixedOffset> = "1970-01-01T00:00:00+00:00".parse()?;
        let tx = auth.database.begin_write().await?;
        tx.execute(
            Query::update()
                .table(Alias::new("agent_sign_in"))
                .value(Alias::new("refresh_expires_at"), epoch)
                .and_where(Expr::col(Alias::new("id")).eq(token_sid(&first)?)),
        )
        .await?;
        auth.database.commit_write(tx).await?;
        let space_req = agent_host_request(&auth.library, &host, alpha).await?;
        decide(&auth, "alice", alpha, &prompt.space.id, "ok").await?;
        approve_host_request(&auth.library, &host, &space_req).await?;
        let expected = ("claude-code", "coding_tool", "claude");
        let ok_ev = wait_for_agent_event(&auth, "agent.ok_given", alpha_id, None).await?;
        assert_admission_metadata(&ok_ev, expected, &owner.person_id);
        let changed =
            wait_for_agent_event(&auth, "member.changed", alpha_id, Some(("after", "active")))
                .await?;
        assert_admission_metadata(&changed, expected, &owner.person_id);
        Ok(())
    })
    .await
}
