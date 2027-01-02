use std::collections::HashSet;
use std::future::ready;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, delete_account};
use lorebay_core::{
    ActorChannel, AgentIdentity, AllowAll, ApproveRequestOutcome, AskControlOperation,
    AskHostRequest, Caller, CallerError, CreateStepUpInput, DecisionBound, HostRequestKind,
    HostRequestWords, KindDecision, KindDecisionAsk, KindOperation, NewKnowledgeEntry, NewSpace,
    PageOptions, PersonDetails, PersonRequestContent, PersonRequestError, PersonRequestSource,
    PersonRequestStatus, Refusal, RequestApproval, RequestForm, RequestKinds, RouteAsk, SpaceRole,
    SpaceVisibility, StepUpTarget, TaskState, TaskTitle, TenantKind, WaitingRequestFilters, Write,
    WriteOperation, add_space_member, approve_request_in_namespace, ask_control_operation,
    ask_request, create_space_as_owner, create_step_up, create_task, list_waiting_requests,
    person_by_id, read_person_request_by_id, read_task, submit_person_request,
};
use lorebay_http::PageSizes;
use lorebay_messages::message;
use lorebay_types::{Released, Surface};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use uuid::Uuid;

use super::account_deletion::seed_goal;
use super::helpers::{
    AuthHarness, TestDatabase, auth_json, auth_request, auth_request_with_headers,
    change_space_member_role, cli_sign_in, create_browser_session, messages, resolve_agent,
    response_json, token, with_database,
};
use super::named_agents::{
    agent_org, connection, seed_joined_agent, seed_org_admin, set_org_person_role, team_prompt,
};
use super::tokens::token_caller;

#[tokio::test]
async fn approve_request_withdraws_when_connected_agents_sponsor_is_being_deleted() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, person, agent, sponsor, id) = sponsored(db).await?;
        let request = ask(
            &auth,
            &agent,
            "disconnect_agent",
            json!({"agent":id,"sponsor":"bob"}),
        )
        .await?;
        let person = browser(person);
        step_up_approval(&auth, &person, &request).await?;
        delete_account(&auth, sponsor).await?;
        let result = approve(&auth, &person, &request).await?;
        assert!(matches!(result, ApproveRequestOutcome::Withdrawn(_)));
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
        assert!(
            !harness
                .take_records()
                .iter()
                .flatten()
                .any(|record| record.operation == WriteOperation::DisconnectAgent)
        );
        Ok(())
    })
    .await
}

async fn sponsored(
    db: &TestDatabase,
) -> Result<(AuthHarness, AuthState, Caller, Caller, Uuid, String)> {
    sponsored_with(db, &["alice", "bob"]).await
}

async fn sponsored_with(
    db: &TestDatabase,
    people: &[&str],
) -> Result<(AuthHarness, AuthState, Caller, Caller, Uuid, String)> {
    let (harness, auth, parts) = agent_org(db, people).await?;
    let auth = harness.with_step_up(&auth)?;
    let alice = cli_sign_in(&auth, "alice").await?;
    let bob = cli_sign_in(&auth, "bob").await?;
    let owner = token_caller(&auth, token(&bob)?, "org-a").await?;
    let alice_caller = token_caller(&auth, token(&alice)?, "org-a").await?;
    seed_org_admin(&harness, &alice_caller.person_id).await?;
    let prompt = team_prompt(&auth, &bob).await?;
    add_space_member(
        &auth.library,
        &owner,
        &prompt.space.id,
        "alice",
        SpaceRole::Contributor,
    )
    .await?;
    let tool = connection(&auth, token(&bob)?, "Workbench").await?;
    let target = seed_joined_agent(&auth, &prompt, &tool, "Worker").await?;
    let asking = connection(&auth, token(&alice)?, "Scout").await?;
    seed_joined_agent(&auth, &prompt, &asking, "Scout").await?;
    let person = browser(token_caller(&auth, token(&alice)?, "org-a").await?);
    let agent = resolve_agent(&parts, token(&asking)?)
        .await?
        .context("asking agent")?;
    let sponsor = owner
        .account_id
        .as_deref()
        .context("sponsor account")?
        .parse()?;
    Ok((harness, auth, person, agent, sponsor, target))
}

fn browser(mut caller: Caller) -> Caller {
    caller.channel = Some(ActorChannel::Web);
    if caller.person_sign_in_id.is_none() {
        caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    }
    caller
}

