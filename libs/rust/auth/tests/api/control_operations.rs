use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::{AuthState, delete_account, disconnect_sign_in};
use lorebay_core::{
    ActorChannel, ApproveRequestOutcome, AskControlOperation, Caller, CallerError,
    PersonRequestError, PersonRequestStatus, RemovalConfirmation, RequestApproval, SpaceRole,
    TaskTitle, WriteOperation, add_space_member, approve_request_in_namespace,
    ask_control_operation, create_task, read_person_request_by_id, remove_space_member,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, cli_sign_in, resolve_agent, token, token_sid, with_database,
};
use super::named_agents::{
    agent_org, connection, seed_joined_agent, seed_org_admin, set_org_person_role,
    share_connection, team_prompt, verified,
};
use super::tokens::token_caller;

#[tokio::test]
async fn approve_request_withdraws_when_sign_in_is_gone() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = connection(&auth, token(&alice)?, "Workbench").await?;
        share_connection(&auth, ("alice", &tool), &prompt).await?;
        let asking = connection(&auth, token(&alice)?, "Scout").await?;
        seed_joined_agent(&auth, &prompt, &asking, "Scout").await?;
        let agent = resolve_agent(&parts, token(&asking)?)
            .await?
            .context("asking agent")?;
        let person = browser(token_caller(&auth, token(&alice)?, "org-a").await?);
        let sign_in = token_sid(&tool)?.to_string();
        let id = ask(
            &auth,
            &agent,
            "disconnect_sign_in",
            json!({"sign_in":sign_in}),
        )
        .await?;
        let caller = verified(&auth, token(&alice)?).await?;
        disconnect_sign_in(&auth, &caller, &sign_in, true).await?;
        harness
            .clock
            .set(auth.clock.now() + auth.agent_timers.ended_shown_for + Duration::from_secs(1));
        let result = approve(&auth, &person, &id).await?;
        assert!(matches!(result, ApproveRequestOutcome::Withdrawn(_)));
        let (read, _) = read_person_request_by_id(&auth.library, &person, &id).await?;
        assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
        Ok(())
    })
    .await
}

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
    let (harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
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
    Ok(auth
        .library
        .run_write(async |write| {
            approve_request_in_namespace(write, person, id, RequestApproval::default()).await
        })
        .await?)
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
        let confirmed = RemovalConfirmation::Confirmed;
        remove_space_member(&auth.library, &owner, &space, "alice", confirmed).await?;
        assert!(!names_work(&auth, &person, &request).await?);
        Ok(())
    })
    .await
}

/// Alice's Scout asks to disconnect her Worker, which holds a task in Bob's space.
async fn disconnecting_worker(
    db: &TestDatabase,
) -> Result<(AuthState, Caller, [Caller; 2], String, String)> {
    let (_harness, auth, parts) = agent_org(db, &["alice", "bob"]).await?;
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
async fn approve_request_refuses_when_approver_account_is_being_deleted() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _sponsor, id) = sponsored(db).await?;
        let request = ask(
            &auth,
            &agent,
            "disconnect_agent",
            json!({"agent":id,"sponsor":"bob"}),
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
