use axum::extract::FromRequestParts;
use axum::http::Request;
use axum::response::Response;
use futures_util::{FutureExt, future::BoxFuture, stream};
use lorebay_auth::{
    AgentCaller, AuthState, JoinSpaceInput, NamedAgentError, OrgPersonChange, VerifiedCaller,
};
use lorebay_core::RemovalConfirmation;
use lorebay_core::StorageOrigin;
use lorebay_http::{ListenerKind, TargetNamespace};
use lorebay_types::Parts;
use std::future::pending;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode, header};
use chrono::{DateTime, Utc};
use lorebay_core::{
    AllowAll, Allowance, ApproveRequestOutcome, AskQuestion, CallContext, CallOperation,
    CallTarget, Caller, CallerPolicy, ChangeConsumer, DecidedRequest, Event, HeldJoin,
    HostRequestKind, IneligibleReason, KindDecision, KindDecisionAsk, KindOperation,
    KnowledgeTarget, NewKnowledgeEntry, NewSpace, OrgRole, PageOptions, PersonDetails,
    PersonRequestContent, PersonRequestSource, PersonalContextAccess, RequestApproval, RequestForm,
    RequestKinds, RouteAsk, SpaceJoinPrompt, SpaceMemberGroup, SpaceRole, SpaceRoleCapInput,
    SpaceVisibility, VersionedKnowledgeTarget, WaitingRequestFilters, Write, WriteOperation,
    approve_request_in_namespace, ask_question, change_person, change_space_role_cap,
    create_knowledge_entry, create_space_as_owner, get_space_join_prompt, join_space_in,
    list_agent_waiting_requests, list_knowledge_versions, list_space_members,
    list_waiting_requests, read_person_request_by_id, read_space, remove_person,
    rotate_space_join_code, rule_knowledge, submit_person_request,
};
use lorebay_jobs::{JobRunner, jobs};
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, LockType, Query, SimpleExpr};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, UNVERIFIED, aligned_now, assert_personal_access, auth_json,
    auth_request, auth_request_with_headers, cli_sign_in, create_browser_session, hold_row,
    past_org_id, register_and_authorize, register_and_authorize_with, response_json, token,
    token_sid, wait_for_database_lock_waiters, wait_for_events, with_database,
};
use super::tokens::{exchange_code_response, token_caller};

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one named identity, consent, rename and retained connection scenario"
)]
async fn named_agents_join_through_confirmed_connections_and_keep_history() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness
            .apply_org(org, "org-a", &["alice", "bob", "carol"])
            .await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first = connection(&auth, token(&person)?, "Workbench").await?;
        let zero = start(&auth, token(&first)?, "").await?;
        assert!(zero.get("agent").is_none());
        assert!(
            zero["next_step"]
                .as_str()
                .context("zero-agent next step")?
                .contains("join prompt")
        );
        assert!(
            !zero["next_step"]
                .as_str()
                .context("zero-agent instruction")?
                .contains("create a space")
        );
        let unnamed = join_body(
            &auth,
            token(&first)?,
            &prompt.space.id,
            json!({"code":prompt.join_code}),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await?;
        assert_eq!(unnamed["code"], "agent.not_named");
        let limited = harness.with_entitlements(&auth, Arc::new(JoinLimit(None)))?;
        let refused = join(
            &limited,
            token(&first)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::PAYMENT_REQUIRED,
        )
        .await?;
        assert_eq!(refused["code"], "test.join_limit");
        let joined = join(
            &auth,
            token(&first)?,
            (&prompt.space.id, &prompt.join_code),
            "Alpha",
            StatusCode::OK,
        )
        .await?;
        let join_events = wait_for_events(auth.database.connection(), 1, |event| {
            event.operation == "JoinSpace"
        })
        .await?;
        assert_eq!(
            join_events
                .iter()
                .map(|event| event.kind.as_str())
                .collect::<Vec<_>>(),
            ["member.joined"]
        );
        assert_eq!(join_events[0].metadata["member_state"], "active");
        assert_eq!(join_events[0].refs.space_id, Some(prompt.space.id.parse()?));
        assert_eq!(
            join_events[0]
                .refs
                .record
                .as_ref()
                .context("agent ref")?
                .id
                .to_string(),
            joined["agent"]["id"]
        );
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
        let again = join_body(
            &auth,
            token(&first)?,
            &prompt.space.id,
            json!({"code":prompt.join_code}),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(again["agent"]["id"], alpha);
        let second = connection(&auth, token(&person)?, "Workbench").await?;
        let confirmed_record = assert_collision_and_confirmation(
            &auth,
            (&person, &browser),
            (&second, &prompt),
            alpha,
            &harness,
        )
        .await?;
        let purge_caller = agent_caller(&auth, token(&second)?).await?;
        let receipt_start = lorebay_auth::get_session_start(
            &auth,
            &VerifiedCaller::Agent(purge_caller).library_caller(),
            Some(alpha),
            Some("s-purge"),
            Some(&prompt.space.id),
        )
        .await?;
        assert!(receipt_start.get("rules").is_some());
        assert_multiple_agents(
            &auth,
            (&person, &browser),
            (&first, &prompt),
            alpha,
            (&harness, &parts),
        )
        .await
        .context("multiple agents")?;
        let mut resolved = auth.clone();
        resolved.library = harness
            .state_with_policy_and_resolver(
                Arc::new(AllowAll),
                lorebay_auth::caller_resolver(&parts, lorebay_auth::WEB_API_SURFACE)?,
            )?
            .library;
        reconnect_shared_agent(&resolved, (&person, &browser), (&first, &prompt))
            .await
            .context("reconnect shared")?;
        let renamed_record =
            rename_preserves_work(&auth, (&harness, &second, &parts), &first, &prompt, alpha)
                .await?;
        assert_join_event_facts(&auth, org, alpha).await?;
        assert_eq!(
            [confirmed_record, renamed_record],
            [true, true],
            "additional connection and rename must each record their graph changes"
        );
        assert_connection_controls(&auth, &person, (&first, &second), alpha).await?;
        assert_nested_agent_db_order(&auth, (&person, &browser), &prompt).await?;
        shared_only_and_no_space(&auth, (&person, &browser), (&second, alpha), &prompt).await?;
        vendor_continuations(&auth, (&person, &browser), &prompt).await?;
        session_work_pages(&harness, &auth, &person, &parts).await?;
        assert_demoted_admin_sponsored_controls(
            &harness,
            (&auth, &parts, &prompt),
            (&person, &browser, &second),
        )
        .await?;
        let caller = agent_caller(&auth, token(&second)?).await?;
        if db.observer.is_some() {
            let policy = Arc::new(TaskReadPolicy::default());
            policy.hold_list_spaces.store(true, Ordering::SeqCst);
            let mut paused = auth.clone();
            paused.library = harness.state_with_policy(policy.clone())?.library;
            let entered = policy.entered_list_spaces.notified();
            tokio::pin!(entered);
            let lib_caller = VerifiedCaller::Agent(caller.clone()).library_caller();
            let id = alpha.to_owned();
            let task = tokio::spawn(async move {
                lorebay_auth::get_session_start(&paused, &lib_caller, Some(&id), None, None).await
            });
            timeout(Duration::from_secs(10), entered).await?;
            lorebay_auth::delete_org_tenant(&auth, None, &org.to_string()).await?;
            policy.resume_list_spaces.notify_one();
            let refused = timeout(Duration::from_secs(10), task)
                .await??
                .err()
                .context("deleted tenant session start")?;
            assert_generic_not_found(&lorebay_problem::Problem::from(refused));
        } else {
            lorebay_auth::delete_org_tenant(&auth, None, &org.to_string()).await?;
        }
        let refused = lorebay_auth::join_space(
            &auth,
            &caller,
            JoinSpaceInput {
                name: Some("Alpha renamed".into()),
                join_code: prompt.join_code,
                target_space: Some(prompt.space.id),
                rename_of: None,
                new_agent: false,
                session: None,
            },
            None,
        )
        .await
        .err()
        .context("deleted tenant join")?;
        let NamedAgentError::Membership(ref membership) = refused else {
            anyhow::bail!("expected Core membership refusal, got {refused:?}");
        };
        assert_generic_not_found(
            &membership
                .problem()
                .context("Core membership error must map deleted tenant to public problem")?,
        );
        let problem = lorebay_problem::Problem::from(refused);
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("not_found.generic", 404, 4)
        );
        assert_eq!(problem.detail, "It doesn't exist or you don't have access.");
        let refused =
            lorebay_core::list_spaces(&auth.library, &owner, PageOptions::new(None, None)?, None)
                .await
                .err()
                .context("deleted tenant read")?;
        let problem = lorebay_problem::Problem::from(lorebay_auth::NamedAgentError::from(refused));
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("not_found.generic", 404, 4)
        );
        assert_eq!(problem.detail, "It doesn't exist or you don't have access.");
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

async fn session_work_pages(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    person: &Value,
    parts: &Parts,
) -> Result<()> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let tool = connection(auth, token(person)?, "Session pages").await?;
    let mut spaces = Vec::new();
    for name in ["Page one", "Page two"] {
        let created =
            create_space_as_owner(&auth.library, &owner, NewSpace::new(name.into(), None)?).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, &created.id).await?;
        join(
            auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Page worker",
            StatusCode::OK,
        )
        .await?;
        spaces.push(created.id);
    }
    let caller = super::helpers::resolve_agent(parts, token(&tool)?)
        .await?
        .context("session work agent")?;
    let queries = Arc::new(AtomicUsize::new(0));
    let policy = Arc::new(TaskReadPolicy::default());
    let observed = harness.state_with_read_queries(auth, queries.clone(), policy)?;
    let mut counts = Vec::new();
    for round in 0..2 {
        assert_session_work_round(
            (auth, &observed),
            (&caller, token(&tool)?),
            &spaces,
            (&queries, &mut counts),
            round,
        )
        .await?;
    }
    assert!(counts[0] > 0, "read metric callback must observe SQL");
    assert_eq!(
        counts[0], counts[1],
        "session-start read queries must not grow with tasks: {counts:?}"
    );
    let starting = start(auth, token(&tool)?, "").await?;
    let space = starting["tasks"][0]["space"]["id"]
        .as_str()
        .context("removal space")?;
    let task = starting["tasks"][0]["task_id"]
        .as_str()
        .context("removal task")?;
    lorebay_core::remove_agent(&auth.library, &owner, space, caller.agent()?, true).await?;
    let single = lorebay_core::read_task_by_id(&auth.library, &caller, task, None)
        .await
        .err()
        .context("single membership refusal")?;
    assert_eq!(single.code(), "agent.disconnected");
    Ok(())
}

async fn assert_session_work_round(
    (auth, observed): (&lorebay_auth::AuthState, &lorebay_auth::AuthState),
    (caller, bearer): (&Caller, &str),
    spaces: &[String],
    (queries, counts): (&AtomicUsize, &mut Vec<usize>),
    round: usize,
) -> Result<()> {
    for space in spaces {
        for index in 0..=round {
            session_task_with_checkpoints(auth, caller, space, &format!("Work {round}-{index}"))
                .await?;
        }
    }
    queries.store(0, Ordering::SeqCst);
    let starting = start(observed, bearer, "").await?;
    counts.push(queries.load(Ordering::SeqCst));
    assert!(starting.get("work").is_none(), "{starting}");
    assert!(starting.get("next_cursor").is_none(), "{starting}");
    assert_eq!(starting["spaces"].as_array().context("spaces")?.len(), 2);
    assert!(starting.get("spaces_next_cursor").is_none());
    assert_eq!(starting["more"], json!({"tasks": 0}));
    let tasks = starting["tasks"].as_array().context("tasks")?;
    assert_eq!(tasks.len(), if round == 0 { 2 } else { 6 });
    let text = starting["text"].as_str().context("text")?;
    for row in tasks {
        assert_eq!(row["latest_checkpoint"]["headline"], "Checkpoint 1");
        assert!(
            text.contains(row["key"].as_str().context("task key")?),
            "missing task key in `{text}`"
        );
    }
    Ok(())
}