async fn ask(
    auth: &AuthState,
    caller: &Caller,
    operation: &str,
    arguments: Value,
) -> Result<String> {
    let input: AskControlOperation =
        serde_json::from_value(json!({"operation":operation, "arguments":arguments}))?;
    Ok(auth
        .library
        .run_write(async |write| ask_control_operation(write, caller, None, input).await)
        .await?
        .request
        .details
        .id)
}

async fn approve(auth: &AuthState, person: &Caller, id: &str) -> Result<ApproveRequestOutcome> {
    let preview = read_preview(auth, person, id).await;
    approve_as_read(auth, person, (id, preview)).await
}

/// Approves as a page that read `preview` earlier would.
async fn step_up_approval(auth: &AuthState, person: &Caller, id: &str) -> Result<()> {
    let request_id = Uuid::parse_str(id)?;
    auth.library
        .run_write(async |write| {
            create_step_up(
                write,
                person,
                CreateStepUpInput::builder()
                    .request_id(request_id)
                    .goal_id(None)
                    .target(StepUpTarget::Approval)
                    .build(),
            )
            .await
        })
        .await?;
    Ok(())
}

async fn approve_as_read(
    auth: &AuthState,
    person: &Caller,
    (id, preview): (&str, Option<String>),
) -> Result<ApproveRequestOutcome> {
    let person = browser(person.clone());
    if auth.library.settings().decision_pages.step_up && Uuid::parse_str(id).is_ok() {
        let _ = step_up_approval(auth, &person, id).await;
    }
    let input = RequestApproval {
        preview,
        ..RequestApproval::default()
    };
    Ok(auth
        .library
        .run_write(async |write| approve_request_in_namespace(write, &person, id, input).await)
        .await?)
}

/// The preview of the change as `person`'s waiting list words it now.
async fn read_preview(auth: &AuthState, person: &Caller, id: &str) -> Option<String> {
    let page = PageOptions::new(None, None, PageSizes::default()).ok()?;
    let filters = WaitingRequestFilters::default();
    let waiting = list_waiting_requests(&auth.library, person, page, filters, None)
        .await
        .ok()?;
    let item = waiting.items.into_iter().find(|item| item.id == id)?;
    item.decisions
        .into_iter()
        .find_map(|decision| match decision.bound {
            DecisionBound::Reading { preview, .. } => Some(preview),
            _ => None,
        })
}

async fn take_ownerless_spaces(auth: &AuthState, admin: &Caller, person: &str) -> Result<()> {
    let grants = lorebay_core::PersonGrantChanges::new(Some(Some("first".into())))?;
    auth.library
        .run_write(async |write| {
            let org = (&admin.tenant_id, TenantKind::Org);
            lorebay_core::change_person_grants(write, org.0, org.1, person, grants).await
        })
        .await?;
    Ok(())
}

