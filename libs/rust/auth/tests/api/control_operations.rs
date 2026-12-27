use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::{AuthState, delete_account, disconnect_agent_for_sponsor, disconnect_sign_in};
use lorebay_core::{
    ActorChannel, ApproveRequestOutcome, AskControlOperation, Caller, CallerError, PersonDetails,
    PersonRequestError, PersonRequestStatus, RequestApproval, SpaceRole, TenantKind,
    WriteOperation, add_space_member, approve_request_in_namespace, ask_control_operation,
    read_person_request_by_id,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, auth_json, cli_sign_in, resolve_agent, token, token_sid,
    with_database,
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

#[tokio::test]
async fn approve_request_resolves_when_disconnected_agents_sponsor_is_being_deleted() -> Result<()>
{
    with_database(async |db| {
        let (harness, auth, person, agent, sponsor, id) = sponsored(db).await?;
        let request = ask(
            &auth,
            &agent,
            "disconnect_agent",
            json!({"agent":id,"sponsor":"bob"}),
        )
        .await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        disconnect_agent_for_sponsor(
            &auth,
            &verified(&auth, token(&alice)?).await?,
            &id,
            true,
            Some("bob"),
        )
        .await?;
        delete_account(&auth, sponsor).await?;
        harness.take_records();
        let result = approve(&auth, &person, &request).await?;
        assert!(matches!(result, ApproveRequestOutcome::Done(_)));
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

#[tokio::test]
async fn approve_request_resolves_when_sign_in_is_already_disconnected() -> Result<()> {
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
        disconnect_sign_in(
            &auth,
            &verified(&auth, token(&alice)?).await?,
            &sign_in,
            true,
        )
        .await?;
        harness.take_records();
        assert!(matches!(
            approve(&auth, &person, &id).await?,
            ApproveRequestOutcome::Done(_)
        ));
        assert!(
            !harness
                .take_records()
                .iter()
                .flatten()
                .any(|record| record.operation == WriteOperation::DisconnectSignIn)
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
async fn approve_request_changes_original_person_when_stranger_takes_username() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth, person, agent, _, _) = sponsored(db).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let target = token_caller(&auth, token(&bob)?, "org-a").await?;
        let request = ask(
            &auth,
            &agent,
            "change_person",
            json!({"person":"bob", "name":"Robert"}),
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