async fn session_task_with_checkpoints(
    auth: &lorebay_auth::AuthState,
    caller: &Caller,
    space: &str,
    title: &str,
) -> Result<()> {
    let task = auth
        .library
        .run_write(async |write| {
            lorebay_core::create_task(
                write,
                caller,
                space,
                lorebay_core::TaskTitle::try_from(title.to_owned()).map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await?;
    for checkpoint in 0..2 {
        auth.library
            .run_write(async |write| {
                lorebay_core::add_checkpoint(
                    write,
                    caller,
                    lorebay_core::TaskTarget::builder()
                        .path_space(None)
                        .task_id(task.task_id.expose().as_str())
                        .build(),
                    lorebay_core::NewCheckpoint {
                        headline: format!("Checkpoint {checkpoint}")
                            .try_into()
                            .map_err(anyhow::Error::from)?,
                        body: None,
                        steps: None,
                    },
                )
                .await
            })
            .await?;
    }
    Ok(())
}

async fn assert_join_event_facts(
    auth: &lorebay_auth::AuthState,
    tenant: uuid::Uuid,
    agent: &str,
) -> Result<()> {
    let joins = wait_for_events(auth.database.connection(), 4, |event| {
        event.operation == "JoinSpace"
    })
    .await?;
    assert_eq!(
        joins
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>(),
        [
            "member.joined",
            "member.joined",
            "member.joined",
            "agent.renamed"
        ]
    );
    for event in &joins[..3] {
        assert_eq!(event.metadata["member_state"], "active");
        assert!(event.refs.space_id.is_some());
        assert!(event.refs.record.is_some());
    }
    let renamed = joins.last().context("rename occurrence")?;
    assert_eq!(
        renamed
            .refs
            .record
            .as_ref()
            .context("rename agent")?
            .id
            .to_string(),
        agent
    );
    let facts = lorebay_core::moment_facts(
        auth.database.connection(),
        &lorebay_core::FactsReader::Audit { tenant_id: tenant },
        &[joins[0].id, renamed.id],
    )
    .await?;
    let agent = uuid::Uuid::parse_str(agent)?;
    assert_eq!(
        facts
            .get(&joins[0].id)
            .and_then(|names| names.get(&agent))
            .map(String::as_str),
        Some("Alpha")
    );
    assert_eq!(
        facts
            .get(&renamed.id)
            .and_then(|names| names.get(&agent))
            .map(String::as_str),
        Some("Alpha renamed")
    );
    Ok(())
}

async fn decline_event_flow(
    auth: &lorebay_auth::AuthState,
    unrestricted: &lorebay_core::LibraryState,
    owner: &Caller,
    token: &str,
    agent: &str,
) -> Result<()> {
    let (space, second) = setup_decline_audit_spaces(auth, owner, token).await?;
    let several = decline_as(
        auth,
        "alice",
        agent,
        json!({}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(several["code"], "validation.failed");
    assert_eq!(several["errors"][0]["field"], "space");
    let lead_request =
        lorebay_core::resolve_waiting_agent_join(&auth.library, owner, agent, Some(&space.id))
            .await?;
    let declined = decide(auth, "alice", agent, &space.id, "decline").await?;
    assert_eq!(declined["outcome"], "done");
    assert_eq!(declined["agent"]["id"], agent);
    let (declined_req, _) =
        read_person_request_by_id(&auth.library, owner, &lead_request.request).await?;
    let decl_res = declined_req
        .details
        .resolution
        .context("declined join resolution")?;
    assert_eq!(decl_res.decision, "decline_agent");
    assert_eq!(decl_res.outcome, "Declined");
    assert_eq!(
        serde_json::to_value(&decl_res.bound)?,
        json!({"agent": agent, "space": space.id})
    );
    let stale = decline_as(
        auth,
        "alice",
        agent,
        json!({"space":space.id}),
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(stale["code"], "agent.not_waiting");
    let unknown = decline_as(
        auth,
        "alice",
        "not-an-agent",
        json!({}),
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert_eq!(unknown["code"], "not_found.generic");
    let by_name = decline_as(auth, "alice", "Alpha", json!({}), StatusCode::OK).await?;
    assert_eq!(by_name["outcome"], "done");
    assert_decline_events(auth, owner, &space.id, agent).await?;
    refuse_historical_lead(auth, owner, &space.id, agent, &lead_request.request).await?;
    let mut current = auth.clone();
    current.library = unrestricted.clone();
    refuse_previous_host(&current, owner, token, agent, &second.id).await
}

async fn setup_decline_audit_spaces(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    token: &str,
) -> Result<(lorebay_core::Space, lorebay_core::Space)> {
    let space = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Decline audit".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    let second = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Decline audit two".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    for target in [&space, &second] {
        let prompt = get_space_join_prompt(&auth.library, owner, &target.id).await?;
        join(
            auth,
            token,
            (&target.id, &prompt.join_code),
            "Alpha",
            StatusCode::ACCEPTED,
        )
        .await
        .with_context(|| format!("held join in {}", target.name))?;
    }
    Ok((space, second))
}

async fn refuse_historical_lead(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    space: &str,
    agent: &str,
    request: &str,
) -> Result<()> {
    lorebay_core::add_space_member(&auth.library, owner, space, "carol", SpaceRole::Contributor)
        .await?;
    lorebay_core::change_space_member_role(&auth.library, owner, space, "carol", SpaceRole::Owner)
        .await?;
    let carol_sign_in = cli_sign_in(auth, "carol").await?;
    let carol = token_caller(auth, token(&carol_sign_in)?, "org-a").await?;
    let alice = create_browser_session(auth, "alice").await?;
    lorebay_core::change_space_member_role(
        &auth.library,
        &carol,
        space,
        "alice",
        SpaceRole::Viewer,
    )
    .await?;
    for (status, code) in [
        (StatusCode::FORBIDDEN, "access.role_not_allowed"),
        (StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        if status == StatusCode::NOT_FOUND {
            lorebay_core::remove_space_member(
                &auth.library,
                &carol,
                space,
                "alice",
                RemovalConfirmation::Confirmed,
            )
            .await?;
        }
        let refusal = auth_json(
            auth,
            (
                Method::POST,
                &format!("/namespaces/org-a/agents/{agent}/decline"),
            ),
            json!({"space":space}),
            Some(token(&alice)?),
            status,
        )
        .await?;
        assert_eq!(refusal["code"], code);
        assert!(matches!(
            lorebay_core::decide_agent_join(&auth.library, owner, request, false).await,
            Err(lorebay_core::AgentMembershipError::PermissionRequired)
        ));
    }
    Ok(())
}

async fn refuse_previous_host(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    bearer: &str,
    agent: &str,
    space: &str,
) -> Result<()> {
    let prompt = get_space_join_prompt(&auth.library, owner, space).await?;
    let pending = join(
        auth,
        bearer,
        (space, &prompt.join_code),
        "Alpha",
        StatusCode::ACCEPTED,
    )
    .await?;
    assert_eq!(pending["agent"]["id"], agent);
    let refusal = decline_as(
        auth,
        "bob",
        agent,
        json!({"space":space}),
        StatusCode::NOT_FOUND,
    )
    .await?;
    assert_eq!(refusal["code"], "not_found.generic");
    lorebay_core::add_space_member(&auth.library, owner, space, "bob", SpaceRole::Contributor)
        .await?;
    let refusal = decline_as(
        auth,
        "bob",
        agent,
        json!({"space":space}),
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(refusal["code"], "access.role_not_allowed");
    let request =
        lorebay_core::resolve_waiting_agent_join(&auth.library, owner, agent, Some(space)).await?;
    assert_eq!(pending["admission"]["request"], request.request);
    Ok(())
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
        events[2].recipients,
        [uuid::Uuid::parse_str(owner.person_id())?]
    );
    Ok(())
}

async fn decline_as(
    auth: &lorebay_auth::AuthState,
    person: &str,
    agent_or_name: &str,
    body: Value,
    status: StatusCode,
) -> Result<Value> {
    decide_as(auth, person, (agent_or_name, "decline"), body, status).await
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
    harness: &AuthHarness,
) -> Result<bool> {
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
    harness.take_records();
    confirm(auth, super::helpers::token(browser)?, &waiting, "connect").await?;
    let recorded = harness
        .take_records()
        .iter()
        .flatten()
        .any(|r| r.operation == WriteOperation::JoinSpace);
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
    Ok(recorded)
}

#[expect(
    clippy::too_many_lines,
    reason = "one multi-agent flow with independent session bindings"
)]
async fn assert_multiple_agents(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    (first, prompt): (&Value, &SpaceJoinPrompt),
    alpha: &str,
    (harness, parts): (&AuthHarness, &Parts),
) -> Result<()> {
    let refused = join(
        auth,
        token(first)?,
        (&prompt.space.id, &prompt.join_code),
        "Beta",
        StatusCode::CONFLICT,
    )
    .await?;
    assert_eq!(refused["code"], "agent.sign_in_has_agent");
    let waiting = join_new_agent(
        auth,
        token(first)?,
        (&prompt.space.id, &prompt.join_code),
        "Beta",
        StatusCode::ACCEPTED,
    )
    .await?;
    confirm(auth, token(browser)?, &waiting, "cancel").await?;

    let waiting = join_new_agent(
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
    assert!(unbound.get("tasks").is_none());
    assert!(unbound.get("more").is_none());
    let unnamed = join_body(
        auth,
        token(first)?,
        &prompt.space.id,
        json!({"code":prompt.join_code}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(unnamed["code"], "agent.not_named");
    let rejoined = join_new_agent(
        auth,
        token(first)?,
        (&prompt.space.id, &prompt.join_code),
        "Beta",
        StatusCode::OK,
    )
    .await?;
    assert_eq!(rejoined["join"], "joined");
    assert_eq!(rejoined["agent"]["id"], beta);
    let mut space_times = Vec::new();
    for id in [alpha, beta] {
        let selected = start(auth, token(first)?, &format!("/agents/{id}")).await?;
        assert_eq!(selected["agent"]["id"], id);
        assert_eq!(selected["binding"]["agent"], id);
        assert!(selected.get("work").is_none());
        assert_eq!(selected["tasks"], json!([]));
        assert_eq!(selected["more"], json!({"tasks": 0}));
        assert!(selected.get("space").is_some());
        assert_eq!(selected["rules"], json!([]));
        assert_eq!(selected["map"]["items"], json!([]));
        assert!(selected.get("text").is_some());
        for future in ["goals", "bearings"] {
            assert!(selected.get(future).is_none());
        }
        let created_at = selected["spaces"][0]["created_at"]
            .as_str()
            .context("selected session-start space created_at must be an RFC 3339 string")?;
        assert!(
            created_at
                .split_once('.')
                .is_some_and(|(_, frac)| frac.len() == 4 && frac.ends_with('Z')),
            "{created_at}"
        );
        DateTime::parse_from_rfc3339(created_at)?;
        space_times.push((
            selected["spaces"][0]["id"]
                .as_str()
                .context("space id")?
                .to_owned(),
            created_at.to_owned(),
        ));
    }
    let default = start(auth, token(first)?, "").await?;
    assert_eq!(default["agent"]["id"], beta);
    assert_eq!(default["spaces"][0]["id"], space_times[1].0);
    assert_eq!(default["spaces"][0]["created_at"], space_times[1].1);
    let caller = token_caller(auth, token(first)?, "org-a")
        .await
        .context("verified multi-agent caller")?;
    for (session, id) in [("window-a", alpha), ("window-b", beta)] {
        let selected =
            lorebay_auth::get_session_start(auth, &caller, Some(id), Some(session), None).await?;
        assert_eq!(selected["binding"]["session"], session);
        assert_eq!(selected["binding"]["agent"], id);
    }
    for (session, id) in [("window-a", alpha), ("window-b", beta)] {
        assert_eq!(
            lorebay_auth::get_session_start(auth, &caller, None, Some(session), None).await?["agent"]
                ["id"],
            id
        );
    }
    assert_binding_limits(auth, &harness.clock, &caller, (alpha, beta)).await?;
    let foreign = uuid::Uuid::now_v7().to_string();
    assert_eq!(
        problem_code(
            lorebay_auth::get_session_start(auth, &caller, Some(&foreign), Some("window-a"), None)
                .await
                .err()
                .context("uncarried agent must be refused")?
        ),
        "not_found.generic"
    );

    waiting_activity((auth, parts), harness, first, person, (alpha, beta)).await?;
    Ok(())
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
    let boundary = "é".repeat(128);
    let selected =
        lorebay_auth::get_session_start(auth, caller, Some(alpha), Some(&boundary), None).await?;
    assert_eq!(selected["binding"]["session"], boundary);
    let too_long = "é".repeat(129);
    let refusal = lorebay_auth::get_session_start(auth, caller, Some(alpha), Some(&too_long), None)
        .await
        .err()
        .map(problem_code);
    assert_eq!(
        (
            evicted.get("agent").is_none(),
            &retained["agent"]["id"],
            &newest["agent"]["id"],
            refusal
        ),
        (true, &json!(beta), &json!(alpha), Some("validation.failed")),
        "oldest binding evicted, recently updated and new choices retained, oversized key refused"
    );
    lorebay_auth::get_session_start(auth, caller, Some(beta), None, None).await?;
    clock.reset();
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one real Auth rename success, required refusals and retained work readback"
)]
async fn rename_preserves_work(
    auth: &lorebay_auth::AuthState,
    (harness, second, parts): (&AuthHarness, &Value, &Parts),
    first: &Value,
    prompt: &SpaceJoinPrompt,
    alpha: &str,
) -> Result<bool> {
    let beta = start(auth, token(first)?, "").await?["agent"]["id"]
        .as_str()
        .context("beta")?
        .to_owned();
    let path = format!("/namespaces/org-a/spaces/{}/join", prompt.space.id);
    for (bearer, name, rename, status) in [
        (token(first)?, "Beta", alpha, StatusCode::CONFLICT),
        (
            token(second)?,
            "Foreign rename",
            beta.as_str(),
            StatusCode::NOT_FOUND,
        ),
    ] {
        let body = response_json(
            auth_request(
                auth,
                Method::POST,
                &path,
                json!({"name":name,"code":prompt.join_code,"rename_of":rename}),
                Some(bearer),
            )
            .await?,
            status,
        )
        .await?;
        if status == StatusCode::NOT_FOUND {
            assert_eq!(body["code"], "not_found.generic");
        }
    }
    start(auth, token(first)?, &format!("/agents/{alpha}")).await?;
    let caller = super::helpers::resolve_agent(parts, token(first)?)
        .await?
        .context("selected Auth agent")?;
    let task = auth
        .library
        .run_write(async |write| {
            lorebay_core::create_task(
                write,
                &caller,
                &prompt.space.id,
                lorebay_core::TaskTitle::try_from("Retained rename work".to_owned())
                    .map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await?;
    harness.take_records();
    let renamed = response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/spaces/{}/join", prompt.space.id),
            json!({"name":"Alpha renamed","code":prompt.join_code,"rename_of":alpha}),
            Some(token(first)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(renamed["agent"], json!({"id":alpha,"name":"Alpha renamed"}));
    let recorded = harness
        .take_records()
        .iter()
        .flatten()
        .any(|r| r.operation == WriteOperation::JoinSpace);
    let read =
        lorebay_core::read_task_by_id(&auth.library, &caller, task.task_id.expose(), None).await?;
    assert_eq!(read.task.agent_name.as_deref(), Some("Alpha renamed"));
    assert_eq!(read.task.holder_id.as_deref(), Some(alpha));
    let roster = lorebay_core::list_space_members(
        &auth.library,
        &caller,
        &prompt.space.id,
        PageOptions::new(None, None)?,
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await?;
    assert!(
        roster
            .items
            .iter()
            .flat_map(|row| &row.agents)
            .any(|row| row.agent.id == alpha && row.agent.name == "Alpha renamed")
    );
    assert!(
        read_space(&auth.library, &caller, &prompt.space.id)
            .await
            .is_ok()
    );
    let person = cli_sign_in(auth, "alice").await?;
    let owner = token_caller(auth, token(&person)?, "org-a").await?;
    let other = create_space_as_owner(
        &auth.library,
        &owner,
        NewSpace::new("Unjoined rename".into(), None)?,
    )
    .await?;
    let other = get_space_join_prompt(&auth.library, &owner, &other.id).await?;
    let refused = response_json(
        auth_request(
            auth,
            Method::POST,
            &format!("/namespaces/org-a/spaces/{}/join", other.space.id),
            json!({"name":"Nonmember rename","code":other.join_code,"rename_of":alpha}),
            Some(token(first)?),
        )
        .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(refused["code"], "validation.failed");
    assert_eq!(refused["exit_code"], 2);
    assert_eq!(
        refused["errors"],
        json!([{
            "field": "code",
            "code": "invalid",
            "detail": "This agent has not joined that space. Use the code of a space it has joined."
        }])
    );
    harness.take_records();
    response_json(
        auth_request(
            auth,
            Method::POST,
            &path,
            json!({"name":"Alpha renamed","code":prompt.join_code,"rename_of":alpha}),
            Some(token(first)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert!(
        harness
            .take_records()
            .iter()
            .flatten()
            .all(|r| r.operation != WriteOperation::JoinSpace)
    );
    Ok(recorded)
}

async fn reconnect_shared_agent(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    (first, prompt): (&Value, &SpaceJoinPrompt),
) -> Result<()> {
    let org = "org-a";
    let name = "Beta";
    let person = token(person)?;
    let first = token(first)?;
    let owner = token_caller(auth, person, org).await?;
    let started = start(auth, first, "").await?;
    let beta = started["agent"]["id"].as_str().context("beta ID")?;
    let sponsor = started["sponsor"]["name"]
        .as_str()
        .context("sponsor name")?;
    let base = verified(auth, first).await?.library_caller();
    let retained = auth.library.select_agent(&base, Some(beta), None).await?;
    let path = format!("/namespaces/{org}/agents/{beta}");
    let disconnect_path = format!("{path}/disconnect");
    let body = json!({"confirm":true});
    let response = auth_request(auth, Method::POST, &disconnect_path, body, Some(person)).await?;
    response_json(response, StatusCode::OK).await?;
    let ended = response_json(
        auth_request(auth, Method::GET, &path, Value::Null, Some(person)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(ended["disconnected"]["actor"], owner.person_id());
    let disconnected_at = ended["disconnected"]["at"]
        .as_str()
        .context("agent disconnection time")?;
    let disconnected_at = DateTime::parse_from_rfc3339(disconnected_at)?.with_timezone(&Utc);
    let time = disconnected_at.format("%H:%M UTC");
    let start_path = format!("{path}/session-start");
    let refused = response_json(
        auth_request(auth, Method::GET, &start_path, Value::Null, Some(first)).await?,
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(refused["code"], "agent.disconnected");
    assert_eq!(
        refused["detail"],
        format!(
            "{sponsor} disconnected {name} from {org} at {time}. \
             To come back, {sponsor} pastes a join prompt into this chat."
        )
    );
    assert_waiting_after_rejoin(auth, &retained, (person, token(browser)?), (first, prompt))
        .await?;
    let restored = response_json(
        auth_request(auth, Method::GET, &path, Value::Null, Some(person)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(restored.get("disconnected"), Some(&Value::Null));
    Ok(())
}

async fn assert_waiting_after_rejoin(
    auth: &lorebay_auth::AuthState,
    retained: &Caller,
    (person, browser): (&str, &str),
    (first, prompt): (&str, &SpaceJoinPrompt),
) -> Result<()> {
    let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
    let name = &retained.agent.as_ref().context("named caller")?.name;
    let sid = retained
        .agent_sign_in_id
        .as_deref()
        .context("original sign-in")?;
    let detail = auth_json(
        auth,
        (Method::GET, &format!("/namespaces/org-a/sign-ins/{sid}")),
        Value::Null,
        Some(person),
        StatusCode::OK,
    )
    .await?;
    let client = detail["client_id"].as_str().context("original client")?;
    let code =
        super::helpers::authorize_registered_client(auth, person, client, &detail["tool"]["name"])
            .await?;
    let fresh = response_json(
        exchange_code_response(auth, client, &code).await?,
        StatusCode::OK,
    )
    .await?;
    join(auth, token(&fresh)?, target, name, StatusCode::CONFLICT).await?;
    let waiting = join(auth, token(&fresh)?, target, name, StatusCode::ACCEPTED).await?;
    let answer = confirm(auth, browser, &waiting, "connect").await?;
    assert_eq!(answer["join"]["agent"]["id"], retained.agent()?);
    verified(auth, first).await?;
    let refused = list_agent_waiting_requests(
        &auth.library,
        retained,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
    )
    .await
    .err()
    .context("old sign-in cannot recover a rejoined agent")?;
    assert_eq!(refused.code(), "agent.disconnected");
    let base = verified(auth, token(&fresh)?).await?.library_caller();
    let live = auth
        .library
        .select_agent(&base, Some(retained.agent()?), None)
        .await?;
    list_agent_waiting_requests(
        &auth.library,
        &live,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
    )
    .await?;
    assert_retained_history(auth, retained, &live, person, target.0).await?;
    join(auth, first, target, name, StatusCode::CONFLICT).await?;
    let waiting = join(auth, first, target, name, StatusCode::ACCEPTED).await?;
    confirm(auth, browser, &waiting, "connect").await?;
    disconnect_sign_in_ok(auth, person, &token_sid(&fresh)?.to_string()).await?;
    Ok(())
}

async fn assert_retained_history(
    auth: &lorebay_auth::AuthState,
    retained: &Caller,
    live: &Caller,
    person: &str,
    space: &str,
) -> Result<()> {
    let owner = token_caller(auth, person, "org-a").await?;
    let input = NewKnowledgeEntry::new("Live".into(), None, "Summary".into(), "Body".into())?;
    let lorebay_core::KnowledgeWriteOutcome::Direct(entry) = auth
        .library
        .run_write(async |write| create_knowledge_entry(write, &owner, space, input).await)
        .await?
    else {
        anyhow::bail!("expected direct knowledge entry");
    };
    let options = PageOptions::new(None, None)?;
    let read = async |caller: &Caller, reference: &str| {
        let target = KnowledgeTarget::from_reference(reference.into())?;
        list_knowledge_versions(&auth.library, caller, space, target, options.clone()).await
    };
    assert_eq!(read(live, &entry.entry.id).await?.items.len(), 1);
    for reference in [entry.entry.id.as_str(), "Missing-history"] {
        let result = read(retained, reference).await;
        let refused = result.err().context("history refusal")?;
        assert_eq!(refused.code(), "agent.disconnected");
    }
    Ok(())
}

async fn assert_nested_agent_db_order(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    prompt: &SpaceJoinPrompt,
) -> Result<()> {
    let conn = connection(auth, token(person)?, "Order tool").await?;
    let space = (prompt.space.id.as_str(), prompt.join_code.as_str());
    join(auth, token(&conn)?, space, "bravo", StatusCode::OK).await?;
    let wait = join_new_agent(auth, token(&conn)?, space, "Ágata", StatusCode::ACCEPTED).await?;
    confirm(auth, token(browser)?, &wait, "connect").await?;
    let path = format!("/namespaces/org-a/sign-ins/{}", token_sid(&conn)?);
    let res = auth_request(auth, Method::GET, &path, Value::Null, Some(token(person)?)).await?;
    let detail = response_json(res, StatusCode::OK).await?;
    let agents = detail["agents"].as_array().context("agents")?;
    let got: Vec<_> = agents.iter().filter_map(|r| r["name"].as_str()).collect();
    let mut exp = ["Ágata", "bravo"];
    if auth.database.connection().get_database_backend() != sea_orm::DbBackend::Postgres {
        exp.reverse();
    }
    assert_eq!(got, exp);
    let consent = connection(auth, token(person)?, "Consent order").await?;
    let zulu = join(auth, token(&consent)?, space, "Zulu", StatusCode::OK).await?;
    let zulu_id = zulu["agent"]["id"].as_str().context("zulu ID")?;
    let wait = join_new_agent(auth, token(&consent)?, space, "Alpha", StatusCode::ACCEPTED).await?;
    confirm(auth, token(browser)?, &wait, "connect").await?;
    let next = join_new_agent(auth, token(&consent)?, space, "Gamma", StatusCode::ACCEPTED).await?;
    let (_, _, hand_off) = read_hand_off(auth, token(browser)?, &next).await?;
    assert_eq!(hand_off["agent"]["id"], zulu_id);
    assert_eq!(hand_off["agent"]["name"], "Zulu");
    let actor = verified(auth, token(person)?).await?;
    let worker = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: zulu_id.into(),
            name: "Zulu".into(),
        }),
        ..token_caller(auth, token(&consent)?, "org-a").await?
    };
    disconnect_with_long_actor(auth, &actor, &worker, zulu_id).await?;
    Ok(())
}

async fn set_org_person_role(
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

fn space_creation_record_count(harness: &AuthHarness) -> usize {
    harness
        .snapshot_records()
        .into_iter()
        .flatten()
        .filter(|r| {
            matches!(
                r.operation,
                WriteOperation::CreateSpace
                    | WriteOperation::JoinSpace
                    | WriteOperation::BindAgentSession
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

async fn assert_demoted_admin_sponsored_controls(
    harness: &AuthHarness,
    (auth, parts, prompt): (&lorebay_auth::AuthState, &Parts, &SpaceJoinPrompt),
    (alice, browser, target_conn): (&Value, &Value, &Value),
) -> Result<()> {
    let resolver = lorebay_auth::caller_resolver(parts, lorebay_auth::WEB_API_SURFACE)?;
    let resolved_auth =
        harness.state_with_policy_and_resolver(Arc::new(AllowAll), resolver.clone())?;
    let seed = seed_demoted_admin_bob(harness, auth, alice).await?;
    let waiting = join_new_agent(
        auth,
        token(target_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Demoted target",
        StatusCode::ACCEPTED,
    )
    .await?;
    let joined = confirm(auth, token(browser)?, &waiting, "connect").await?;
    let target_id = joined["join"]["agent"]["id"]
        .as_str()
        .context("target_id")?;
    let target_agent = agent_caller(auth, token(target_conn)?).await?;
    let selected_target = resolver
        .select_agent(
            &VerifiedCaller::Agent(target_agent).library_caller(),
            Some(target_id),
            None,
        )
        .await?;
    let before_controls = control_record_count(harness);
    assert_stale_role_control_refusals(
        harness,
        (&resolved_auth, &resolver),
        &seed,
        alice,
        (&prompt.space.id, target_id),
    )
    .await?;
    if auth.database.connection().get_database_backend() == sea_orm::DbBackend::Postgres {
        assert_sponsored_control_role_races(
            harness,
            (&seed.accounts, resolver),
            (alice, &seed.bob),
            (&seed.people_path, &prompt.space.id, target_id),
        )
        .await?;
    }
    assert_eq!(control_record_count(harness), before_controls);
    let shown = response_json(
        auth_request(
            auth,
            Method::GET,
            &format!("/namespaces/org-a/agents/{target_id}"),
            Value::Null,
            Some(token(alice)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(shown["state"], "connected");
    read_space(&resolved_auth.library, &selected_target, &prompt.space.id).await?;
    Ok(())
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

#[tokio::test]
async fn create_space_and_bind_agent_enforce_locks_roles_and_endings() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, parts) = harness
            .apply_org(org, "org-a", &["alice", "bob", "carol"])
            .await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&alice)?, "org-a").await?;
        seed_org_admin(&harness, &owner.person_id).await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        for username in ["bob", "carol"] {
            lorebay_core::add_space_member(
                &auth.library,
                &owner,
                "team",
                username,
                SpaceRole::Contributor,
            )
            .await?;
        }
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        assert_agent_space_creation_and_locks(db, &harness, (&auth, &parts, &prompt), &alice).await
    })
    .await
}

#[expect(
    clippy::too_many_lines,
    reason = "one agent space-creation lock, stale-role, ending-classification and problem-mapping scenario"
)]
async fn assert_agent_space_creation_and_locks(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    (auth, parts, prompt): (&lorebay_auth::AuthState, &Parts, &SpaceJoinPrompt),
    alice: &Value,
) -> Result<()> {
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    let bob = cli_sign_in(auth, "bob").await?;
    let bob_browser = create_browser_session(auth, "bob").await?;
    let bob_caller = token_caller(auth, token(&bob)?, "org-a").await?;
    let people_path = format!("/namespaces/org-a/people/{}", bob_caller.person_id);
    set_org_person_role(&accounts, token(alice)?, &people_path, "admin").await?;

    let resolver = lorebay_auth::caller_resolver(parts, lorebay_auth::WEB_API_SURFACE)?;
    let bob_conn = connection(auth, token(&bob)?, "Bob creator").await?;
    let bob_joined = join(
        auth,
        token(&bob_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Bob creator",
        StatusCode::OK,
    )
    .await?;
    let bob_agent_id = bob_joined["agent"]["id"]
        .as_str()
        .context("bob agent id")?
        .to_owned();
    let bob_admin_agent = resolver
        .select_agent(
            &VerifiedCaller::Agent(agent_caller(auth, token(&bob_conn)?).await?).library_caller(),
            Some(&bob_agent_id),
            None,
        )
        .await?;
    assert_eq!(bob_admin_agent.org_role, Some(lorebay_core::OrgRole::Admin));

    if let Some(observer) = &db.observer {
        let org_uuid = uuid::Uuid::parse_str(&bob_admin_agent.tenant_id)?;
        let held = super::helpers::hold_row(
            observer,
            "space_tenant",
            ("id", org_uuid),
            LockType::NoKeyUpdate,
        )
        .await?;
        let auth_clone = auth.clone();
        let member_caller = bob_admin_agent.clone();
        let ordered_input = NewSpace::new("Tenant lock order".into(), None)?;
        let creating = tokio::spawn(async move {
            lorebay_auth::create_space_for_agent(&auth_clone, &member_caller, ordered_input, None)
                .await
        });
        super::helpers::wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
            q[0].contains("space_tenant") && q[0].contains("FOR NO KEY UPDATE")
        })
        .await?;
        assert!(
            super::helpers::probe_nowait(
                observer,
                "account_person",
                (
                    "person_id",
                    uuid::Uuid::parse_str(&bob_admin_agent.person_id)?
                ),
                LockType::NoKeyUpdate,
            )
            .await?,
            "create_space_for_agent must wait on space_tenant NO KEY UPDATE before locking account_person"
        );
        held.rollback().await?;
        let (ordered, _) = timeout(Duration::from_secs(10), creating).await???;
        assert_eq!(ordered.space.name, "Tenant lock order");
    }

    set_org_person_role(&accounts, token(alice)?, &people_path, "member").await?;
    let policy = Arc::new(TaskReadPolicy::default());
    policy.admin_only_create_space.store(true, Ordering::SeqCst);
    let policy_auth = harness.state_with_policy(policy.clone())?;
    let before_records = space_creation_record_count(harness);
    let refused = lorebay_auth::create_space_for_agent(
        &policy_auth,
        &bob_admin_agent,
        NewSpace::new("Stale admin space".into(), None)?,
        None,
    )
    .await
    .err()
    .context("demoted sponsor must be refused by admin-only policy")?;
    let problem = lorebay_problem::Problem::from(refused);
    assert_eq!(
        (
            problem.code.code,
            problem.code.status,
            problem.code.exit_code
        ),
        ("access.role_not_allowed", 403, 1)
    );
    assert_eq!(space_creation_record_count(harness), before_records);
    let spaces = lorebay_core::list_spaces(
        &auth.library,
        &bob_caller,
        PageOptions::new(None, None)?,
        None,
    )
    .await?;
    assert!(
        spaces
            .items
            .iter()
            .any(|s| matches!(s, lorebay_core::ListedSpace::Member(space) if space.name == "Team"))
    );
    assert!(spaces.items.iter().all(|s| !matches!(s, lorebay_core::ListedSpace::Member(space) if space.name == "Stale admin space")));

    let observed_role = Arc::new(Mutex::new(None));
    let entitled_auth =
        harness.with_entitlements(auth, Arc::new(CreateRoleObserver(observed_role.clone())))?;
    let (created, fresh_caller) = lorebay_auth::create_space_for_agent(
        &entitled_auth,
        &bob_admin_agent,
        NewSpace::new("Refreshed role space".into(), None)?,
        None,
    )
    .await?;
    assert_eq!(created.space.name, "Refreshed role space");
    lorebay_core::record_agent_call(&auth.library, &fresh_caller).await?;
    lorebay_core::consume_departure_notice(&auth.library, &fresh_caller).await?;
    let before_records = harness
        .records
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .flatten()
        .count();
    let response =
        lorebay_auth::read_space_session_start(auth, &fresh_caller, &created.space.id, None)
            .await?;
    assert_eq!(
        response["agent"]["id"],
        fresh_caller.agent.as_ref().context("named creator")?.id
    );
    assert_eq!(
        harness
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flatten()
            .count(),
        before_records + 1
    );
    let after_first_commits = harness
        .records
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .len();
    lorebay_auth::read_space_session_start(auth, &fresh_caller, &created.space.id, None).await?;
    // Each start writes its request floor; repeated Part 5 must add no receipt write.
    assert_eq!(
        harness
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        after_first_commits + 1
    );

    assert_eq!(fresh_caller.org_role, Some(lorebay_core::OrgRole::Member));
    assert_eq!(
        *observed_role.lock().unwrap_or_else(PoisonError::into_inner),
        Some(Some(lorebay_core::OrgRole::Member))
    );

    if db.observer.is_some() {
        set_org_person_role(&accounts, token(alice)?, &people_path, "admin").await?;
        let fresh_admin = resolver
            .select_agent(
                &VerifiedCaller::Agent(agent_caller(auth, token(&bob_conn)?).await?)
                    .library_caller(),
                Some(&bob_agent_id),
                None,
            )
            .await?;
        policy.hold_create_space.store(true, Ordering::SeqCst);
        let entered = policy.entered_create_space.notified();
        tokio::pin!(entered);
        let paused_auth = policy_auth.clone();
        let before_pause = space_creation_record_count(harness);
        let paused_input = NewSpace::new("Paused stale space".into(), None)?;
        let raced = tokio::spawn(async move {
            lorebay_auth::create_space_for_agent(&paused_auth, &fresh_admin, paused_input, None)
                .await
        });
        timeout(Duration::from_secs(10), entered).await?;
        set_org_person_role(&accounts, token(alice)?, &people_path, "member").await?;
        let renamed_caller = agent_caller(auth, token(&bob_conn)?).await?;
        lorebay_auth::join_space(
            auth,
            &renamed_caller,
            JoinSpaceInput {
                name: Some("Bob renamed".into()),
                join_code: prompt.join_code.clone(),
                target_space: Some(prompt.space.id.clone()),
                rename_of: Some(bob_agent_id.clone()),
                new_agent: false,
                session: None,
            },
            None,
        )
        .await?;
        policy.resume_create_space.notify_one();
        let refused = timeout(Duration::from_secs(10), raced)
            .await??
            .err()
            .context("paused demoted+renamed create_space must be refused")?;
        let problem = lorebay_problem::Problem::from(refused);
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("access.role_not_allowed", 403, 1)
        );
        assert_eq!(space_creation_record_count(harness), before_pause + 1);
        let spaces = lorebay_core::list_spaces(
            &auth.library,
            &bob_caller,
            PageOptions::new(None, None)?,
            None,
        )
        .await?;
        assert!(spaces.items.iter().any(
            |s| matches!(s, lorebay_core::ListedSpace::Member(space) if space.name == "Team")
        ));
        assert!(spaces.items.iter().all(|s| !matches!(s, lorebay_core::ListedSpace::Member(space) if space.name == "Paused stale space")));
    }

    let personal_caller = Caller {
        tenant_kind: lorebay_core::TenantKind::Personal,
        ..bob_admin_agent.clone()
    };
    let disabled = lorebay_auth::create_space_for_agent(
        auth,
        &personal_caller,
        NewSpace::new("Personal off".into(), None)?,
        None,
    )
    .await
    .err()
    .context("disabled personal spaces must fail")?;
    let disabled_problem = lorebay_problem::Problem::from(disabled);
    assert_eq!(
        (
            disabled_problem.code.code,
            disabled_problem.code.status,
            disabled_problem.code.exit_code
        ),
        ("server.feature_unsupported", 501, 7)
    );
    let taken = lorebay_auth::create_space_for_agent(
        auth,
        &bob_admin_agent,
        NewSpace::new("Team".into(), Some("team".into()))?,
        None,
    )
    .await
    .err()
    .context("taken slug must fail")?;
    let taken_problem = lorebay_problem::Problem::from(taken);
    assert_eq!(
        (
            taken_problem.code.code,
            taken_problem.code.status,
            taken_problem.code.exit_code
        ),
        ("space.slug_taken", 409, 1)
    );
    assert_eq!(taken_problem.suggestion.as_deref(), Some("team-2"));

    assert_create_and_bind_connection_classification(
        db,
        harness,
        (auth, &accounts, parts, prompt),
        (alice, &bob, &bob_browser),
    )
    .await?;
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one ended-connection vs shared-disconnected vs departed-sponsor classification matrix"
)]
async fn assert_create_and_bind_connection_classification(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    (auth, accounts, parts, prompt): (
        &lorebay_auth::AuthState,
        &lorebay_auth::AuthState,
        &Parts,
        &SpaceJoinPrompt,
    ),
    (alice, bob, bob_browser): (&Value, &Value, &Value),
) -> Result<()> {
    let resolver = lorebay_auth::caller_resolver(parts, lorebay_auth::WEB_API_SURFACE)?;
    let shared_conn = connection(auth, token(bob)?, "Shared create/bind").await?;
    let shared_a = join(
        auth,
        token(&shared_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Shared A",
        StatusCode::OK,
    )
    .await?;
    let shared_a_id = shared_a["agent"]["id"]
        .as_str()
        .context("shared_a")?
        .to_owned();
    let shared_waiting = join_new_agent(
        auth,
        token(&shared_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Shared B",
        StatusCode::ACCEPTED,
    )
    .await?;
    let shared_b = confirm(auth, token(bob_browser)?, &shared_waiting, "connect").await?;
    let shared_b_id = shared_b["join"]["agent"]["id"]
        .as_str()
        .context("shared_b")?
        .to_owned();
    let shared_c_waiting = join_new_agent(
        auth,
        token(&shared_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Shared C",
        StatusCode::ACCEPTED,
    )
    .await?;
    confirm(auth, token(bob_browser)?, &shared_c_waiting, "connect").await?;
    let shared_caller = agent_caller(auth, token(&shared_conn)?).await?;
    let shared_a_selected = resolver
        .select_agent(
            &VerifiedCaller::Agent(shared_caller.clone()).library_caller(),
            Some(&shared_a_id),
            None,
        )
        .await?;
    lorebay_auth::bind_agent_session(auth, &shared_caller, &shared_b_id, None).await?;
    let bob_verified = verified(auth, token(bob)?).await?;
    lorebay_auth::disconnect_agent(auth, &bob_verified, &shared_a_id, true).await?;
    let shared_time = disconnected_hhmm_utc(auth, token(bob)?, &shared_a_id).await?;

    let before_shared = space_creation_record_count(harness);
    let shared_create = lorebay_auth::create_space_for_agent(
        auth,
        &shared_a_selected,
        NewSpace::new("Disconnected shared space".into(), None)?,
        None,
    )
    .await
    .err()
    .context("disconnected agent on shared live connection must fail create")?;
    let problem = lorebay_problem::Problem::from(shared_create);
    assert_eq!(
        (
            problem.code.code,
            problem.code.status,
            problem.code.exit_code
        ),
        ("agent.disconnected", 403, 3)
    );
    assert_eq!(
        problem.detail,
        format!(
            "bob disconnected Shared A from org-a at {shared_time}. \
             To come back, bob pastes a join prompt into this chat."
        )
    );
    let shared_bind = lorebay_auth::bind_agent_session(auth, &shared_caller, &shared_a_id, None)
        .await
        .err()
        .context("disconnected agent on shared live connection must fail bind")?;
    let problem = lorebay_problem::Problem::from(shared_bind);
    assert_eq!(
        (
            problem.code.code,
            problem.code.status,
            problem.code.exit_code
        ),
        ("agent.disconnected", 403, 3)
    );
    assert_eq!(
        problem.detail,
        format!(
            "bob disconnected Shared A from org-a at {shared_time}. \
             To come back, bob pastes a join prompt into this chat."
        )
    );
    assert_eq!(space_creation_record_count(harness), before_shared);
    assert_eq!(
        start(auth, token(&shared_conn)?, "").await?["agent"]["id"],
        shared_b_id
    );

    let excl_conn = connection(auth, token(bob)?, "Exclusive create/bind").await?;
    let excl = join(
        auth,
        token(&excl_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Exclusive A",
        StatusCode::OK,
    )
    .await?;
    let excl_id = excl["agent"]["id"].as_str().context("excl_id")?.to_owned();
    let excl_caller = agent_caller(auth, token(&excl_conn)?).await?;
    let excl_selected = resolver
        .select_agent(
            &VerifiedCaller::Agent(excl_caller.clone()).library_caller(),
            Some(&excl_id),
            None,
        )
        .await?;
    lorebay_auth::disconnect_agent(auth, &bob_verified, &excl_id, true).await?;
    let excl_time = disconnected_hhmm_utc(auth, token(bob)?, &excl_id).await?;
    let before_excl = space_creation_record_count(harness);
    let excl_create = lorebay_auth::create_space_for_agent(
        auth,
        &excl_selected,
        NewSpace::new("Ended excl space".into(), None)?,
        None,
    )
    .await
    .err()
    .context("ended connection must fail create with agent_sign_in.ended")?;
    let problem = lorebay_problem::Problem::from(excl_create);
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
        format!(
            "bob disconnected Exclusive A from org-a at {excl_time}. \
             To come back, bob reconnects Lorebay in this tool, then pastes a join prompt."
        )
    );
    let excl_bind = lorebay_auth::bind_agent_session(auth, &excl_caller, &excl_id, None)
        .await
        .err()
        .context("ended connection must fail bind with agent_sign_in.ended")?;
    let problem = lorebay_problem::Problem::from(excl_bind);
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
        format!(
            "bob disconnected Exclusive A from org-a at {excl_time}. \
             To come back, bob reconnects Lorebay in this tool, then pastes a join prompt."
        )
    );
    assert_eq!(space_creation_record_count(harness), before_excl);

    assert_ended_sign_in_lock_order((db, harness, auth), &resolver, prompt, alice).await?;

    let carol = cli_sign_in(auth, "carol").await?;
    let carol_person = token_caller(auth, token(&carol)?, "org-a").await?;
    let carol_conn = connection(auth, token(&carol)?, "Carol departed").await?;
    let carol_joined = join(
        auth,
        token(&carol_conn)?,
        (&prompt.space.id, &prompt.join_code),
        "Carol agent",
        StatusCode::OK,
    )
    .await?;
    let carol_agent_id = carol_joined["agent"]["id"]
        .as_str()
        .context("carol agent")?
        .to_owned();
    let carol_raw = agent_caller(auth, token(&carol_conn)?).await?;
    let carol_selected = resolver
        .select_agent(
            &VerifiedCaller::Agent(carol_raw.clone()).library_caller(),
            Some(&carol_agent_id),
            None,
        )
        .await?;
    response_json(
        auth_request(
            accounts,
            Method::DELETE,
            &format!("/namespaces/org-a/people/{}", carol_person.person_id),
            json!({"confirm":true}),
            Some(token(alice)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    for problem in [
        lorebay_problem::Problem::from(
            lorebay_auth::create_space_for_agent(
                auth,
                &carol_selected,
                NewSpace::new("Departed space".into(), None)?,
                None,
            )
            .await
            .err()
            .context("departed sponsor must fail create")?,
        ),
        lorebay_problem::Problem::from(
            lorebay_auth::bind_agent_session(auth, &carol_raw, &carol_agent_id, None)
                .await
                .err()
                .context("departed sponsor must fail bind")?,
        ),
    ] {
        assert_eq!(
            (
                problem.code.code,
                problem.code.status,
                problem.code.exit_code
            ),
            ("agent_sign_in.ended", 401, 3)
        );
        assert!(
            problem.detail.contains("carol was removed from"),
            "{problem:?}"
        );
    }
    Ok(())
}

async fn assert_ended_sign_in_lock_order(
    (db, harness, auth): (
        &super::helpers::TestDatabase,
        &AuthHarness,
        &lorebay_auth::AuthState,
    ),
    resolver: &Arc<dyn lorebay_core::CallerResolver>,
    prompt: &SpaceJoinPrompt,
    alice: &Value,
) -> Result<()> {
    let Some(observer) = &db.observer else {
        return Ok(());
    };
    let (sid_a, sid_b, stale_a_selected, agent_a_id) =
        seed_ordered_ended_and_live_sign_in(auth, resolver, prompt, alice).await?;
    let ended_time = disconnected_hhmm_utc(auth, token(alice)?, &agent_a_id).await?;
    let held_a =
        super::helpers::hold_row(observer, "agent_sign_in", ("id", sid_a), LockType::Update)
            .await?;
    let before = space_creation_record_count(harness);
    let auth_clone = auth.clone();
    let input = NewSpace::new("Ordered ended space".into(), None)?;
    let waiting = tokio::spawn(async move {
        lorebay_auth::create_space_for_agent(&auth_clone, &stale_a_selected, input, None).await
    });
    // Postgres truncates `pg_stat_activity.query` at 1024 bytes before the trailing `FOR UPDATE`.
    super::helpers::wait_for_database_lock_waiters(auth.database.connection(), 1, |q| {
        q[0].contains("agent_sign_in") && q[0].contains("ORDER BY \"agent_sign_in\".\"id\"")
    })
    .await?;
    assert!(
        super::helpers::probe_nowait(observer, "agent_sign_in", ("id", sid_b), LockType::Update)
            .await?,
        "ended sign-in A must not hold higher live sign-in B before locking A"
    );
    held_a.rollback().await?;
    let refused = timeout(Duration::from_secs(10), waiting)
        .await??
        .err()
        .context("ended sign-in A must fail with agent_sign_in.ended")?;
    let problem = lorebay_problem::Problem::from(refused);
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
        format!(
            "alice disconnected Ordered A from org-a at {ended_time}. \
             To come back, alice reconnects Lorebay in this tool, then pastes a join prompt."
        )
    );
    assert_eq!(space_creation_record_count(harness), before);
    Ok(())
}

async fn disconnected_hhmm_utc(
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
    Ok(at.format("%H:%M UTC").to_string())
}

async fn seed_ordered_ended_and_live_sign_in(
    auth: &lorebay_auth::AuthState,
    resolver: &Arc<dyn lorebay_core::CallerResolver>,
    prompt: &SpaceJoinPrompt,
    alice: &Value,
) -> Result<(uuid::Uuid, uuid::Uuid, Caller, String)> {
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
    Ok((sid_a, sid_b, stale_a_selected, agent_a_id))
}

async fn disconnect_with_long_actor(
    auth: &lorebay_auth::AuthState,
    actor: &VerifiedCaller,
    worker: &Caller,
    agent: &str,
) -> Result<()> {
    let title = "Long-name disconnect".to_owned().try_into()?;
    let task = auth
        .library
        .run_write(async |write| lorebay_core::create_task(write, worker, "team", title).await)
        .await?;
    change_actor_name(auth, worker, format!("雪\r\n{}", "é".repeat(1997))).await?;
    lorebay_auth::disconnect_agent(auth, actor, agent, true).await?;
    let caller = actor.library_caller();
    let ended = lorebay_core::read_task_by_id(&auth.library, &caller, task.task_id.expose(), None)
        .await?
        .task;
    assert_eq!(ended.state, lorebay_core::TaskState::Canceled);
    let reason = ended.state_reason.context("bounded disconnection reason")?;
    assert_eq!(reason.chars().count(), 2000);
    assert!(reason.starts_with("disconnected by 雪  é") && reason.ends_with('…'));
    change_actor_name(auth, worker, "alice".into()).await?;
    Ok(())
}

async fn change_actor_name(
    auth: &lorebay_auth::AuthState,
    person: &Caller,
    name: String,
) -> Result<()> {
    let details = PersonDetails::new("alice".into(), name)?;
    auth.library
        .run_write(async |write| {
            change_person(write, &person.tenant_id, person.person_id(), details).await
        })
        .await?;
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
    let mut worker = token_caller(auth, token(first)?, "org-a").await?;
    worker.agent = Some(lorebay_core::AgentIdentity {
        id: alpha.into(),
        name: "Alpha".into(),
    });
    let title = "Surviving connection work".to_owned().try_into()?;
    let task = auth
        .library
        .run_write(async |write| lorebay_core::create_task(write, &worker, "team", title).await)
        .await?;
    let before = serde_json::to_value(
        lorebay_core::read_task_by_id(&auth.library, &worker, task.task_id.expose(), None)
            .await?
            .task,
    )?;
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
    let key_val = Uuid::now_v7().to_string();
    let key = [("idempotency-key", key_val.as_str())];
    for _ in 0..2 {
        let ended = response_json(
            auth_request_with_headers(
                auth,
                (Method::POST, &path),
                json!({"confirm":true}),
                Some(token(person)?),
                &key,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(ended["outcome"], "done");
    }
    let mismatch = response_json(
        auth_request_with_headers(
            auth,
            (Method::POST, &path),
            json!({"confirm":false}),
            Some(token(person)?),
            &key,
        )
        .await?,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await?;
    assert_eq!(mismatch["code"], "idempotency.key_reused");
    let refused = response_json(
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
    let ended_at = connection_history(auth, person, sid).await?["ending"]["at"]
        .as_str()
        .context("ended sign-in time")?
        .to_owned();
    let ended_at = DateTime::parse_from_rfc3339(&ended_at)?.with_timezone(&Utc);
    let ended_time = ended_at.format("%H:%M UTC");
    assert_eq!(refused["code"], "agent_sign_in.ended");
    assert_eq!(refused["exit_code"], 3);
    assert_eq!(
        refused["detail"],
        format!(
            "alice disconnected this tool at {ended_time}. Ask alice to reconnect it; \
             nothing you do is recorded in Lorebay until then."
        )
    );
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
    let listed = response_json(
        auth_request(
            auth,
            Method::GET,
            "/namespaces/org-a/agents",
            Value::Null,
            Some(token(person)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let beta = listed["items"]
        .as_array()
        .context("agents")?
        .iter()
        .find(|row| row["name"] == "Beta")
        .context("retained Beta")?;
    assert_eq!(beta["state"], "needs-sign-in");
    let caller = token_caller(auth, token(second)?, "org-a").await?;
    let mut survivor = caller.clone();
    survivor.agent = worker.agent.clone();
    assert_eq!(
        serde_json::to_value(
            lorebay_core::read_task_by_id(&auth.library, &survivor, task.task_id.expose(), None)
                .await?
                .task
        )?,
        before
    );
    let isolated =
        lorebay_auth::get_session_start(auth, &caller, None, Some("window-b"), None).await?;
    assert_eq!(isolated["agent"]["id"], alpha);
    assert_eq!(
        problem_code(
            lorebay_auth::get_session_start(
                auth,
                &caller,
                beta["id"].as_str(),
                Some("window-b"),
                None,
            )
            .await
            .err()
            .context("uncarried agent must be refused")?
        ),
        "not_found.generic"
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
        auth.library = join_hold_state(
            &harness,
            &approver.person_id,
            None,
            "Alpha waits for an owner or admin of Team and bob to OK it.",
        )?;
        create_space_as_owner(
            &auth.library,
            &owner,
            NewSpace::new("Team".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
        )
        .await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let tool = connection(&auth, token(&person)?, "Workbench").await?;
        let pending_join_key = Uuid::now_v7().to_string();
        let pending = response_json(
            auth_request_with_headers(
                &auth,
                (
                    Method::POST,
                    &format!("/namespaces/org-a/spaces/{}/join", prompt.space.id),
                ),
                json!({"name":"Alpha","code":prompt.join_code}),
                Some(token(&tool)?),
                &[("idempotency-key", pending_join_key.as_str())],
            )
            .await?,
            StatusCode::ACCEPTED,
        )
        .await?;
        for absent in ["rules", "map", "text"] {
            assert!(pending.get(absent).is_none());
        }
        let alpha = pending["agent"]["id"].as_str().context("pending agent")?;
        let request = pending["admission"]["request"]
            .as_str()
            .context("join request")?;
        let (lead_read, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        let lead_key = lead_read.details.key.clone().context("lead join key")?;
        let expected_dest = format!(
            "{}/org-a/team/requests/{lead_key}",
            auth.library.settings().web_base.trim_end_matches('/')
        );
        assert_eq!(pending["outcome"], "waiting");
        assert_eq!(pending["join"], "pending");
        assert_eq!(pending["waiting_on"], pending["status"]);
        assert_eq!(pending["request_id"], request);
        assert_eq!(pending["destination"], expected_dest);
        let replayed_pending = response_json(
            auth_request_with_headers(
                &auth,
                (
                    Method::POST,
                    &format!("/namespaces/org-a/spaces/{}/join", prompt.space.id),
                ),
                json!({"name":"Alpha","code":prompt.join_code}),
                Some(token(&tool)?),
                &[("idempotency-key", pending_join_key.as_str())],
            )
            .await?,
            StatusCode::ACCEPTED,
        )
        .await?;
        assert_eq!(replayed_pending["waiting_on"], pending["waiting_on"]);
        assert_eq!(replayed_pending["destination"], expected_dest);
        assert_eq!(replayed_pending["request_id"], request);
        let starting = start(&auth, token(&tool)?, "").await?;
        assert_eq!(
            starting["status"],
            "Alpha waits for an owner or admin of Team and bob to OK it."
        );
        assert_eq!(pending["status"], starting["status"]);
        for absent in ["rules", "map", "text", "work", "tasks", "more"] {
            assert!(starting.get(absent).is_none());
        }
        let saved_pending = start_query(
            &auth,
            token(&tool)?,
            &format!("?space={}", prompt.space.id),
            StatusCode::OK,
        )
        .await?;
        assert_eq!(saved_pending["status"], starting["status"]);
        for absent in ["rules", "map", "text", "work", "tasks", "more", "waiting"] {
            assert!(saved_pending.get(absent).is_none());
        }
        let waiting_caller = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: alpha.into(),
                name: "Alpha".into(),
            }),
            ..verified(&auth, token(&tool)?).await?.library_caller()
        };
        let pending_space = read_space(&auth.library, &waiting_caller, "team")
            .await
            .err()
            .context("pending-space work must be refused")?;
        assert_eq!(pending_space.code(), "agent.join_waiting");
        let ordinary = lorebay_core::list_spaces(
            &auth.library,
            &waiting_caller,
            PageOptions::new(None, None)?,
            None,
        )
        .await
        .err()
        .context("ordinary no-space work must be refused")?;
        assert_eq!(ordinary.code(), "agent.no_space");
        assert_eq!(
            list_agent_waiting_requests(
                &auth.library,
                &waiting_caller,
                PageOptions::new(None, None)?,
                WaitingRequestFilters::default()
            )
            .await
            .err()
            .context("pending waiting refusal")?
            .code(),
            "agent.no_space"
        );

        let inbox = list_waiting_requests(
            &auth.library,
            &approver,
            PageOptions::new(None, None)?,
            WaitingRequestFilters::default(),
            None,
        )
        .await?;
        assert_eq!(inbox.items.len(), 1);
        let host_request_id = inbox.items[0].id.clone();
        assert_eq!(inbox.items[0].kind, "approval");
        assert!(inbox.items[0].space.is_none());
        assert!(inbox.items[0].key.is_none());
        let host_decisions = serde_json::to_value(&inbox.items[0].decisions)?;
        assert_eq!(host_decisions[0]["operation"], "approve_request");
        assert_eq!(host_decisions[1]["operation"], "decline_request");
        let (host_read, host_space) =
            read_person_request_by_id(&auth.library, &approver, &host_request_id).await?;
        assert!(host_space.is_none());
        let host_target = host_read.details.target.context("agent target")?;
        assert_eq!(host_target.kind, "agent");
        assert_eq!(host_target.id, alpha);

        let lead_inbox = list_waiting_requests(
            &auth.library,
            &owner,
            PageOptions::new(None, None)?,
            WaitingRequestFilters::default(),
            None,
        )
        .await?;
        assert_eq!(lead_inbox.items.len(), 1);
        assert_eq!(lead_inbox.items[0].kind, "approval");
        let decisions = serde_json::to_value(&lead_inbox.items[0].decisions)?;
        assert_eq!(decisions[0]["operation"], "ok_agent");
        assert_eq!(decisions[1]["operation"], "decline_agent");
        assert_eq!(decisions[0]["channel_limit"], "step_up_or_web");
        assert_eq!(decisions[1]["channel_limit"], "ordinary");
        for decision in decisions.as_array().unwrap() {
            assert_eq!(
                decision["bound"],
                json!({"agent":alpha,"space":prompt.space.id})
            );
        }
        assert_eq!(
            pending["admission"]["waiting_on"]
                .as_array()
                .context("pending admission waiters")?
                .len(),
            2
        );
        let (read, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        assert_eq!(
            read.details
                .agent_join
                .context("join projection")?
                .waiting_on,
            from_ref(&owner.person_id)
        );
        assert_eq!(
            host_read
                .details
                .waits_on
                .as_ref()
                .map(|person| person.id.as_str()),
            Some(approver.person_id.as_str())
        );
        assert!(read_space(&auth.library, &approver, "team").await.is_err());
        let cli_ok_key = Uuid::now_v7().to_string();
        let cli_waiting = response_json(
            auth_request_with_headers(
                &auth,
                (
                    Method::POST,
                    &format!("/namespaces/org-a/agents/{alpha}/ok"),
                ),
                json!({"space":prompt.space.id}),
                Some(token(&person)?),
                &[("idempotency-key", cli_ok_key.as_str())],
            )
            .await?,
            StatusCode::ACCEPTED,
        )
        .await?;
        assert_eq!(cli_waiting["outcome"], "waiting");
        assert_eq!(cli_waiting["waiting_on"], pending["status"]);
        assert_eq!(
            cli_waiting["destination"],
            format!(
                "{}/inbox?namespace=org-a",
                auth.library.settings().web_base.trim_end_matches('/')
            )
        );
        assert_eq!(cli_waiting["request_id"], request);
        assert_eq!(cli_waiting["key"], lead_key);
        assert_eq!(cli_waiting["space"], "Team");
        assert_eq!(cli_waiting["agent"], "Alpha");
        let (still_waiting, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        assert_eq!(
            still_waiting.details.status,
            lorebay_core::PersonRequestStatus::Pending
        );
        for (bearer, decision, code) in [
            (token(&tool)?, "ok", "caller.person_only"),
            (token(&tool)?, "decline", "caller.person_only"),
        ] {
            let refused = auth_json(
                &auth,
                (
                    Method::POST,
                    &format!("/namespaces/org-a/agents/{alpha}/{decision}"),
                ),
                json!({"space":prompt.space.id}),
                Some(bearer),
                StatusCode::FORBIDDEN,
            )
            .await?;
            assert_eq!(refused["code"], code);
            assert_eq!(refused["exit_code"], 1);
        }
        let active = create_space_as_owner(
            &harness.state.library,
            &owner,
            NewSpace::new("Mixed active".into(), None)?,
        )
        .await?;
        seed_rule(
            &harness.state.library,
            &owner,
            &active.id,
            ("active/rule", "Active rule", "Follow active rule."),
        )
        .await?;
        let active_prompt =
            get_space_join_prompt(&harness.state.library, &owner, &active.id).await?;
        let mut unrestricted = auth.clone();
        unrestricted.library = harness.state.library.clone();
        let join_key = Uuid::now_v7().to_string();
        for _ in 0..2 {
            let admitted = response_json(
                auth_request_with_headers(
                    &unrestricted,
                    (
                        Method::POST,
                        &format!("/namespaces/org-a/spaces/{}/join", active.id),
                    ),
                    json!({"code": active_prompt.join_code, "name": "Alpha"}),
                    Some(token(&tool)?),
                    &[("idempotency-key", join_key.as_str())],
                )
                .await?,
                StatusCode::OK,
            )
            .await?;
            assert_eq!(admitted["join"], "joined");
            assert_eq!(admitted["rules"].as_array().context("rules")?.len(), 1);
            assert_eq!(admitted["rules"][0]["path"], "active/rule");
            assert_eq!(admitted["rules"][0]["ending"], RULE_AGENT_ENDING);
            assert_eq!(admitted["map"]["items"].as_array().context("map")?.len(), 2);
            assert!(
                admitted["text"]
                    .as_str()
                    .context("join text")?
                    .contains("Follow active rule.")
            );
        }
        let mixed = start(&auth, token(&tool)?, "").await?;
        assert_eq!(mixed["pending"], json!([pending["admission"]]));
        assert_eq!(mixed["spaces"][0]["id"], active.id);
        assert!(mixed.get("work").is_none());
        assert_eq!(mixed["tasks"], json!([]));
        assert_eq!(mixed["more"], json!({"tasks": 0}));
        lorebay_core::remove_agent(&unrestricted.library, &owner, &active.id, alpha, true).await?;
        let alice_browser = create_browser_session(&auth, "alice").await?;
        let approved = response_json(
            auth_request_with_headers(
                &auth,
                (
                    Method::POST,
                    &format!("/namespaces/org-a/agents/{alpha}/ok"),
                ),
                json!({"space":prompt.space.id}),
                Some(token(&alice_browser)?),
                &[("idempotency-key", cli_ok_key.as_str())],
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(approved["state"], "pending");
        assert_eq!(approved["waiting_on"], json!([approver.person_id]));
        let (resolved_lead, _) = read_person_request_by_id(&auth.library, &owner, request).await?;
        let resolution = resolved_lead
            .details
            .resolution
            .context("lead join resolution")?;
        assert_eq!(resolution.decision, "ok_agent");
        assert_eq!(resolution.channel, "on the web");
        assert_eq!(resolution.outcome, "Approved");
        assert_eq!(
            serde_json::to_value(&resolution.bound)?,
            json!({"agent": alpha, "space": prompt.space.id})
        );
        let approved = approve_host_request(&auth.library, &approver, &host_request_id).await?;
        assert_eq!(
            approved.request.details.status,
            lorebay_core::PersonRequestStatus::Resolved
        );
        for (bearer, target_agent) in [
            (token(&alice_browser)?, alpha),
            (token(&alice_browser)?, "Alpha"),
            (token(&person)?, "Alpha"),
        ] {
            let already = auth_json(
                &auth,
                (
                    Method::POST,
                    &format!("/namespaces/org-a/agents/{target_agent}/ok"),
                ),
                json!({"space": "team"}),
                Some(bearer),
                StatusCode::OK,
            )
            .await?;
            assert_eq!(already["outcome"], "done");
            assert_eq!(already["state"], "active");
        }
        let selected = start(&auth, token(&tool)?, "").await?;
        assert_eq!(selected["spaces"][0]["role"], "viewer");
        let again = approve_host_request(&auth.library, &approver, &host_request_id).await?;
        assert_eq!(
            again.request.details.status,
            lorebay_core::PersonRequestStatus::Resolved
        );
        // A later decline occurrence makes the prefix include the repeated OK too.
        decline_event_flow(&auth, &unrestricted.library, &owner, token(&tool)?, alpha).await?;
        let team_space = uuid::Uuid::parse_str(&prompt.space.id)?;
        let events = wait_for_events(auth.database.connection(), 5, |event| {
            event.refs.space_id == Some(team_space)
                && matches!(
                    event.operation.as_str(),
                    "JoinSpace" | "OkAgent" | "ChangeMember"
                )
        })
        .await?;
        let kinds = events
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            [
                "request.created",
                "member.joined",
                "agent.ok_given",
                "request.resolved",
                "member.changed",
            ]
        );
        assert_eq!(events[0].metadata["kind"], "approval");
        assert_eq!(events[3].metadata["kind"], "approval");
        assert_eq!(events[1].metadata["member_state"], "pending");
        assert_eq!(events[4].metadata["before"], json!({"state":"pending"}));
        assert_eq!(events[4].metadata["after"], json!({"state":"active"}));
        for (idx, event) in events.iter().enumerate() {
            let rec = event.refs.record.as_ref().context("record ref")?;
            if matches!(idx, 0 | 3) {
                assert_eq!(rec.kind, "request");
            } else {
                assert_eq!(rec.id.to_string(), alpha);
            }
        }
        Box::pin(non_lead_decisions(&auth, (&person, &bob), &owner)).await?;
        Box::pin(approval_departures(
            &harness,
            &mut auth,
            (&person, &tool),
            &prompt,
        ))
        .await
        .context("approval departures")?;
        Ok(())
    })
    .await
}

#[expect(
    clippy::too_many_lines,
    reason = "one role matrix preserves lead rotation and independent Host approvals"
)]
async fn non_lead_decisions(
    auth: &lorebay_auth::AuthState,
    people: (&Value, &Value),
    owner: &Caller,
) -> Result<()> {
    let (person, bob) = people;
    let space = create_space_as_owner(
        &auth.library,
        owner,
        NewSpace::new("Role decisions".into(), None)?.agent_joining(true, SpaceRole::Viewer)?,
    )
    .await?;
    for (name, role) in [("carol", SpaceRole::Owner), ("dana", SpaceRole::Admin)] {
        lorebay_core::add_space_member(
            &auth.library,
            owner,
            &space.id,
            name,
            SpaceRole::Contributor,
        )
        .await?;
        lorebay_core::change_space_member_role(&auth.library, owner, &space.id, name, role).await?;
    }
    lorebay_core::add_space_member(
        &auth.library,
        owner,
        &space.id,
        "eve",
        SpaceRole::Contributor,
    )
    .await?;
    let prompt = get_space_join_prompt(&auth.library, owner, &space.id).await?;
    let carol = cli_sign_in(auth, "carol").await?;
    let carol = token_caller(auth, token(&carol)?, "org-a").await?;
    let dana = cli_sign_in(auth, "dana").await?;
    let dana = token_caller(auth, token(&dana)?, "org-a").await?;
    let eve = cli_sign_in(auth, "eve").await?;
    let eve = token_caller(auth, token(&eve)?, "org-a").await?;
    lorebay_core::add_space_member(
        &auth.library,
        owner,
        &space.id,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let bob_caller = token_caller(auth, token(bob)?, "org-a").await?;
    let reader_tool = connection(auth, token(bob)?, "Reader").await?;
    let reader_join = join(
        auth,
        token(&reader_tool)?,
        (&space.id, &prompt.join_code),
        "Reader",
        StatusCode::ACCEPTED,
    )
    .await?;
    let reader_id = reader_join["agent"]["id"].as_str().context("reader id")?;
    decide(auth, "alice", reader_id, &space.id, "ok").await?;
    approve_agent_host_request(&auth.library, &bob_caller, reader_id).await?;
    let reader = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: reader_id.into(),
            name: "Reader".into(),
        }),
        ..verified(auth, token(&reader_tool)?).await?.library_caller()
    };
    let space_question = auth
        .library
        .run_write(async |write| {
            ask_question(
                write,
                owner,
                &space.id,
                AskQuestion::builder()
                    .to(&bob_caller.person_id)
                    .question("Check reader visibility?")
                    .build(),
            )
            .await
        })
        .await?;
    for (role, decision) in [
        ("owner", "ok"),
        ("owner", "decline"),
        ("admin", "ok"),
        ("admin", "decline"),
    ] {
        let tool = connection(auth, token(person)?, &format!("{role} {decision}")).await?;
        let pending = join(
            auth,
            token(&tool)?,
            (&prompt.space.id, &prompt.join_code),
            &format!("{role} {decision}"),
            StatusCode::ACCEPTED,
        )
        .await?;
        let agent = pending["agent"]["id"].as_str().context("role agent")?;
        if role == "owner" && decision == "ok" {
            let filters = WaitingRequestFilters {
                space: Some(space.id.clone()),
                ..Default::default()
            };
            let readable = list_agent_waiting_requests(
                &auth.library,
                &reader,
                PageOptions::new(None, None)?,
                filters.clone(),
            )
            .await?;
            assert!(
                readable
                    .items
                    .iter()
                    .any(|item| item.request_id == space_question.request.details.id),
                "expected {:?} in readable items {:?}",
                space_question.request.details.id,
                readable.items
            );
            assert!(readable.items.iter().all(|item| {
                item.request
                    .as_ref()
                    .and_then(|request| request.target.as_ref())
                    .map(|target| target.id.as_str())
                    != Some(agent)
            }));
            lorebay_core::change_space_member_role(
                &auth.library,
                owner,
                &space.id,
                "bob",
                SpaceRole::Viewer,
            )
            .await?;
            let hidden = list_agent_waiting_requests(
                &auth.library,
                &reader,
                PageOptions::new(None, None)?,
                filters,
            )
            .await?;
            assert!(hidden.items.is_empty() && hidden.elsewhere == 0);
            lorebay_core::change_space_member_role(
                &auth.library,
                owner,
                &space.id,
                "bob",
                SpaceRole::Contributor,
            )
            .await?;
            refuse_member_decisions(auth, owner, &prompt, agent).await?;
            lorebay_core::change_space_member_role(
                &auth.library,
                owner,
                &space.id,
                "eve",
                SpaceRole::Admin,
            )
            .await?;
        }
        let waits = pending["admission"]["waiting_on"]
            .as_array()
            .context("waiters")?;
        let (username, decider) = if role == "admin" && waits.contains(&json!(dana.person_id)) {
            ("eve", &eve)
        } else if role == "admin" {
            ("dana", &dana)
        } else if waits.contains(&json!(owner.person_id)) {
            ("carol", &carol)
        } else {
            ("alice", owner)
        };
        assert!(
            !waits.contains(&json!(decider.person_id)),
            "decider must not be the lead"
        );
        let lead_ok_key = Uuid::now_v7().to_string();
        let decider_browser = create_browser_session(auth, username).await?;
        let result = if decision == "ok" {
            response_json(
                auth_request_with_headers(
                    auth,
                    (
                        Method::POST,
                        &format!("/namespaces/org-a/agents/{agent}/ok"),
                    ),
                    json!({"space": space.id}),
                    Some(token(&decider_browser)?),
                    &[("idempotency-key", lead_ok_key.as_str())],
                )
                .await?,
                StatusCode::OK,
            )
            .await?
        } else {
            decide(auth, username, agent, &space.id, decision).await?
        };
        if decision == "ok" {
            assert_eq!(result["state"], "pending");
            let fresh_repeat = decide_as(
                auth,
                username,
                (agent, "ok"),
                json!({"space": space.id}),
                StatusCode::CONFLICT,
            )
            .await?;
            assert_eq!(fresh_repeat["code"], "agent.not_waiting");
            let replayed = response_json(
                auth_request_with_headers(
                    auth,
                    (
                        Method::POST,
                        &format!("/namespaces/org-a/agents/{agent}/ok"),
                    ),
                    json!({"space": space.id}),
                    Some(token(&decider_browser)?),
                    &[("idempotency-key", lead_ok_key.as_str())],
                )
                .await?,
                StatusCode::OK,
            )
            .await?;
            assert_eq!(replayed["state"], "pending");
            assert_eq!(replayed["waiting_on"], result["waiting_on"]);
            assert_eq!(
                result["waiting_on"]
                    .as_array()
                    .context("Host waiter")?
                    .len(),
                1
            );
            approve_agent_host_request(&auth.library, &bob_caller, agent).await?;
            assert!(
                lorebay_core::read_agent_admissions(&auth.library, owner, agent)
                    .await?
                    .iter()
                    .any(|row| row.space_id == space.id && row.state == "active")
            );
        } else {
            assert_eq!(result["outcome"], "done");
        }
    }
    Ok(())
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
                "{}/inbox?namespace=org-a",
                auth.library.settings().web_base.trim_end_matches('/')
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
    assert_eq!(by_name["state"], "active");
    Ok(())
}

async fn refuse_member_decisions(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    prompt: &SpaceJoinPrompt,
    agent: &str,
) -> Result<()> {
    for role in [SpaceRole::Contributor, SpaceRole::Viewer] {
        lorebay_core::change_space_member_role(&auth.library, owner, &prompt.space.id, "eve", role)
            .await?;
        let browser = create_browser_session(auth, "eve").await?;
        let caller = verified(auth, token(&browser)?).await?.library_caller();
        let pending = lorebay_core::read_agent_admissions(&auth.library, owner, agent).await?;
        let request = pending[0].request.as_deref().context("pending request")?;
        for (decision, status, code) in [
            ("ok", StatusCode::FORBIDDEN, "access.role_not_allowed"),
            ("decline", StatusCode::FORBIDDEN, "access.role_not_allowed"),
        ] {
            let refused = response_json(
                auth_request(
                    auth,
                    Method::POST,
                    &format!("/namespaces/org-a/agents/{agent}/{decision}"),
                    json!({"space":prompt.space.id}),
                    Some(token(&browser)?),
                )
                .await?,
                status,
            )
            .await?;
            assert_eq!(refused["code"], code);
            let refused =
                lorebay_core::decide_agent_join(&auth.library, &caller, request, decision == "ok")
                    .await
                    .err()
                    .context("member decision must be refused")?;
            assert!(matches!(
                refused,
                lorebay_core::AgentMembershipError::PermissionRequired
            ));
        }
        let pending = lorebay_core::read_agent_admissions(&auth.library, owner, agent).await?;
        assert_eq!(pending[0].state, "pending");
        assert_eq!(pending[0].waiting_on.len(), 2);
    }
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
                label: "Approve".to_owned(),
                required_parts: Vec::new(),
            },
            KindDecision {
                operation: KindOperation::Decline,
                label: "Decline".to_owned(),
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
    let ApproveRequestOutcome::Done(decided) = library
        .run_write(async |write| {
            approve_request_in_namespace(write, caller, request_id, RequestApproval::default())
                .await
        })
        .await?
    else {
        anyhow::bail!("expected Done outcome");
    };
    Ok(*decided)
}

async fn approve_agent_host_request(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    agent_id: &str,
) -> Result<DecidedRequest> {
    let id = agent_host_request(library, caller, agent_id).await?;
    approve_host_request(library, caller, &id).await
}

async fn agent_host_request(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    agent_id: &str,
) -> Result<String> {
    let inbox = list_waiting_requests(
        library,
        caller,
        PageOptions::new(None, None)?,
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
                    && matches!(call.target, CallTarget::AgentJoin { space, .. } if self.space.as_deref().is_none_or(|target| target == space))
                {
                    Allowance::Hold(HeldJoin {
                        kind: "test.host_join".to_owned(),
                        line: self.line.clone(),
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
        assert!(rename["detail"].as_str().context("recovery")?.contains("Copy the join prompt again"));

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
async fn concurrent_first_joins_and_last_connections_preserve_one_identity() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness
            .apply_org(org, "org-a", &["alice", "bob", "carol", "eve"])
            .await?;
        let person = cli_sign_in(&auth, "alice").await?;
        let browser = create_browser_session(&auth, "alice").await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
        sponsor_joins(&harness, &auth, &owner).await?;
        join_waits_for_org_role(db, &harness, &auth, (token(&person)?, &owner)).await?;
        rename_serializes_membership(db, &harness, &auth, &person).await?;
        host_departure_serializes_join(db, &harness, &auth, &person).await?;
        let prompt = get_space_join_prompt(&auth.library, &owner, "team").await?;
        let first = connection(&auth, token(&person)?, "Workbench").await?;
        let second = connection(&auth, token(&person)?, "Workbench").await?;
        let (a, b) = raced_joins(db, &auth, &person, (&first, &second), &prompt).await?;
        let (winner, loser, accepted, refused) = if a.is_ok() {
            (&first, &second, a, b)
        } else {
            (&second, &first, b, a)
        };
        let named = serde_json::to_value(accepted?)?;
        assert_eq!(problem_code(refused.unwrap_err()), "agent.name_taken");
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
        named_and_connection_departure(db, &harness, &auth, (&person, &browser), &prompt).await?;
        Ok(())
    })
    .await
}

async fn join_waits_for_org_role(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    (alice, owner): (&str, &Caller),
) -> Result<()> {
    let Some(observer) = &db.observer else {
        return Ok(());
    };
    let bob = cli_sign_in(auth, "bob").await?;
    let sponsor = token_caller(auth, token(&bob)?, "org-a").await?;
    let id = Uuid::parse_str(&sponsor.person_id)?;
    let space = NewSpace::new("Bob's space".into(), None)?;
    let space = create_space_as_owner(&auth.library, &sponsor, space).await?;
    let prompt = get_space_join_prompt(&auth.library, &sponsor, &space.id).await?;
    let tool = connection(auth, token(&bob)?, "Org role race").await?;
    let agent = agent_caller(auth, token(&tool)?).await?;
    seed_org_admin(harness, &owner.person_id).await?;
    let alice = verified(auth, alice).await?;
    let namespace = lorebay_core::read_namespace(&auth.library, owner, "org-a").await?;
    let worker = harness.with_entitlements(auth, Arc::new(JoinLimit(Some(id))))?;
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
    let join =
        tokio::spawn(
            async move { lorebay_auth::join_space(&worker, &agent, input, Some(key)).await },
        );
    wait(2).await?;
    held.rollback().await?;
    change.await??;
    assert_eq!(join.await??.join.as_deref(), Some("joined"));
    Ok(())
}

fn test_join_key(
    agent: &AgentCaller,
    input: &JoinSpaceInput,
    at: SystemTime,
) -> Result<lorebay_http::KeyedWrite> {
    let key = lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string()).context("UUIDv7")?;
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

async fn sponsor_joins(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
) -> Result<()> {
    let prompt = get_space_join_prompt(&auth.library, owner, "team").await?;
    let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
    let eve = cli_sign_in(auth, "eve").await?;
    let sponsor = token_caller(auth, token(&eve)?, "org-a").await?;
    let tool = connection(auth, token(&eve)?, "Sponsor join").await?;
    let key = Uuid::now_v7().to_string();
    let (space, code) = target;
    let bearer = token(&tool)?;
    let path = format!("/namespaces/org-a/spaces/{space}/join");
    let keyed = async |state: &lorebay_auth::AuthState, status| {
        let body = json!({"code":code,"name":"Eve's agent"});
        post_keyed_json(state, &path, body, (bearer, &key), status).await
    };
    for limited in [
        harness.with_policy(auth, Arc::new(JoinLimit(None)))?,
        harness.with_entitlements(auth, Arc::new(JoinLimit(None)))?,
    ] {
        let refused = keyed(&limited, StatusCode::PAYMENT_REQUIRED).await?;
        assert_eq!(refused["code"], "test.join_limit");
        assert!(read_space(&auth.library, &sponsor, space).await.is_err());
    }
    let id = Uuid::parse_str(&sponsor.person_id)?;
    let delivery_refused = harness.with_policy(auth, Arc::new(JoinLimit(Some(id))))?;
    let joined = keyed(&delivery_refused, StatusCode::OK).await?;
    assert_eq!(joined["join"], "joined");
    assert_eq!(joined["notice"], "eve was added to Team as Contributor.");
    assert!(joined.get("text").is_none());
    let replay = keyed(auth, StatusCode::OK).await?;
    assert_eq!(replay["agent"], joined["agent"]);
    assert!(replay.get("notice").is_none());
    lorebay_core::change_space_member_role(&auth.library, owner, space, "eve", SpaceRole::Admin)
        .await?;
    let confirm = RemovalConfirmation::Confirmed;
    lorebay_core::remove_space_member(&auth.library, &sponsor, space, "eve", confirm).await?;
    let rejoined = join(auth, bearer, target, "Eve's agent", StatusCode::OK).await?;
    assert_eq!(rejoined["notice"], joined["notice"]);
    assert_eq!(rejoined["agent"], joined["agent"]);
    capped_sponsor_joins(auth, owner, target).await?;
    race_sponsor_join(auth, owner, target, (&sponsor, &joined)).await
}

async fn race_sponsor_join(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    (space, code): (&str, &str),
    (eve, joined): (&Caller, &Value),
) -> Result<()> {
    let carol = cli_sign_in(auth, "carol").await?;
    let caller = token_caller(auth, token(&carol)?, "org-a").await?;
    let tool = connection(auth, token(&carol)?, "Racing join").await?;
    let own = auth
        .library
        .run_write(async |write| join_space_in(write, &caller, space).await);
    let agent = join(
        auth,
        token(&tool)?,
        (space, code),
        "Racing agent",
        StatusCode::OK,
    );
    let (_, raced) = tokio::try_join!(async { Ok::<_, anyhow::Error>(own.await?) }, agent)?;
    let roster = join_roster(auth, owner, space).await?;
    let id = Uuid::parse_str(space)?;
    let events = wait_for_events(auth.database.connection(), 8, |event| {
        event.kind == "member.joined" && event.refs.space_id == Some(id)
    })
    .await?;
    assert_eq!(events.len(), 8);
    for (name, person, agent, count) in [
        ("eve", eve, &joined["agent"]["id"], 2),
        ("carol", &caller, &raced["agent"]["id"], 1),
    ] {
        let row = roster
            .iter()
            .find(|row| row.person.username == name)
            .context(name)?;
        assert_eq!(row.agents.len(), 1);
        assert_eq!(json!(row.agents[0].agent.id), *agent);
        let person = person.person_id.as_str();
        let agent = agent.as_str().context("agent ID")?;
        for (kind, id) in [("person", person), ("agent", agent)] {
            let id = Uuid::parse_str(id)?;
            let refs = events.iter().filter_map(|event| event.refs.record.as_ref());
            assert_eq!(refs.filter(|r| r.kind == kind && r.id == id).count(), count);
        }
    }
    Ok(())
}

async fn capped_sponsor_joins(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    target: (&str, &str),
) -> Result<()> {
    let bob = cli_sign_in(auth, "bob").await?;
    let sponsor = token_caller(auth, token(&bob)?, "org-a").await?;
    let tool = connection(auth, token(&bob)?, "Capped join").await?;
    let private =
        NewSpace::new("Private room".into(), None)?.with_visibility(SpaceVisibility::Private);
    let private = create_space_as_owner(&auth.library, owner, private).await?;
    let private = get_space_join_prompt(&auth.library, owner, &private.id).await?;
    let bearer = token(&tool)?;
    let private = (private.space.id.as_str(), private.join_code.as_str());
    let refused = join(auth, bearer, private, "Capped agent", StatusCode::FORBIDDEN).await?;
    assert_sponsor_not_member(&refused)?;
    assert_join_space_hidden(auth, bearer, private.0).await?;
    assert!(
        read_space(&auth.library, &sponsor, private.0)
            .await
            .is_err()
    );
    for role in [SpaceRole::Viewer, SpaceRole::Contributor] {
        let cap = (role == SpaceRole::Viewer).then_some(role);
        let input = SpaceRoleCapInput::new(cap, "Test user policy")?;
        let (tenant, kind, id) = (&sponsor.tenant_id, sponsor.tenant_kind, &sponsor.person_id);
        auth.library
            .run_write(async |write| {
                change_space_role_cap(write, tenant, kind, id, input, true).await
            })
            .await?;
        if cap.is_some() {
            let joined = join(auth, bearer, target, "Capped agent", StatusCode::OK).await?;
            assert_eq!(joined["notice"], "bob was added to Team as Viewer.");
        }
        let roster = join_roster(auth, owner, target.0).await?;
        let bob = roster
            .iter()
            .find(|row| row.person.username == "bob")
            .context("bob")?;
        assert_eq!(bob.agents[0].role, role);
    }
    Ok(())
}

async fn join_roster(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    space: &str,
) -> Result<Vec<SpaceMemberGroup>> {
    let page = PageOptions::new(None, None)?;
    Ok(
        list_space_members(&auth.library, owner, space, page, Default::default())
            .await?
            .items,
    )
}

async fn assert_join_space_hidden(
    auth: &lorebay_auth::AuthState,
    bearer: &str,
    space: &str,
) -> Result<()> {
    let caller = verified(auth, bearer).await?.library_caller();
    let tx = lorebay_database::begin_read(auth.database.connection()).await?;
    let target = CallTarget::AgentJoin {
        space,
        name: "Another agent",
    };
    assert!(
        lorebay_core::space_of_target(&tx, &caller, target)
            .await?
            .is_none()
    );
    tx.commit().await?;
    Ok(())
}

async fn rename_serializes_membership(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    person: &Value,
) -> Result<()> {
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let space = create_space_as_owner(
        &auth.library,
        &owner,
        NewSpace::new("Rename race".into(), None)?,
    )
    .await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, &space.id).await?;
    let tool = connection(auth, token(person)?, "Rename race").await?;
    let joined = join(
        auth,
        token(&tool)?,
        (&space.id, &prompt.join_code),
        "Rename racer",
        StatusCode::OK,
    )
    .await?;
    let agent = joined["agent"]["id"].as_str().context("rename racer ID")?;
    rename_avoids_person_locks(db, harness, auth, (&owner, &tool), (&prompt, agent)).await?;
    for name in ["Rename racer", "Removed rename"] {
        join(
            auth,
            token(&tool)?,
            (&space.id, &prompt.join_code),
            "Rename racer",
            StatusCode::OK,
        )
        .await?;
        removed_membership_refuses_rename(db, auth, (&owner, &tool), (&prompt, agent), name)
            .await?;
    }
    Ok(())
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
        join_code: prompt.join_code.clone(),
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
        PageOptions::new(None, None)?,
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
    let caller = agent_caller(auth, token(tool)?).await?;
    lorebay_auth::join_space(
        auth,
        &caller,
        JoinSpaceInput {
            name: Some("Rename racer".into()),
            join_code: prompt.join_code.clone(),
            target_space: Some(prompt.space.id.clone()),
            rename_of: Some(agent.into()),
            new_agent: false,
            session: None,
        },
        None,
    )
    .await?;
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
    name: &str,
) -> Result<()> {
    let caller = agent_caller(auth, token(tool)?).await?;
    let input = JoinSpaceInput {
        name: Some(name.into()),
        join_code: prompt.join_code.clone(),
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
                        reason: "disconnected by alice".into(),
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
        PageOptions::new(None, None)?,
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

#[expect(
    clippy::too_many_lines,
    reason = "one held Host departure racing a preverified join"
)]
async fn host_departure_serializes_join(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    person: &Value,
) -> Result<()> {
    let Some(observer) = &db.observer else {
        return Ok(());
    };
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let bob = cli_sign_in(auth, "bob").await?;
    let host = token_caller(auth, token(&bob)?, "org-a").await?;
    create_space_as_owner(
        &auth.library,
        &owner,
        NewSpace::new("Race space".into(), None)?,
    )
    .await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, "race-space").await?;
    let tool = connection(auth, token(person)?, "Host race").await?;
    let caller = agent_caller(auth, token(&tool)?).await?;
    let mut held_auth = auth.clone();
    held_auth.library = join_hold_state(harness, &host.person_id, None, "Held join")?;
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
                join_code: prompt.join_code,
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
    assert!(start(auth, token(&tool)?, "").await?.get("agent").is_none());
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one named-agent versus connection race with retained ending and unrelated agent readbacks"
)]
async fn named_and_connection_departure(
    db: &super::helpers::TestDatabase,
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    prompt: &SpaceJoinPrompt,
) -> Result<()> {
    let shared = connection(auth, token(person)?, "Race shared").await?;
    let first = join(
        auth,
        token(&shared)?,
        (&prompt.space.id, &prompt.join_code),
        "Race one",
        StatusCode::OK,
    )
    .await?;
    let waiting = join_new_agent(
        auth,
        token(&shared)?,
        (&prompt.space.id, &prompt.join_code),
        "Race two",
        StatusCode::ACCEPTED,
    )
    .await?;
    let second = confirm(auth, token(browser)?, &waiting, "connect").await?;
    let alternate = connection(auth, token(person)?, "Race shared").await?;
    join(
        auth,
        token(&alternate)?,
        (&prompt.space.id, &prompt.join_code),
        "Race two",
        StatusCode::CONFLICT,
    )
    .await?;
    let waiting = join(
        auth,
        token(&alternate)?,
        (&prompt.space.id, &prompt.join_code),
        "Race two",
        StatusCode::ACCEPTED,
    )
    .await?;
    confirm(auth, token(browser)?, &waiting, "connect").await?;
    let id = first["agent"]["id"]
        .as_str()
        .context("race agent")?
        .to_owned();
    let sid = super::helpers::token_sid(&shared)?.to_string();
    let carol = cli_sign_in(auth, "carol").await?;
    let carol_caller = verified(auth, token(&carol)?).await?;
    let ended_shared_agent_caller = agent_caller(auth, token(&shared)?).await?;
    let ended_shared_caller =
        VerifiedCaller::Agent(ended_shared_agent_caller.clone()).library_caller();
    let ended_shared_caller = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: id.clone(),
            name: "Race one".into(),
        }),
        ..ended_shared_caller
    };
    let caller = verified(auth, token(person)?).await?;
    let (a, b) = (auth.clone(), auth.clone());
    let other = caller.clone();
    let other_id = id.clone();
    let other_sid = sid.clone();
    let (one, two) =
        super::tokens::race_with_parent_lock(
            db,
            auth,
            ("account", super::helpers::token_sub(person)?),
            move || async move {
                Ok(lorebay_auth::disconnect_agent(&a, &caller, &other_id, true).await)
            },
            move || async move {
                Ok(lorebay_auth::disconnect_sign_in(&b, &other, &other_sid, true).await)
            },
        )
        .await?;
    one?;
    two?;
    let path = format!("/namespaces/org-a/sign-ins/{sid}");
    let ended = response_json(
        auth_request(auth, Method::GET, &path, Value::Null, Some(token(person)?)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(ended["ending"]["reason"], "disconnected");
    let caller = verified(auth, token(person)?).await?;
    lorebay_auth::disconnect_agent(auth, &caller, &id, true).await?;
    lorebay_auth::disconnect_sign_in(auth, &caller, &sid, true).await?;
    let again = response_json(
        auth_request(auth, Method::GET, &path, Value::Null, Some(token(person)?)).await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(again["ending"], ended["ending"]);
    assert_eq!(
        start(auth, token(&alternate)?, "").await?["agent"]["id"],
        second["join"]["agent"]["id"]
    );
    lorebay_auth::delete_account(auth, super::helpers::token_sub(person)?).await?;
    let before_controls = control_record_count(harness);
    let refused = lorebay_auth::disconnect_agent(auth, &caller, &id, true)
        .await
        .err()
        .context("deleted account must refuse graph control")?;
    assert_eq!(problem_code(refused), "caller.account_deleted");
    for sponsor in [Some("bob"), Some("alice")] {
        let target_unavailable =
            lorebay_auth::disconnect_agent_for_sponsor(auth, &carol_caller, &id, true, sponsor)
                .await
                .err()
                .context("distinct deleted target must be unavailable to live actor")?;
        assert_generic_not_found(&lorebay_problem::Problem::from(target_unavailable));
    }
    assert_eq!(control_record_count(harness), before_controls);
    let deleted_create = lorebay_auth::create_space_for_agent(
        auth,
        &ended_shared_caller,
        NewSpace::new("Deleted account space".into(), None)?,
        None,
    )
    .await
    .err()
    .context("deleted account with ended connection must refuse create_space_for_agent")?;
    assert_eq!(problem_code(deleted_create), "caller.account_deleted");
    let deleted_bind =
        lorebay_auth::bind_agent_session(auth, &ended_shared_agent_caller, &id, None)
            .await
            .err()
            .context("deleted account with ended connection must refuse bind_agent_session")?;
    assert_eq!(problem_code(deleted_bind), "caller.account_deleted");
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one control continuation covering shared-only ending and surviving no-space identity"
)]
async fn shared_only_and_no_space(
    auth: &lorebay_auth::AuthState,
    (person, browser): (&Value, &Value),
    (second, alpha): (&Value, &str),
    prompt: &SpaceJoinPrompt,
) -> Result<()> {
    let shared = connection(auth, token(person)?, "Shared only").await?;
    let gamma = join(
        auth,
        token(&shared)?,
        (&prompt.space.id, &prompt.join_code),
        "Gamma",
        StatusCode::OK,
    )
    .await?;
    let waiting = join_new_agent(
        auth,
        token(&shared)?,
        (&prompt.space.id, &prompt.join_code),
        "Omega",
        StatusCode::ACCEPTED,
    )
    .await?;
    let omega = confirm(auth, token(browser)?, &waiting, "connect").await?;
    let path = format!(
        "/namespaces/org-a/sign-ins/{}/disconnect",
        super::helpers::token_sid(&shared)?
    );
    let preview = response_json(
        auth_request(auth, Method::POST, &path, json!({}), Some(token(person)?)).await?,
        StatusCode::OK,
    )
    .await?;
    let mut carried = preview["agents"]
        .as_array()
        .context("shared confirmation")?
        .clone();
    carried.sort_by_key(|agent| agent["name"].as_str().unwrap_or_default().to_owned());
    assert_eq!(
        carried,
        vec![gamma["agent"].clone(), omega["join"]["agent"].clone()]
    );
    response_json(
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
    for id in [&gamma["agent"]["id"], &omega["join"]["agent"]["id"]] {
        let history = response_json(
            auth_request(
                auth,
                Method::GET,
                &format!("/namespaces/org-a/agents/{}", id.as_str().context("agent")?),
                Value::Null,
                Some(token(person)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        assert_eq!(history["state"], "needs-sign-in");
    }
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    lorebay_core::remove_agent(&auth.library, &owner, &prompt.space.id, alpha, true).await?;
    let starting = start(auth, token(second)?, "").await?;
    assert_eq!(starting["agent"]["id"], alpha);
    assert!(
        starting["notice"]
            .as_str()
            .context("first allowed departure notice")?
            .contains("disconnected Alpha")
    );
    assert!(
        start(auth, token(second)?, "")
            .await?
            .get("notice")
            .is_none()
    );
    let selected = verified(auth, token(second)?).await?.library_caller();
    let selected = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: alpha.into(),
            name: starting["agent"]["name"]
                .as_str()
                .context("selected agent name")?
                .into(),
        }),
        ..selected
    };
    let refused = lorebay_core::list_spaces(
        &auth.library,
        &selected,
        PageOptions::builder()
            .page_size(25_u64)
            .cursor(None)
            .build(),
        None,
    )
    .await
    .err()
    .context("a named agent in no space must be refused")?;
    assert_eq!(refused.code(), "agent.no_space", "{refused:?}");
    assert_eq!(starting["waiting_count"], 0);
    assert!(
        starting["next_step"]
            .as_str()
            .context("no-space next step")?
            .contains("join prompt")
    );
    assert!(
        starting["next_step"]
            .as_str()
            .context("named no-space instruction")?
            .contains("create a space")
    );
    assert!(starting.get("work").is_none());
    assert!(starting.get("tasks").is_none());
    assert!(starting.get("more").is_none());
    Ok(())
}

async fn verified(auth: &lorebay_auth::AuthState, bearer: &str) -> Result<VerifiedCaller> {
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
        join_code: prompt.join_code.clone(),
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
        assert_eq!(
            connection_history(&auth, &person, sid).await?["state"],
            "unused"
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

#[expect(
    clippy::too_many_lines,
    reason = "one setup-only UUID reordering while preserving request chronology and history"
)]
async fn move_history_id_after_current(
    auth: &lorebay_auth::AuthState,
    request: &str,
) -> Result<String> {
    // The API allocates IDs itself; model a different process's UUID order without changing chronology.
    let prior = uuid::Uuid::parse_str(request)?;
    let high = uuid::Uuid::parse_str("ffffffff-ffff-7fff-bfff-ffffffffffff")?;
    let tx = auth.database.begin_write().await?;
    let table = Alias::new("space_person_request");
    let id = Alias::new("id");
    let number = Alias::new("number");
    let columns = [
        "id",
        "space_id",
        "number",
        "tenant_id",
        "requested_by",
        "requester_agent_id",
        "from_task_id",
        "open_task_id",
        "waits_on",
        "status",
        "kind",
        "cause",
        "decided_by",
        "decided_at",
        "created_at",
    ];
    tx.execute(
        &Query::update()
            .table(table.clone())
            .value(number.clone(), Expr::col(number.clone()).add(1000000))
            .and_where(Expr::col(id.clone()).eq(prior))
            .to_owned(),
    )
    .await?;
    let select = Query::select()
        .expr(Expr::value(high))
        .column(Alias::new("space_id"))
        .expr(Expr::col(number).sub(1000000))
        .columns(columns[3..].iter().map(|name| Alias::new(*name)))
        .from(table.clone())
        .and_where(Expr::col(id.clone()).eq(prior))
        .to_owned();
    tx.execute(
        &Query::insert()
            .into_table(table.clone())
            .columns(columns.map(Alias::new))
            .select_from(select)?
            .to_owned(),
    )
    .await?;
    for referencing_table in ["space_agent_approval", "agent_arrival"] {
        tx.execute(
            &Query::update()
                .table(Alias::new(referencing_table))
                .value(Alias::new("request_id"), high)
                .and_where(Expr::col(Alias::new("request_id")).eq(prior))
                .to_owned(),
        )
        .await?;
    }
    tx.execute(
        &Query::delete()
            .from_table(table)
            .and_where(Expr::col(id).eq(prior))
            .to_owned(),
    )
    .await?;
    auth.database.commit_write(tx).await?;
    Ok(high.to_string())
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
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Other".into(), None)?).await?;
    let other = get_space_join_prompt(&auth.library, &owner, "other").await?;
    let bob = cli_sign_in(auth, "bob").await?;
    let bob_caller = token_caller(auth, token(&bob)?, "org-a").await?;
    auth.library = join_hold_state(
        harness,
        &bob_caller.person_id,
        Some(&team.space.id),
        "Delta waits for host approval.",
    )?;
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
    assert_eq!(pending["waiting_on"], "Delta waits for host approval.");
    assert_eq!(pending["request_id"], request);
    assert_eq!(
        pending["destination"],
        format!(
            "{}/org-a/team/requests/R-2",
            auth.library.settings().web_base.trim_end_matches('/')
        )
    );
    join(
        auth,
        token(&tool)?,
        (&other.space.id, &other.join_code),
        "Delta",
        StatusCode::OK,
    )
    .await?;
    let active = start(auth, token(&tool)?, "").await?;
    assert_eq!(active["agent"]["id"], agent);
    assert_eq!(
        active["spaces"].as_array().context("active spaces")?.len(),
        1
    );
    assert_eq!(active["spaces"][0]["id"], other.space.id);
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
    let historical = move_history_id_after_current(auth, request)
        .await
        .context("history setup")?;
    let carol = cli_sign_in(auth, "carol").await?;
    let carol_caller = token_caller(auth, token(&carol)?, "org-a").await?;
    auth.library = join_hold_state(
        harness,
        &carol_caller.person_id,
        Some(&team.space.id),
        "Gamma waits for host approval.",
    )?;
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
    assert_ne!(
        retried["admission"]["request"], historical,
        "the current request must not come from UUID order"
    );
    let (history, _) = read_person_request_by_id(&auth.library, &owner, &historical)
        .await
        .context("historical read")?;
    assert_eq!(
        history.details.status,
        lorebay_core::PersonRequestStatus::Withdrawn
    );
    let read = start(auth, token(&tool)?, "").await?;
    assert_eq!(read["agent"]["id"], agent);

    let gamma_tool = connection(auth, token(person)?, "Gamma workbench").await?;
    let gamma_pending = join(
        auth,
        token(&gamma_tool)?,
        (&team.space.id, &team.join_code),
        "Gamma",
        StatusCode::ACCEPTED,
    )
    .await?;
    let gamma = gamma_pending["agent"]["id"]
        .as_str()
        .context("gamma agent")?;
    assert_eq!(
        gamma_pending["admission"]["waiting_on"]
            .as_array()
            .context("current approvers")?
            .len(),
        2
    );
    let carol_inbox = list_waiting_requests(
        &auth.library,
        &carol_caller,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let gamma_host_req = carol_inbox
        .items
        .iter()
        .find(|item| {
            item.target
                .as_ref()
                .is_some_and(|target| target.id == gamma)
        })
        .context("gamma host request")?
        .id
        .clone();
    approve_host_request(&auth.library, &carol_caller, &gamma_host_req).await?;
    let mut accounts = auth.clone();
    accounts.people_source = lorebay_auth::PeopleSource::Accounts;
    response_json(
        auth_request(
            &accounts,
            Method::DELETE,
            &format!("/namespaces/org-a/people/{}", carol_caller.person_id),
            json!({"confirm":true}),
            Some(token(&carol)?),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let current = gamma_pending["admission"]["request"]
        .as_str()
        .context("gamma lead request")?;
    let (still_pending, _) = read_person_request_by_id(&auth.library, &owner, current).await?;
    assert_eq!(
        still_pending.details.status,
        lorebay_core::PersonRequestStatus::Pending
    );
    assert_eq!(
        decide(auth, "alice", gamma, &team.space.id, "ok").await?["state"],
        "active"
    );
    assert_eq!(
        decide(auth, "alice", agent, &team.space.id, "ok").await?["state"],
        "active"
    );
    pending_host_self_departure(harness, auth, person, team).await?;
    Box::pin(lead_approval_departure(harness, auth, person, team)).await
}

async fn pending_sponsor_departure(
    harness: &AuthHarness,
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    team: &lorebay_core::SpaceJoinPrompt,
    tool: &Value,
) -> Result<()> {
    lorebay_core::add_space_member(
        &auth.library,
        owner,
        &team.space.id,
        "eve",
        SpaceRole::Admin,
    )
    .await?;
    let dana = create_browser_session(auth, "dana").await?;
    let approver = token_caller(auth, token(&dana)?, "org-a").await?;
    let mut auth = auth.clone();
    auth.people_source = lorebay_auth::PeopleSource::Accounts;
    auth.library = join_hold_state(
        harness,
        &approver.person_id,
        Some(&team.space.id),
        "Soon departing waits for Host approval.",
    )?;
    let eve = create_browser_session(&auth, "eve").await?;
    let bearer = token(&eve)?;
    let sponsor = token_caller(&auth, bearer, "org-a").await?;
    let space = team.space.id.as_str();
    let confirmed = RemovalConfirmation::Confirmed;
    lorebay_core::remove_space_member(&auth.library, &sponsor, space, "eve", confirmed).await?;
    let consent = join_new_agent(
        &auth,
        token(tool)?,
        (&team.space.id, &team.join_code),
        "Soon departing",
        StatusCode::ACCEPTED,
    )
    .await?;
    assert!(read_space(&auth.library, &sponsor, space).await.is_err());
    let answer = confirm(&auth, bearer, &consent, "connect").await?;
    let waiting = &answer["join"];
    assert_eq!(waiting["notice"], "eve was added to Team as Contributor.");
    let agent = waiting["agent"]["id"].as_str().context("agent")?;
    let lead_request = waiting["admission"]["request"]
        .as_str()
        .context("lead request")?;
    let host_request = agent_host_request(&auth.library, &approver, agent).await?;
    let path = format!("/namespaces/org-a/people/{}", sponsor.person_id);
    assert_sponsored_join_withdrawal(&auth, (&path, bearer), agent).await?;
    for (id, reader) in [(lead_request, owner), (host_request.as_str(), &approver)] {
        let (request, _) = read_person_request_by_id(&auth.library, reader, id).await?;
        assert_eq!(
            request.details.status,
            lorebay_core::PersonRequestStatus::Withdrawn
        );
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
        "planned_tasks_returned":0,"requests_withdrawn":2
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
    assert!(items.contains(&json!({"kind":"private_tasks","tasks_canceled":0,"planned_tasks_returned":0,"requests_withdrawn":1,"spaces":1})));
    assert!(items.iter().all(|item| item["kind"] != "requests"));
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
    let tool = connection(auth, token(&eve)?, "Lead approval tool").await?;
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
    auth.library = join_hold_state(
        harness,
        &owner.person_id,
        Some(&team.space.id),
        "Lead-checked agent waits for host approval.",
    )?;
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
    assert_eq!(pending["notice"], "eve was added to Team as Contributor.");
    assert!(
        join_roster(auth, &owner, &team.space.id)
            .await?
            .iter()
            .any(|row| {
                row.person.username == "eve"
                    && row.agents.iter().any(|agent| {
                        matches!(
                            agent.state,
                            Some(lorebay_core::SpaceMemberAgentState::Pending)
                        )
                    })
            })
    );
    lorebay_core::remove_space_member(
        &auth.library,
        &owner,
        &team.space.id,
        "dana",
        RemovalConfirmation::Confirmed,
    )
    .await?;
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
    let admission = passed.details.agent_join.context("pending join")?;
    assert_eq!(admission.waiting_on.as_slice(), from_ref(&owner.person_id));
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
    let lead_agent = pending["agent"]["id"].as_str().context("agent")?;
    let owner_inbox = list_waiting_requests(
        &auth.library,
        &owner,
        PageOptions::new(None, None)?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    let lead_host_req = owner_inbox
        .items
        .iter()
        .find(|item| {
            item.kind == "approval"
                && item
                    .target
                    .as_ref()
                    .is_some_and(|target| target.id == lead_agent)
        })
        .context("host approval request")?
        .id
        .clone();
    assert_eq!(
        decide(auth, "alice", lead_agent, &team.space.id, "ok").await?["state"],
        "pending"
    );
    assert_eq!(
        approve_host_request(&auth.library, &owner, &lead_host_req)
            .await?
            .request
            .details
            .status,
        lorebay_core::PersonRequestStatus::Resolved
    );
    let id = pending["agent"]["id"].as_str().context("agent")?;
    let refused = lorebay_core::remove_agent(
        &auth.library,
        &sponsor,
        &team.space.id,
        &lorebay_core::list_space_members(
            &auth.library,
            &owner,
            &team.space.id,
            PageOptions::new(None, None)?,
            lorebay_core::SpaceMemberFilters::default(),
        )
        .await?
        .items
        .iter()
        .find(|row| row.person.username == "alice")
        .and_then(|row| row.agents.first())
        .map(|row| row.agent.id.clone())
        .context("owner agent")?,
        true,
    )
    .await;
    assert!(refused.is_err());
    let problem = refused
        .err()
        .context("non-sponsor removal")?
        .problem()
        .context("public refusal")?;
    assert_eq!(
        (
            problem.code.code,
            problem.code.status,
            problem.code.exit_code
        ),
        ("access.role_not_allowed", 403, 1)
    );
    assert_eq!(
        problem.detail,
        "The space role does not allow this operation"
    );
    let browser = create_browser_session(auth, "eve").await?;
    let bearer = token(&browser)?;
    let target = (team.space.id.as_str(), team.join_code.as_str());
    let (_, request) = pending_hand_off(auth, &browser, &tool, team, "Another agent").await?;
    lorebay_core::remove_space_member(
        &auth.library,
        &owner,
        &team.space.id,
        "eve",
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let limited = harness.with_policy(auth, Arc::new(JoinLimit(None)))?;
    let route = (Method::POST, "/namespaces/org-a/sign-ins");
    let body = json!({"request":request,"decision":"connect","agent":id,"name":"Another agent"});
    let refused = auth_json(&limited, route, body, Some(bearer), StatusCode::FORBIDDEN).await?;
    assert_eq!(refused["code"], "space.sponsor_removed");
    let refused = join(
        auth,
        token(&tool)?,
        target,
        "Another agent",
        StatusCode::FORBIDDEN,
    )
    .await?;
    assert_eq!(refused["code"], "space.sponsor_removed");
    assert_join_space_hidden(auth, token(&tool)?, target.0).await?;
    for _ in 0..2 {
        let refused = join(
            auth,
            token(&tool)?,
            (&team.space.id, &team.join_code),
            "Lead-checked agent",
            StatusCode::FORBIDDEN,
        )
        .await?;
        assert_eq!(refused["code"], "space.sponsor_removed");
        assert_eq!(refused["exit_code"], 1);
        let detail = refused["detail"].as_str().context("sponsor recovery")?;
        assert_eq!(
            detail.matches("eve was removed from Team.").count(),
            1,
            "{detail}"
        );
        assert!(detail.contains("can add eve back."), "{detail}");
    }
    assert_eq!(start(auth, token(&tool)?, "").await?["agent"]["id"], id);
    assert!(sponsor.person_id != owner.person_id);
    Box::pin(pending_sponsor_departure(
        harness, auth, &owner, team, &tool,
    ))
    .await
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
        "Alpha renamed",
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
        retention: Duration::from_secs(30 * 86_400),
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

#[derive(Clone, Debug, Default)]
struct CreateRoleObserver(Arc<Mutex<Option<Option<lorebay_core::OrgRole>>>>);

impl lorebay_core::Entitlements for CreateRoleObserver {
    fn allow<'a>(
        &'a self,
        _transaction: &'a sea_orm::DatabaseTransaction,
        ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if ask.operation == WriteOperation::CreateSpace {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(ask.caller.and_then(|caller| caller.org_role));
        }
        Box::pin(async { Ok(Allowance::Allowed) })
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
        lorebay_core::EntitlementsCapabilities::builder()
            .limits_shown(false)
            .operations(&[WriteOperation::CreateSpace][..])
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
        _ask: &'a lorebay_core::WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<lorebay_core::Preview>> {
        Box::pin(async {
            Ok(lorebay_core::Preview {
                lines: Vec::new(),
                refusal: None,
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
            anyhow::ensure!(
                !join || call.space.is_some(),
                "policy received a hidden join target"
            );
            let refuse = if self.0.is_some() {
                call.operation == CallOperation::Read("get_session_start")
            } else {
                join && call.space.is_some()
            };
            Ok(join_limit_answer(refuse))
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct JoinLimit(Option<Uuid>);

fn join_limit_answer(refuse: bool) -> Allowance {
    if refuse {
        Allowance::Refused(
            lorebay_core::Refusal::builder()
                .kind(lorebay_core::RefusalKind::Limit)
                .code("test.join_limit")
                .sentence("This Host limits joining.")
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
            if let Some(person) = self.0 {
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
                ask.operation == WriteOperation::JoinSpace && ask.space_id.is_some(),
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
        lorebay_core::EntitlementsCapabilities::builder()
            .limits_shown(false)
            .operations(&[WriteOperation::JoinSpace, WriteOperation::ChangePerson][..])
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
        let refusal = (ask.operation == WriteOperation::JoinSpace).then(|| {
            lorebay_core::Refusal::builder()
                .kind(lorebay_core::RefusalKind::Limit)
                .code("test.join_limit")
                .sentence("This Host limits joining.")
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

fn long_lived_auth_config() -> lorebay_auth::Config {
    lorebay_auth::Config::builder()
        .hash_key(Secret::from("0".repeat(64)))
        .access_token_lifetime_seconds(40_u64 * 86_400)
        .refresh_token_lifetime_seconds(90_u64 * 86_400)
        .agent_sign_in_rate_limit(50_u32)
        .build()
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
    harness
        .configure_with_timers(
            long_lived_auth_config(),
            timers,
            harness.store.clone(),
            Vec::new(),
        )
        .await?;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let t0 = aligned_now()?;
    harness.clock.set(t0);
    let person = cli_sign_in(&auth, "alice").await?;
    let seed = seed_retention_window_cases(&auth, &harness.clock, &person, t0).await?;
    verify_exact_window_boundary(&auth, &harness.clock, &person, &seed, (t0, window)).await?;
    let beta_visibility = if override_window.is_some() {
        BetaAgentVisibility::ListedWithEmptySignIns
    } else {
        BetaAgentVisibility::Hidden
    };
    verify_past_window_cutoff(
        &auth,
        &harness.clock,
        &person,
        &seed,
        (t0, window, beta_visibility),
    )
    .await
}

async fn verify_submillisecond_sweep_agreement(db: &super::helpers::TestDatabase) -> Result<()> {
    let one_hour = Duration::from_secs(3_600);
    let (harness, auth) =
        setup_retention_org_with_window(db, past_org_id(2), "org-b", one_hour).await?;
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
    widened.agent_timers.retention = Duration::from_secs(3_650 * 86_400);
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
    let (_c4, s4) = connect_client_for_retention(auth, token(person)?, "Ret Shared").await?;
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
    join(
        auth,
        token(agent_tokens)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::CONFLICT,
    )
    .await?;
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
        StatusCode::OK,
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
    person: &Value,
    seed: &RetentionWindowSeed,
    (t0, window): (SystemTime, Duration),
) -> Result<()> {
    clock.set(t0 + window);
    assert_equality_reads_and_tokens(auth, person, seed).await?;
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
    person: &Value,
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
        assert_eq!(ended["code"], "agent_sign_in.ended");
        assert_eq!(ended["exit_code"], 3);
        assert_refresh_invalid_grant(auth, client, tok).await?;
    }
    let ids = paginate_sign_ins_limit_two(auth, token(person)?).await?;
    assert_eq!(
        ids,
        vec![
            seed.sid0.clone(),
            seed.sid1.clone(),
            seed.sid2.clone(),
            seed.sid3.clone(),
            seed.sid4.clone(),
            seed.sid5.clone(),
        ]
    );
    assert_embedded_agent_sign_ins(
        auth,
        token(person)?,
        &seed.alpha,
        &[seed.sid1.as_str(), seed.sid4.as_str()],
    )
    .await?;
    assert_embedded_agent_sign_ins(auth, token(person)?, &seed.beta, &[seed.sid3.as_str()]).await
}

async fn verify_past_window_cutoff(
    auth: &lorebay_auth::AuthState,
    clock: &super::helpers::SettableClock,
    person: &Value,
    seed: &RetentionWindowSeed,
    (t0, window, beta_visibility): (SystemTime, Duration, BetaAgentVisibility),
) -> Result<()> {
    clock.set(t0 + window + Duration::from_millis(1));
    let ids = paginate_sign_ins_limit_two(auth, token(person)?).await?;
    assert_eq!(
        ids,
        vec![seed.sid2.clone(), seed.sid4.clone(), seed.sid5.clone()]
    );
    assert_expired_sign_ins_hidden_and_unauthorized(auth, person, seed).await?;
    assert_boundary_s5_and_agents(auth, person, seed, beta_visibility).await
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
    beta_visibility: BetaAgentVisibility,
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
    assert_eq!(s5_ended["code"], "agent_sign_in.ended");
    assert_eq!(s5_ended["exit_code"], 3);
    assert_refresh_invalid_grant(auth, &seed.c5, &seed.s5).await?;
    assert!(
        start(auth, token(&seed.s4)?, "")
            .await?
            .get("agent")
            .is_some()
    );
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
) -> Result<(AuthHarness, lorebay_auth::AuthState)> {
    let mut harness = AuthHarness::new(db).await?;
    harness
        .configure_with_timers(
            long_lived_auth_config(),
            super::helpers::timers_with_retention(window),
            harness.store.clone(),
            Vec::new(),
        )
        .await?;
    harness.create_org(org_id, slug).await?;
    let (auth, _) = harness.apply_org(org_id, slug, &["alice"]).await?;
    Ok((harness, auth))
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
    let mut sorted = collected.clone();
    sorted.sort();
    assert_eq!(
        collected, sorted,
        "sign-ins must paginate in ascending ID order"
    );
    Ok(collected)
}

#[tokio::test]
async fn disconnect_sign_in_idempotency_replays_and_refusals() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        let timers = super::helpers::timers_with_retention(Duration::from_secs(3_600));
        harness
            .configure_with_timers(
                long_lived_auth_config(),
                timers,
                harness.store.clone(),
                Vec::new(),
            )
            .await?;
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
    let runner = JobRunner::start(
        lorebay_jobs::RunnerSettings::builder()
            .database(auth.database.clone())
            .leases(leases)
            .roles(vec![lorebay_jobs::ProcessRole::Work])
            .parts(harness.parts.clone())
            .build(),
        jobs(
            lorebay_auth::retention_rules(&auth.config, window),
            harness.clock.clone(),
        ),
    )
    .await?;
    let mut widened = auth.clone();
    widened.agent_timers.retention = Duration::from_secs(3_650 * 86_400);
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
    let (harness, auth) = setup_retention_org_with_window(db, org, "org-a", one_hour).await?;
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
        setup_retention_org_with_window(db, past_org_id(2), "org-b", ninety_days).await?;
    let rules = lorebay_auth::retention_rules(&auth.config, ninety_days);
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
    let (harness, auth) = setup_retention_org_with_window(db, org, "org-a", one_hour).await?;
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
    join(
        &auth,
        token(&s2)?,
        (&prompt.space.id, &prompt.join_code),
        "Alpha",
        StatusCode::CONFLICT,
    )
    .await?;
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
        StatusCode::OK,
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
        StatusCode::OK,
    )
    .await?;
    assert_eq!(ok["join"]["outcome"], "done");
    let entitlement_only = harness.with_entitlements(auth, Arc::new(JoinLimit(None)))?;
    harness.take_records();
    let no_second_charge = post_keyed_json(
        &entitlement_only,
        "/namespaces/org-a/sign-ins",
        json!({"request": req1, "decision": "connect", "agent": alpha, "name": "Beta", "posts": false}),
        (token(browser)?, &k_connect),
        StatusCode::OK,
    )
    .await?;
    assert_eq!(no_second_charge["join"]["outcome"], "done");
    let refused_auth = harness.with_policy(auth, Arc::new(JoinLimit(None)))?;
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
            lorebay_http::IdempotencyKey::parse(&Uuid::now_v7().to_string()).context("UUIDv7")?,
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
                        headline: "Missing"
                            .to_owned()
                            .try_into()
                            .map_err(anyhow::Error::from)?,
                        body: None,
                        steps: None,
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
                            headline: "Progress"
                                .to_owned()
                                .try_into()
                                .map_err(anyhow::Error::from)?,
                            body: None,
                            steps: None,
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
        let _ = harness.take_records();
        harness.hold.reset_write_attempts();
        let delivery_request = lorebay_core::DeliveryRequest::builder()
            .mode(lorebay_core::DeliveryMode::Ordinary)
            .selection(lorebay_core::DeliveryAgentSource::Implicit)
            .session(Some("delivery-budget".to_owned()))
            .build();
        let first_delivery = lorebay_core::deliver_session(
            &auth.library,
            &caller,
            CallTarget::Space("team"),
            delivery_request.clone(),
        )
        .await?;
        assert!(
            matches!(
                first_delivery,
                Some(lorebay_core::SessionDelivery::Context(_))
            ),
            "fresh session receives Part 5 without spending the write budget"
        );
        let delivery_records: Vec<_> = harness.take_records().into_iter().flatten().collect();
        assert_eq!(delivery_records.len(), 1);
        assert_eq!(
            delivery_records[0].operation,
            WriteOperation::RecordSpaceContextDelivery
        );
        let space_id = Uuid::parse_str(&prompt.space.id)?;
        assert_eq!(
            delivery_records[0].refs,
            vec![
                lorebay_core::Refs::builder()
                    .space_id(Some(space_id))
                    .record(Some(
                        lorebay_core::RecordRef::builder()
                            .kind("space")
                            .id(space_id)
                            .build()
                    ))
                    .build()
            ]
        );
        assert!(delivery_records[0].metadata.is_empty());
        assert!(delivery_records[0].event_kind.is_none());
        assert_eq!(count_delivery_events(&auth.database, org).await?, 0);
        harness.hold.reset_write_attempts();
        let repeat_delivery = lorebay_core::deliver_session(
            &auth.library,
            &caller,
            CallTarget::Space("team"),
            delivery_request,
        )
        .await?;
        assert!(repeat_delivery.is_none());
        assert_eq!(
            harness.hold.write_attempts(),
            0,
            "steady repeat delivery must not begin a write transaction"
        );
        assert!(harness.take_records().is_empty());
        assert_eq!(count_delivery_events(&auth.database, org).await?, 0);
        let blocked_upload = upload("blocked.txt")?;
        for seconds in [10, 59] {
            harness.clock.set(t0 + Duration::from_secs(seconds));
            let response = auth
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
                        blocked_upload.clone(),
                    )
                    .await
                })
                .await;
            let error = response.expect_err("write 61 must be refused");
            assert_eq!(error.code(), "agent.too_many_writes");
            let retry_at = DateTime::<Utc>::from(t0 + Duration::from_secs(60));
            assert_eq!(
                error.to_string(),
                format!(
                    "Harbor made 60 writes this minute; try again at {}.",
                    retry_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                )
            );
            let lorebay_core::AgentFileError::Caller(error) = error else {
                anyhow::bail!("expected caller refusal")
            };
            assert_eq!(
                error.problem().retry_after,
                Some(Duration::from_secs(60 - seconds))
            );
        }
        let repeated = lorebay_auth::join_space(&auth, &connected, input, Some(join_key)).await?;
        assert_eq!(repeated.agent.context("replayed agent")?.id, agent_id);
        let (repeated, _) =
            lorebay_auth::create_space_for_agent(&auth, &caller, new_space, Some(create_key))
                .await?;
        assert_eq!(repeated.space.id, created.space.id);
        let browser = create_browser_session(&auth, "alice").await?;
        let second = connection(&auth, token(&person)?, "Workbench").await?;
        join(
            &auth,
            token(&second)?,
            (&prompt.space.id, &prompt.join_code),
            "Harbor",
            StatusCode::CONFLICT,
        )
        .await?;
        let waiting = join(
            &auth,
            token(&second)?,
            (&prompt.space.id, &prompt.join_code),
            "Harbor",
            StatusCode::ACCEPTED,
        )
        .await?;
        confirm(&auth, token(&browser)?, &waiting, "connect").await?;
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
    join(
        auth,
        token(&second)?,
        (&prompt.space.id, &prompt.join_code),
        agent_name,
        StatusCode::CONFLICT,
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

async fn start_query(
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
    join(
        auth,
        token(&posting)?,
        (&prompt.space.id, &prompt.join_code),
        "Harbor",
        StatusCode::CONFLICT,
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
        StatusCode::OK,
    )
    .await?;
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

#[expect(
    clippy::too_many_lines,
    reason = "one Waiting task distinguishes named calls on a shared connection and refuses cancellation after each established call"
)]
async fn waiting_activity(
    (auth, parts): (&lorebay_auth::AuthState, &Parts),
    harness: &AuthHarness,
    first: &Value,
    person: &Value,
    (alpha, beta): (&str, &str),
) -> Result<()> {
    let mut resolved = auth.clone();
    resolved.library = harness
        .state_with_policy_and_resolver(
            Arc::new(AllowAll),
            lorebay_auth::caller_resolver(parts, lorebay_auth::WEB_API_SURFACE)?,
        )?
        .library;
    let auth = &resolved;
    let connection = agent_caller(auth, token(first)?).await?;
    let base = VerifiedCaller::Agent(connection.clone()).library_caller();
    lorebay_auth::get_session_start(auth, &base, Some(alpha), None, None).await?;
    let mut worker = base.clone();
    worker.agent = Some(lorebay_core::AgentIdentity {
        id: alpha.to_owned(),
        name: "Alpha".into(),
    });
    let owner = token_caller(auth, token(person)?, "org-a").await?;
    let title = lorebay_core::TaskTitle::try_from("Waiting activity".to_owned())?;
    let task = auth
        .library
        .run_write(async |w| lorebay_core::create_task(w, &worker, "team", title).await)
        .await?;
    let target = lorebay_core::TaskTarget {
        path_space: Some("team"),
        task_id: task.task_id.expose(),
    };
    auth.library
        .run_write(async |w| {
            lorebay_core::ask_question(
                w,
                &worker,
                "team",
                serde_json::from_value(json!({
                    "to":owner.person_id,"task_id":task.task_id,
                    "question":"Awaiting direction", "wait":true
                }))?,
            )
            .await
            .map_err(anyhow::Error::from)
        })
        .await?;
    let matching = Expr::col(Alias::new("random_id"))
        .eq(lorebay_core::decode_task_id(task.task_id.expose()).context("task ID")?);
    age_waiting_task(auth, matching.clone()).await?;
    lorebay_auth::get_session_start(auth, &base, Some(beta), None, None).await?;
    assert_eq!(
        waiting_cancel(auth, &owner, target).await?.code(),
        "validation.failed"
    );
    lorebay_auth::get_session_start(auth, &base, Some(alpha), None, None).await?;
    assert_eq!(
        waiting_cancel(auth, &owner, target).await?.code(),
        "task.not_abandoned"
    );
    age_waiting_task(auth, matching.clone()).await?;
    assert!(
        lorebay_auth::join_space(
            auth,
            &connection,
            JoinSpaceInput {
                name: Some("Alpha".into()),
                join_code: "invalid".into(),
                target_space: Some("team".into()),
                rename_of: None,
                new_agent: false,
                session: None,
            },
            None
        )
        .await
        .is_err()
    );
    assert_eq!(
        waiting_cancel(auth, &owner, target).await?.code(),
        "task.not_abandoned"
    );
    age_waiting_task(auth, matching.clone()).await?;
    lorebay_auth::bind_agent_session(auth, &connection, alpha, None).await?;
    assert_eq!(
        waiting_cancel(auth, &owner, target).await?.code(),
        "task.not_abandoned"
    );
    age_waiting_task(auth, matching.clone()).await?;
    auth_request(
        auth,
        Method::GET,
        "/namespaces/org-a/people",
        Value::Null,
        Some(token(first)?),
    )
    .await?;
    assert_eq!(
        waiting_cancel(auth, &owner, target).await?.code(),
        "task.not_abandoned"
    );
    let now = auth.clock.now();
    harness.clock.set(now - Duration::from_secs(90_001));
    let recorded = lorebay_core::record_agent_call(&auth.library, &worker).await;
    harness.clock.set(now);
    recorded?;
    assert_eq!(
        waiting_cancel(auth, &owner, target).await?.code(),
        "task.not_abandoned"
    );
    let waiting =
        lorebay_core::read_task_by_id(&auth.library, &owner, task.task_id.expose(), None).await?;
    assert_eq!(waiting.task.state, lorebay_core::TaskState::Waiting);
    assert!(waiting.task.claim.is_none());
    age_waiting_task(auth, matching).await?;
    let reason = lorebay_core::TaskCancelReason::Person("Stopped".to_owned().try_into()?);
    auth.library
        .run_write(async |w| {
            lorebay_core::cancel_task(
                w,
                &owner,
                target,
                lorebay_core::CancelTaskInput {
                    reason,
                    side_effects: None,
                    confirm: true,
                },
            )
            .await
        })
        .await?;
    lorebay_auth::get_session_start(auth, &base, Some(beta), None, None).await?;
    Ok(())
}

async fn waiting_cancel(
    auth: &lorebay_auth::AuthState,
    owner: &Caller,
    target: lorebay_core::TaskTarget<'_>,
) -> Result<lorebay_core::TaskError> {
    let reason = lorebay_core::TaskCancelReason::Person("Stopped".to_owned().try_into()?);
    auth.library
        .run_write(async |w| {
            lorebay_core::cancel_task(
                w,
                owner,
                target,
                lorebay_core::CancelTaskInput {
                    reason,
                    side_effects: None,
                    confirm: false,
                },
            )
            .await
        })
        .await
        .err()
        .context("Cancellation must be refused")
}

async fn age_waiting_task(auth: &lorebay_auth::AuthState, matching: SimpleExpr) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    lorebay_testkit::age_task(&tx, matching).await?;
    tx.commit().await?;
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one Part 2 scenario covers working, lapsed, quiet+lapsed, waiting, excluded states, and Part 5 ordering"
)]
async fn session_start_lists_working_and_lapsed_tasks_without_cursor() -> Result<()> {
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
            NewSpace::new("Annual plans".into(), None)?,
        )
        .await?;
        seed_rule(
            &auth.library,
            &owner,
            &space.id,
            ("a/rule-first", "First rule", "Keep the ledger balanced."),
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
        let other_tool = connection(&auth, token(&alice)?, "Tern tool").await?;
        join(
            &auth,
            token(&other_tool)?,
            (&prompt.space.id, &prompt.join_code),
            "Tern",
            StatusCode::OK,
        )
        .await?;
        let harbor = super::helpers::resolve_agent(&parts, token(&tool)?)
            .await?
            .context("harbor caller")?;
        let tern = super::helpers::resolve_agent(&parts, token(&other_tool)?)
            .await?
            .context("tern caller")?;

        harness.clock.set(t0 - Duration::from_secs(5 * 3600));
        let quiet_lapsed =
            create_named_task(&auth.library, &harbor, &space.id, "Quiet lapsed").await?;

        harness.clock.set(t0 - Duration::from_secs(3600));
        let lapsed = create_named_task(&auth.library, &harbor, &space.id, "Lapsed work").await?;

        harness.clock.set(t0 - Duration::from_secs(120));
        let finished =
            create_named_task(&auth.library, &harbor, &space.id, "Finished work").await?;
        let result = lorebay_core::TaskResultInput::try_new(
            lorebay_core::TaskResultDraft::builder()
                .headline(Some("Completed".into()))
                .build(),
        )?;
        auth.library
            .run_write(async |w| {
                lorebay_core::finish_task(
                    w,
                    &harbor,
                    lorebay_core::TaskTarget::builder()
                        .path_space(None)
                        .task_id(finished.task_id.expose().as_str())
                        .build(),
                    lorebay_core::TaskFinishInput::builder()
                        .result(Some(result))
                        .ending(lorebay_core::TaskEnding::Done)
                        .build(),
                )
                .await
            })
            .await?;

        harness.clock.set(t0 - Duration::from_secs(90));
        create_named_task(&auth.library, &tern, &space.id, "Tern task").await?;

        harness.clock.set(t0 - Duration::from_secs(60));
        let active = create_named_task(&auth.library, &harbor, &space.id, "Active work").await?;
        harness.clock.set(t0 - Duration::from_secs(50));
        add_task_checkpoint(
            &auth.library,
            &harbor,
            active.task_id.expose(),
            "First step",
        )
        .await?;
        harness.clock.set(t0 - Duration::from_secs(40));
        add_task_checkpoint(
            &auth.library,
            &harbor,
            active.task_id.expose(),
            "Second headline",
        )
        .await?;
        harness.clock.set(t0 - Duration::from_secs(35));
        let child_title = lorebay_core::TaskTitle::try_from("Claimable child".to_owned())?;
        auth.library
            .run_write(async |w| {
                lorebay_core::plan_task(w, &harbor, &space.id, active.task_id.expose(), child_title)
                    .await
            })
            .await?;

        harness.clock.set(t0 - Duration::from_secs(20));
        let waiting = create_named_task(&auth.library, &harbor, &space.id, "Blocked work").await?;
        harness.clock.set(t0 - Duration::from_secs(10));
        auth.library
            .run_write(async |w| {
                ask_question(
                    w,
                    &harbor,
                    &space.id,
                    AskQuestion::builder()
                        .to(owner.person_id.as_str())
                        .question("Approve release?")
                        .task_id(Some(waiting.task_id.clone()))
                        .wait(true)
                        .build(),
                )
                .await
                .map_err(anyhow::Error::from)
            })
            .await?;

        harness.clock.set(t0);
        let mut after = None;
        loop {
            after = auth
                .library
                .run_write(async |w| lorebay_core::change_quiet_flags(w, after).await)
                .await?;
            if after.is_none() {
                break;
            }
        }

        let agent_path = format!("/agents/{}", harbor.agent()?);
        for path in [String::new(), agent_path] {
            let response = start(&auth, token(&tool)?, &path).await?;
            assert!(response.get("work").is_none(), "{response}");
            assert!(response.get("next_cursor").is_none(), "{response}");
            assert!(response.get("claimable").is_none(), "{response}");
            assert_eq!(response["more"], json!({"tasks": 0}));
            let tasks = response["tasks"].as_array().context("tasks array")?;
            let keys = tasks
                .iter()
                .map(|row| row["key"].as_str().context("task key"))
                .collect::<Result<Vec<_>>>()?;
            assert_eq!(
                keys,
                vec![
                    waiting.key.as_str(),
                    active.key.as_str(),
                    lapsed.key.as_str(),
                    quiet_lapsed.key.as_str(),
                ]
            );
            for row in tasks {
                assert!(row.get("checkpoints").is_none());
                assert!(row.get("files").is_none());
                assert!(row.get("next_cursor").is_none());
                assert!(row.get("status").is_none());
                assert!(row.get("latest_checkpoint_headline").is_none());
                let last_at = row["last_activity_at"]
                    .as_str()
                    .context("RFC 3339 last_activity_at")?;
                DateTime::parse_from_rfc3339(last_at)?;
            }
            assert_eq!(tasks[0]["state"], "waiting");
            assert_eq!(tasks[0]["claim"], Value::Null);
            assert_eq!(tasks[0]["flags"], json!([]));

            assert_eq!(tasks[1]["state"], "working");
            assert_eq!(tasks[1]["claim"]["lapsed"], false);
            assert_eq!(tasks[1]["latest_checkpoint"]["headline"], "Second headline");
            DateTime::parse_from_rfc3339(
                tasks[1]["latest_checkpoint"]["at"]
                    .as_str()
                    .context("checkpoint at")?,
            )?;
            DateTime::parse_from_rfc3339(
                tasks[1]["claim"]["lapses_at"]
                    .as_str()
                    .context("claim lapses_at")?,
            )?;

            assert_eq!(tasks[2]["state"], "working");
            assert_eq!(tasks[2]["claim"]["lapsed"], true);
            assert!(
                tasks[2]["flags"]
                    .as_array()
                    .context("lapsed flags")?
                    .iter()
                    .any(|flag| flag["kind"] == "claim_lapsed")
            );

            assert_eq!(tasks[3]["state"], "working");
            assert_eq!(tasks[3]["claim"]["lapsed"], true);
            let quiet_flags = tasks[3]["flags"].as_array().context("quiet lapsed flags")?;
            assert!(
                quiet_flags
                    .iter()
                    .any(|flag| flag["kind"] == "claim_lapsed")
            );
            assert!(quiet_flags.iter().any(|flag| flag["kind"] == "quiet"));

            let text = response["text"].as_str().context("response text")?;
            let waiting_line = format!(
                "{} · Blocked work · Annual plans · Waiting on a person",
                waiting.key
            );
            let active_line = format!(
                "{} · Active work · Annual plans · Working · Second headline",
                active.key
            );
            let lapsed_line = format!(
                "{} · Lapsed work · Annual plans · Working · claim lapsed",
                lapsed.key
            );
            let quiet_line = format!(
                "{} · Quiet lapsed · Annual plans · Working · claim lapsed",
                quiet_lapsed.key
            );
            assert_eq!(
                text.lines().take(4).collect::<Vec<_>>(),
                vec![
                    waiting_line.as_str(),
                    active_line.as_str(),
                    lapsed_line.as_str(),
                    quiet_line.as_str(),
                ]
            );
            let part2_end = text.find(&quiet_line).context("quiet line")?;
            let part5_start = text
                .find("Keep the ledger balanced.")
                .context("rule body in text")?;
            assert!(
                part2_end < part5_start,
                "Part 2 must precede Part 5: {text}"
            );
        }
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

async fn create_named_task(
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

async fn add_task_checkpoint(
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
                    headline,
                    body: None,
                    steps: None,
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

#[tokio::test]
async fn check_session_start_resolves_agent_and_space_without_side_effects() -> Result<()> {
    with_database(async |db| {
        let (auth, _person, team, _other, conn, browser) = setup_check_sign_in(db).await?;
        let sole = response_json(
            auth_request(
                &auth,
                Method::GET,
                "/namespaces/org-a/session-start?check=true",
                Value::Null,
                Some(token(&conn)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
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
            let checked = response_json(
                auth_request(
                    &auth,
                    Method::GET,
                    &format!(
                        "/namespaces/org-a/session-start?check=true&agent_id={agent_query}&space=team"
                    ),
                    Value::Null,
                    Some(token(&conn)?),
                )
                .await?,
                StatusCode::OK,
            )
            .await?;
            assert_eq!(checked["agent"]["id"], tern_id);
            assert_eq!(checked["agent"]["name"], "Tern");
            assert_eq!(checked["space"]["id"], team.space.id);
            assert_eq!(checked["space"]["slug"], "team");
        }

        let plain = start(&auth, token(&conn)?, "").await?;
        assert_eq!(plain["agents"].as_array().context("selection")?.len(), 2);
        assert!(plain.get("agent").is_none());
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

        let real = start(&auth, token(&conn)?, &format!("/agents/{tern_id}")).await?;
        assert_eq!(real["agent"]["id"], tern_id);
        assert!(real["notice"].as_str().is_some_and(|n| !n.is_empty()));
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
    join(auth, token(&other)?, old, "Alpha", StatusCode::CONFLICT).await?;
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