#[tokio::test]
async fn disconnect_agent_needs_manage_agents_at_ask_and_approval() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, person, agent, _, id) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let bob_caller = token_caller(&auth, token(&bob)?, "org-a").await?;
        seed_org_admin(&harness, &bob_caller.person_id).await?;
        let mut accounts = auth.clone();
        accounts.people_source = lorebay_auth::PeopleSource::Accounts;
        let path = format!("/namespaces/org-a/people/{}", person.person_id);
        set_org_person_role(&accounts, token(&bob)?, &path, "member").await?;
        let error = ask(
            &auth,
            &agent,
            "disconnect_agent",
            json!({"agent":id,"sponsor":"bob"}),
        )
        .await
        .unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<lorebay_core::PersonRequestError>()
                .context("request refusal")?
                .code(),
            "access.role_not_allowed"
        );
        set_org_person_role(&accounts, token(&bob)?, &path, "admin").await?;
        let request = ask(
            &auth,
            &agent,
            "disconnect_agent",
            json!({"agent":id,"sponsor":"bob"}),
        )
        .await?;
        set_org_person_role(&accounts, token(&bob)?, &path, "member").await?;
        let error = approve(&auth, &person, &request).await.unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<lorebay_core::PersonRequestError>()
                .context("approval refusal")?
                .code(),
            "access.role_not_allowed"
        );
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Pending);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn read_request_keeps_disconnect_work_lines_from_asking_agent() -> Result<()> {
    with_database(async |db| {
        let (auth, _, [person, agent], _, request) = disconnecting_worker(db).await?;
        for (reader, told) in [(&person, true), (&agent, false)] {
            assert_eq!(names_work(&auth, reader, &request).await?, told);
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn read_request_drops_disconnect_work_lines_when_approver_leaves_space() -> Result<()> {
    with_database(async |db| {
        let (auth, owner, [person, _], space, request) = disconnecting_worker(db).await?;
        super::helpers::remove_space_member_confirmed(&auth.library, &owner, &space, "alice")
            .await?;
        assert!(!names_work(&auth, &person, &request).await?);
        Ok(())
    })
    .await
}

/// Alice's Scout asks to disconnect her Worker, which holds a task in Bob's space.
async fn disconnecting_worker(
    db: &TestDatabase,
) -> Result<(AuthState, Caller, [Caller; 2], String, String)> {
    let (harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
    let auth = harness.with_step_up(&auth)?;
    let alice = cli_sign_in(&auth, "alice").await?;
    let bob = cli_sign_in(&auth, "bob").await?;
    let owner = token_caller(&auth, token(&bob)?, "org-a").await?;
    let prompt = team_prompt(&auth, &bob).await?;
    let space = prompt.space.id.clone();
    add_space_member(
        &auth.library,
        &owner,
        &space,
        "alice",
        SpaceRole::Contributor,
    )
    .await?;
    let tool = connection(&auth, token(&alice)?, "Workbench").await?;
    let id = seed_joined_agent(&auth, &prompt, &tool, "Worker").await?;
    let worker = resolve_agent(&parts, token(&tool)?).await?;
    let worker = worker.context("working agent")?;
    let title: TaskTitle = "Ship it".to_owned().try_into()?;
    auth.library
        .run_write(async |w| create_task(w, &worker, &space, title).await)
        .await?;
    let asking = connection(&auth, token(&alice)?, "Scout").await?;
    seed_joined_agent(&auth, &prompt, &asking, "Scout").await?;
    let agent = resolve_agent(&parts, token(&asking)?).await?;
    let agent = agent.context("asking agent")?;
    let person = browser(token_caller(&auth, token(&alice)?, "org-a").await?);
    let request = ask(&auth, &agent, "disconnect_agent", json!({"agent": id})).await?;
    Ok((auth, owner, [person, agent], space, request))
}

async fn names_work(auth: &AuthState, reader: &Caller, request: &str) -> Result<bool> {
    let (read, _) = read_person_request_by_id(&auth.library, reader, request).await?;
    let words = serde_json::to_value(read.details.words)?;
    Ok(words.to_string().contains("Tasks canceled\""))
}

#[tokio::test]
async fn approve_person_control_refuses_when_approver_account_is_being_deleted() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _account, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let request = ask(
            &auth,
            &agent,
            "change_person",
            json!({"person":target.person_id, "name":"Robert"}),
        )
        .await?;
        let approver_account: Uuid = person
            .account_id
            .as_deref()
            .context("approver account")?
            .parse()?;
        delete_account(&auth, approver_account).await?;
        let error = approve(&auth, &person, &request).await.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<PersonRequestError>(),
            Some(PersonRequestError::Caller(CallerError::AccountDeleted))
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_person_role_is_refused_while_account_is_deleted() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, account, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let arguments = json!({"person":target.person_id, "role":"admin"});
        let request = ask(&auth, &agent, "change_person", arguments.clone()).await?;
        let person = browser(person);
        step_up_approval(&auth, &person, &request).await?;
        delete_account(&auth, account).await?;
        let error = ask(&auth, &agent, "change_person", arguments)
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<PersonRequestError>(),
            Some(PersonRequestError::NotFound)
        ));
        assert!(matches!(
            approve(&auth, &person, &request).await?,
            ApproveRequestOutcome::Withdrawn(_)
        ));
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_request_is_refused_when_removal_ends_more_sign_ins_than_read() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let arguments = json!({"person":target.person_id});
        let request = ask(&auth, &agent, "remove_person", arguments).await?;
        let preview = read_preview(&auth, &person, &request).await;
        assert!(preview.is_some());
        cli_sign_in(&auth, "bob").await?;
        let error = approve_as_read(&auth, &person, (&request, preview))
            .await
            .unwrap_err();
        let refusal = error
            .downcast_ref::<PersonRequestError>()
            .context("refusal")?;
        assert_eq!(refusal.code(), "request.preview_changed");
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Pending);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_request_is_refused_when_removal_passes_a_goal_not_read() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let team = lorebay_core::read_space(&auth.library, &target, "team").await?;
        change_space_member_role(&auth.library, &target, &team.id, "alice", SpaceRole::Owner)
            .await?;
        let arguments = json!({"person":target.person_id});
        let request = ask(&auth, &agent, "remove_person", arguments).await?;
        let preview = read_preview(&auth, &person, &request).await;
        assert!(preview.is_some());
        seed_goal(&auth, &target, &team.id).await?;
        let error = approve_as_read(&auth, &person, (&request, preview))
            .await
            .unwrap_err();
        let refusal = error
            .downcast_ref::<PersonRequestError>()
            .context("refusal")?;
        assert_eq!(refusal.code(), "request.preview_changed");
        Ok(())
    })
    .await
}

async fn add_org_person(
    auth: &AuthState,
    tenant: &str,
    username: &str,
    name: &str,
) -> Result<String> {
    let id = Uuid::now_v7().to_string();
    let details = PersonDetails::new(username.into(), name.into())?;
    auth.library
        .run_write(async |write| {
            lorebay_core::add_person(write, tenant, TenantKind::Org, &id, details).await
        })
        .await?;
    Ok(id)
}

#[tokio::test]
async fn approve_request_is_refused_when_removal_gains_a_private_successor() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) = sponsored(db).await?;
        let charlie = add_org_person(&auth, &person.tenant_id, "charlie", "Charlie").await?;
        take_ownerless_spaces(&auth, &person, &person.person_id).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let team = lorebay_core::read_space(&auth.library, &target, "team").await?;
        change_space_member_role(&auth.library, &target, &team.id, "alice", SpaceRole::Owner)
            .await?;
        let input = NewSpace::new("Board".into(), None)?.with_visibility(SpaceVisibility::Private);
        let board = create_space_as_owner(&auth.library, &target, input).await?;
        let goal = seed_goal(&auth, &target, &board.id).await?.to_string();
        let arguments = json!({"person":target.person_id});
        let request = ask(&auth, &agent, "remove_person", arguments).await?;
        let preview = read_preview(&auth, &person, &request).await;
        assert!(preview.is_some());
        take_ownerless_spaces(&auth, &person, &charlie).await?;
        let error = approve_as_read(&auth, &person, (&request, preview))
            .await
            .unwrap_err();
        let refusal = error
            .downcast_ref::<PersonRequestError>()
            .context("refusal")?;
        assert_eq!(refusal.code(), "request.preview_changed");
        let shown = format!("{refusal} {refusal:?}");
        for hidden in [
            "Board",
            "Launch",
            board.id.as_str(),
            goal.as_str(),
            charlie.as_str(),
            "Charlie",
        ] {
            assert!(!shown.contains(hidden), "{shown}");
        }
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Pending);
        Ok(())
    })
    .await
}

async fn seed_private_proposal(
    auth: &AuthState,
    owner: &Caller,
    proposer: &Caller,
) -> Result<(String, String)> {
    let input = NewSpace::new("Board".into(), None)?.with_visibility(SpaceVisibility::Private);
    let board = create_space_as_owner(&auth.library, owner, input).await?;
    add_space_member(
        &auth.library,
        owner,
        &board.id,
        "carol",
        SpaceRole::Contributor,
    )
    .await?;
    add_space_member(&auth.library, owner, &board.id, "dave", SpaceRole::Owner).await?;
    let entry = NewKnowledgeEntry::new("Guide".into(), None, "Guide".into(), "Body".into())?;
    let content = PersonRequestContent::Create {
        entry,
        rationale: None,
    };
    let proposal = auth
        .library
        .run_write(async |w| {
            submit_person_request(w, proposer, PersonRequestSource::Space(&board.id), content).await
        })
        .await?;
    Ok((board.id, proposal.person_request.details.id))
}

#[tokio::test]
async fn approve_request_is_refused_when_removal_passes_a_private_request_to_someone_else()
-> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) =
            sponsored_with(db, &["alice", "bob", "carol"]).await?;
        let dave = add_org_person(&auth, &person.tenant_id, "dave", "Dave").await?;
        let erin = add_org_person(&auth, &person.tenant_id, "erin", "Erin").await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let carol_sign_in = cli_sign_in(&auth, "carol").await?;
        let carol = token_caller(&auth, token(&carol_sign_in)?, "org-a").await?;
        let (board_id, proposal_id) = seed_private_proposal(&auth, &target, &carol).await?;
        let request = ask(
            &auth,
            &agent,
            "remove_person",
            json!({"person": target.person_id}),
        )
        .await?;
        let preview = read_preview(&auth, &person, &request).await;
        assert!(preview.is_some());
        add_space_member(&auth.library, &target, &board_id, "erin", SpaceRole::Owner).await?;
        change_space_member_role(
            &auth.library,
            &target,
            &board_id,
            "dave",
            SpaceRole::Contributor,
        )
        .await?;
        let error = approve_as_read(&auth, &person, (&request, preview))
            .await
            .unwrap_err();
        let refusal = error
            .downcast_ref::<PersonRequestError>()
            .context("refusal")?;
        assert_eq!(refusal.code(), "request.preview_changed");
        let shown = format!("{refusal} {refusal:?}");
        for hidden in [
            "Board",
            board_id.as_str(),
            proposal_id.as_str(),
            dave.as_str(),
            "Dave",
            erin.as_str(),
            "Erin",
        ] {
            assert!(!shown.contains(hidden), "{shown}");
        }
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Pending);
        let preview = read_preview(&auth, &person, &request).await;
        assert!(matches!(
            approve_as_read(&auth, &person, (&request, preview)).await?,
            ApproveRequestOutcome::Done(_)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_request_card_leaves_itself_out_when_agent_removes_its_sponsor() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) = sponsored(db).await?;
        let arguments = json!({"person":person.person_id});
        let request = ask(&auth, &agent, "remove_person", arguments).await?;
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        let card = serde_json::to_string(&read.details)?;
        assert!(card.contains("Agent Scout"), "{card}");
        assert!(!card.contains("Organization requests"), "{card}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_request_is_refused_when_role_it_sets_changed_since_read() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, person, agent, _, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let arguments = json!({"person":target.person_id, "name":"Robert", "role":"member"});
        let request = ask(&auth, &agent, "change_person", arguments).await?;
        let preview = read_preview(&auth, &person, &request).await;
        assert!(preview.is_some());
        seed_org_admin(&harness, &target.person_id).await?;
        let error = approve_as_read(&auth, &person, (&request, preview))
            .await
            .unwrap_err();
        let refusal = error
            .downcast_ref::<PersonRequestError>()
            .context("refusal")?;
        assert_eq!(refusal.code(), "request.preview_changed");
        Ok(())
    })
    .await
}

struct TestOutsideKind;

impl HostRequestKind for TestOutsideKind {
    fn name(&self) -> &'static str {
        "test.outside"
    }

    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }

    fn decisions(&self) -> Vec<KindDecision> {
        vec![KindDecision {
            operation: KindOperation::Approve,
            label: message!(messages, "test-approve"),
            required_parts: Vec::new(),
        }]
    }

    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, Result<Option<Uuid>>> {
        ready(Ok(Some(ask.sponsor))).boxed()
    }

    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, Result<Option<Refusal>>> {
        ready(Ok(None)).boxed()
    }

    fn effect<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }
}

#[tokio::test]
async fn approve_request_is_refused_when_removal_passes_an_outside_request_not_read() -> Result<()>
{
    with_database(async |db| {
        let (harness, auth, person, agent, _, _) = sponsored(db).await?;
        let kinds = RequestKinds::from(vec![Arc::new(TestOutsideKind) as Arc<dyn HostRequestKind>]);
        let auth = harness.with_policy_and_kinds(&auth, Arc::new(AllowAll), kinds)?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let request = ask(
            &auth,
            &agent,
            "remove_person",
            json!({"person": target.person_id}),
        )
        .await?;
        let preview = read_preview(&auth, &person, &request).await;
        assert!(preview.is_some());
        let outside = AskHostRequest {
            kind: "test.outside".into(),
            space: None,
            to: target.person_id.clone(),
            target: None,
            words: HostRequestWords::Approval {
                action: "Allow outside action".into(),
                values: Vec::new(),
                meanwhile: None,
            },
            task_id: None,
            blocking: None,
        };
        auth.library
            .run_write(async |write| ask_request(write, &agent, outside).await)
            .await?;
        let error = approve_as_read(&auth, &person, (&request, preview))
            .await
            .unwrap_err();
        let refusal = error
            .downcast_ref::<PersonRequestError>()
            .context("refusal")?;
        assert_eq!(refusal.code(), "request.preview_changed");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_request_changes_original_person_when_stranger_takes_username() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let request = ask(
            &auth,
            &agent,
            "change_person",
            json!({"person":"bob", "name":"Robert", "role":"admin"}),
        )
        .await?;
        let stranger = rename_person_with_namesake(&auth, &person, &target).await?;
        assert!(matches!(
            approve(&auth, &person, &request).await?,
            ApproveRequestOutcome::Done(_)
        ));
        let alice = cli_sign_in(&auth, "alice").await?;
        let people = auth_json(
            &auth,
            (Method::GET, "/namespaces/org-a/people"),
            Value::Null,
            Some(token(&alice)?),
            StatusCode::OK,
        )
        .await?;
        let rows = people["items"].as_array().context("people")?;
        assert_eq!(
            rows.iter()
                .find(|row| row["id"] == target.person_id)
                .context("original")?["name"],
            "Robert"
        );
        assert_eq!(
            rows.iter()
                .find(|row| row["id"] == target.person_id)
                .context("original")?["role"],
            "admin"
        );
        assert_eq!(
            rows.iter()
                .find(|row| row["id"] == stranger)
                .context("stranger")?["name"],
            "Another Bob"
        );
        Ok(())
    })
    .await
}

async fn rename_person_with_namesake(
    auth: &AuthState,
    person: &Caller,
    target: &Caller,
) -> Result<String> {
    auth.library
        .run_write(async |write| {
            lorebay_core::change_person(
                write,
                &person.tenant_id,
                &target.person_id,
                PersonDetails::new("robert".into(), "Bob".into())?,
            )
            .await
        })
        .await?;
    let stranger = Uuid::now_v7().to_string();
    auth.library
        .run_write(async |write| {
            lorebay_core::add_person(
                write,
                &person.tenant_id,
                TenantKind::Org,
                &stranger,
                PersonDetails::new("bob".into(), "Another Bob".into())?,
            )
            .await
        })
        .await?;
    Ok(stranger)
}

#[tokio::test]
async fn approve_request_removes_person_and_ends_their_work() -> Result<()> {
    with_database(async |db| {
        let (_, auth, person, agent, _, worker) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let space = lorebay_core::read_space(&auth.library, &target, "team").await?;
        let worker = Caller {
            agent: Some(AgentIdentity {
                id: worker,
                name: "Worker".into(),
            }),
            ..target.clone()
        };
        let title: TaskTitle = "Ship it".to_owned().try_into()?;
        let task = auth
            .library
            .run_write(async |w| create_task(w, &worker, &space.id, title).await)
            .await?;
        let arguments = json!({"person": target.person_id});
        let removal = ask(&auth, &agent, "remove_person", arguments.clone()).await?;
        let repeated = ask(&auth, &agent, "remove_person", arguments).await?;
        let change = ask(
            &auth,
            &agent,
            "change_person",
            json!({"person": target.person_id, "name":"Robert"}),
        )
        .await?;
        step_up_approval(&auth, &person, &repeated).await?;
        step_up_approval(&auth, &person, &change).await?;
        assert!(matches!(
            approve(&auth, &person, &removal).await?,
            ApproveRequestOutcome::Done(_)
        ));
        assert!(
            people(&auth, "alice").await?["items"]
                .as_array()
                .context("people")?
                .iter()
                .all(|row| row["id"] != target.person_id)
        );
        assert!(token_caller(&auth, token(&bob)?, "org-a").await.is_err());
        assert_eq!(
            read_task(&auth.library, &person, &space.id, &task.key, None)
                .await?
                .task
                .state,
            TaskState::Canceled
        );
        for request in [repeated, change] {
            assert!(matches!(
                approve(&auth, &person, &request).await?,
                ApproveRequestOutcome::Withdrawn(_)
            ));
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn remove_person_needs_admin_at_ask_and_approval() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, person, agent, _, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        seed_org_admin(&harness, &target.person_id).await?;
        let mut accounts = auth.clone();
        accounts.people_source = lorebay_auth::PeopleSource::Accounts;
        let path = format!("/namespaces/org-a/people/{}", person.person_id);
        set_org_person_role(&accounts, token(&bob)?, &path, "member").await?;
        let args = json!({"person": target.person_id});
        let error = ask(&auth, &agent, "remove_person", args.clone())
            .await
            .unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<PersonRequestError>()
                .context("ask refusal")?
                .code(),
            "access.role_not_allowed"
        );
        set_org_person_role(&accounts, token(&bob)?, &path, "admin").await?;
        let request = ask(&auth, &agent, "remove_person", args).await?;
        set_org_person_role(&accounts, token(&bob)?, &path, "member").await?;
        let error = approve(&auth, &person, &request).await.unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<PersonRequestError>()
                .context("approval refusal")?
                .code(),
            "access.role_not_allowed"
        );
        assert_eq!(
            read_person_request_by_id(&auth.library, &person, &request)
                .await?
                .0
                .details
                .status,
            PersonRequestStatus::Pending
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn approve_request_answers_approver_who_leaves() -> Result<()> {
    with_database(async |db| {
        let (_, auth, person, agent, _, _) = sponsored(db).await?;
        let request = ask(
            &auth,
            &agent,
            "remove_person",
            json!({"person": person.person_id}),
        )
        .await?;
        let ApproveRequestOutcome::Done(decided) = approve(&auth, &person, &request).await? else {
            anyhow::bail!("self removal was not approved");
        };
        assert_eq!(
            decided.request.details.status,
            PersonRequestStatus::Resolved
        );
        assert!(
            people(&auth, "bob").await?["items"]
                .as_array()
                .context("people")?
                .iter()
                .all(|row| row["id"] != person.person_id)
        );
        Ok(())
    })
    .await
}

async fn people(auth: &AuthState, username: &str) -> Result<Value> {
    let bob = cli_sign_in(auth, username).await?;
    auth_json(
        auth,
        (Method::GET, "/namespaces/org-a/people"),
        Value::Null,
        Some(token(&bob)?),
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn ask_to_remove_person_keeps_owners_of_same_name_spaces() -> Result<()> {
    with_database(async |db| {
        let (_, auth, person, agent, _, _) = sponsored(db).await?;
        let charlie = Uuid::now_v7().to_string();
        auth.library
            .run_write(async |write| {
                lorebay_core::add_person(
                    write,
                    &person.tenant_id,
                    TenantKind::Org,
                    &charlie,
                    PersonDetails::new("charlie".into(), "Charlie".into())?,
                )
                .await
            })
            .await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let team = lorebay_core::read_space(&auth.library, &target, "team").await?;
        change_space_member_role(&auth.library, &target, &team.id, "alice", SpaceRole::Admin)
            .await?;
        let namesake = lorebay_core::create_space_as_owner(
            &auth.library,
            &target,
            lorebay_core::NewSpace::new("Team".into(), Some("other-team".into()))?,
        )
        .await?;
        for (space, username, role) in [
            (&namesake.id, "alice", SpaceRole::Contributor),
            (&namesake.id, "charlie", SpaceRole::Admin),
        ] {
            add_space_member(&auth.library, &target, space, username, role).await?;
        }
        let request = ask(
            &auth,
            &agent,
            "remove_person",
            json!({"person": target.person_id}),
        )
        .await?;
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        let Some(lorebay_core::RequestWords::Approval(words)) = read.details.words else {
            anyhow::bail!("removal has no approval words");
        };
        assert!(
            words.values.iter().any(|line| {
                line.name == "New owners in Team"
                    && line.value.contains("alice (@alice)")
                    && line.value.contains("Charlie (@charlie)")
            }),
            "{:?}",
            words.values
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn ask_to_remove_person_counts_private_spaces_only() -> Result<()> {
    with_database(async |db| {
        let (_, auth, person, agent, _, _) = sponsored(db).await?;
        auth.library
            .run_write(async |write| {
                lorebay_core::change_person_grants(
                    write,
                    &person.tenant_id,
                    TenantKind::Org,
                    &person.person_id,
                    lorebay_core::PersonGrantChanges::new(Some(Some("first".into())))?,
                )
                .await
            })
            .await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let input = lorebay_core::NewSpace::new("Confidential board".into(), None)?
            .with_visibility(lorebay_core::SpaceVisibility::Private);
        let space = lorebay_core::create_space_as_owner(&auth.library, &target, input).await?;
        let prompt = lorebay_core::get_space_join_prompt(&auth.library, &target, &space.id).await?;
        let tool = connection(&auth, token(&bob)?, "Private work").await?;
        let id = seed_joined_agent(&auth, &prompt, &tool, "Secret worker").await?;
        let worker = Caller {
            agent: Some(AgentIdentity {
                id,
                name: "Secret worker".into(),
            }),
            ..target.clone()
        };
        let title: TaskTitle = "Secret acquisition".to_owned().try_into()?;
        auth.library
            .run_write(async |write| create_task(write, &worker, &space.id, title).await)
            .await?;
        let request = ask(
            &auth,
            &agent,
            "remove_person",
            json!({"person": target.person_id}),
        )
        .await?;
        let (read, _) = read_person_request_by_id(&auth.library, &person, &request).await?;
        let words = serde_json::to_value(read.details.words)?.to_string();
        assert!(
            words.contains("New owners in Team")
                && words.contains("alice (@alice)")
                && words.contains("Private space owners")
                && words.contains("You become the owner of 1 private space"),
            "{words}"
        );
        assert!(
            !words.contains("Confidential board") && !words.contains("Secret acquisition"),
            "{words}"
        );
        assert!(
            words.contains("1 spaces") && words.contains("1 tasks canceled"),
            "{words}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_token_approval_stays_readable_when_token_name_length_shrinks() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, person, agent, _, _) = sponsored(db).await?;
        let auth = harness.with_released(
            &auth,
            Released::builder()
                .surfaces(HashSet::from([Surface("tokens"), Surface("short_links")]))
                .build(),
        )?;
        let auth = harness.with_step_up(&auth)?;
        let request = ask(
            &auth,
            &agent,
            "create_token",
            json!({"name": "release-script", "expires": "30d"}),
        )
        .await?;
        let mut shrunk = auth.clone();
        shrunk.settings.token_name_length = 5;
        let shrunk = harness.with_step_up(&shrunk)?;
        let (read, _) = read_person_request_by_id(&shrunk.library, &person, &request).await?;
        let Some(lorebay_core::RequestWords::Approval(words)) = read.details.words else {
            anyhow::bail!("create_token has no approval words");
        };
        assert!(
            words
                .values
                .iter()
                .any(|line| line.name == "Expires" && line.value == "30 days"),
            "{:?}",
            words.values
        );
        Ok(())
    })
    .await
}

async fn remove_person_preview_token(auth: &AuthState, path: &str, bearer: &str) -> Result<String> {
    let preview = auth_request(
        auth,
        Method::DELETE,
        path,
        json!({"confirm": false}),
        Some(bearer),
    )
    .await?;
    Ok(
        response_json(preview, StatusCode::UNPROCESSABLE_ENTITY).await?["confirmation"]
            .as_str()
            .context("missing confirmation")?
            .to_owned(),
    )
}

async fn assert_remove_person_preview_changed(
    auth: &AuthState,
    path: &str,
    bearer: &str,
    target: &Caller,
    confirmation: &str,
) -> Result<()> {
    let key = Uuid::now_v7().to_string();
    let confirmed = auth_request_with_headers(
        auth,
        (Method::DELETE, path),
        json!({"confirm": true, "confirmation": confirmation}),
        Some(bearer),
        &[("Idempotency-Key", &key)],
    )
    .await?;
    let refused = response_json(confirmed, StatusCode::CONFLICT).await?;
    assert_eq!(refused["code"], "request.preview_changed");
    assert!(
        person_by_id(
            auth.database.connection(),
            &target.tenant_id,
            &target.person_id
        )
        .await?
        .context("bob")?
        .removed_at
        .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn remove_person_refuses_when_agent_starts_task_after_preview() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, _, _, _, id) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let session = create_browser_session(&auth, "alice").await?;
        let bearer = token(&session)?;
        let path = format!("/namespaces/org-a/people/{}", target.person_id);
        let confirmation = remove_person_preview_token(&auth, &path, bearer).await?;
        let worker = Caller {
            agent: Some(AgentIdentity {
                id,
                name: "Worker".into(),
            }),
            ..target.clone()
        };
        let title: TaskTitle = "Started after preview".to_owned().try_into()?;
        auth.library
            .run_write(async |write| create_task(write, &worker, "team", title).await)
            .await?;
        assert_remove_person_preview_changed(&auth, &path, bearer, &target, &confirmation).await
    })
    .await
}

#[tokio::test]
async fn remove_person_refuses_when_outside_request_opens_after_preview() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _, agent, _, _) = sponsored(db).await?;
        let kinds = RequestKinds::from(vec![Arc::new(TestOutsideKind) as Arc<dyn HostRequestKind>]);
        let auth = harness.with_policy_and_kinds(&auth, Arc::new(AllowAll), kinds)?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let session = create_browser_session(&auth, "alice").await?;
        let bearer = token(&session)?;
        let path = format!("/namespaces/org-a/people/{}", target.person_id);
        let confirmation = remove_person_preview_token(&auth, &path, bearer).await?;
        let outside = AskHostRequest {
            kind: "test.outside".into(),
            space: None,
            to: target.person_id.clone(),
            target: None,
            words: HostRequestWords::Approval {
                action: "Allow outside action".into(),
                values: Vec::new(),
                meanwhile: None,
            },
            task_id: None,
            blocking: None,
        };
        auth.library
            .run_write(async |write| ask_request(write, &agent, outside).await)
            .await?;
        assert_remove_person_preview_changed(&auth, &path, bearer, &target, &confirmation).await
    })
    .await
}
