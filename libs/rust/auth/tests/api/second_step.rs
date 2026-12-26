use std::time::Duration;

use std::collections::HashSet;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::{
    AccountInbound, AuthState, InboundError, SecondStepPass, SessionsEnd, delete_account,
    live_sessions_in, session_is_live_in,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, approved_device_code, auth_json, past_org_id, token, token_sid,
    token_sub, verify_token, wait_for_events, with_database,
};
use super::named_agents::connection;
use super::profile_sessions::{browser_device, poll_device, profile_account};

#[tokio::test]
async fn change_session_ends_every_other_browser_when_authenticator_is_set_up() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let passed = browser_device(&auth, 2).await?;
        mark(&auth, &passed, SecondStepPass::Passed).await?;
        let unpassed = browser_device(&auth, 3).await?;
        let current = browser_device(&auth, 4).await?;
        let code = approved_device_code(&auth, token(&current)?, None).await?;
        let cli = poll_device(&auth, &code, StatusCode::OK).await?;
        let agent = connection(&auth, token(&current)?, "Claude Code").await?;

        let changed = mark(&auth, &current, SecondStepPass::SetUp).await?;

        let mut expected = [token_sid(&passed)?, token_sid(&unpassed)?];
        expected.sort_unstable();
        assert_eq!(changed.ended.context("ended")?.sessions, expected);
        for kept in [&current, &cli, &agent] {
            assert!(verify_token(&harness.parts, token(kept)?).await?.is_some());
        }
        let events = wait_for_events(auth.database.connection(), 3, |event| {
            event.kind.starts_with("account.")
        })
        .await?;
        assert!(
            !events
                .iter()
                .any(|event| event.kind.starts_with("account.signed_out"))
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_session_records_nothing_when_session_already_passed() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let current = browser_device(&auth, 2).await?;
        let first = mark(&auth, &current, SecondStepPass::Passed).await?;
        let later = browser_device(&auth, 3).await?;
        harness
            .clock
            .set(harness.state.clock.now() + Duration::from_secs(1));
        harness.take_records();

        let again = mark(&auth, &current, SecondStepPass::Passed).await?;

        assert!(again.ended.is_none());
        assert_eq!(
            again.session.second_step_passed_at,
            first.session.second_step_passed_at
        );
        assert!(harness.take_records().concat().is_empty());
        assert!(
            verify_token(&harness.parts, token(&later)?)
                .await?
                .is_some()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_session_leaves_one_session_when_two_pass_at_once() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = profile_account(db).await?;
        let first = browser_device(&auth, 2).await?;
        let second = browser_device(&auth, 3).await?;

        let (first, second) = tokio::join!(
            mark(&auth, &first, SecondStepPass::Passed),
            mark(&auth, &second, SecondStepPass::Passed),
        );

        let refused = match (first, second) {
            (Ok(_), Err(error)) | (Err(error), Ok(_)) => error,
            both => panic!("one pass wins: {both:?}"),
        };
        assert!(matches!(
            refused.downcast_ref::<InboundError>(),
            Some(InboundError::NotFound)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_session_refuses_session_that_is_not_live() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = two_person_org(db).await?;
        let current = browser_device(&auth, 2).await?;
        let ended = browser_device(&auth, 3).await?;
        let idle = browser_device(&auth, 4).await?;
        let other = auth_json(
            &auth,
            (Method::POST, "/me/sessions"),
            json!({"method":"password", "login":"bob", "password":"test-password"}),
            None,
            StatusCode::CREATED,
        )
        .await?;
        let account = token_sub(&current)?;
        let path = format!("/me/sessions/{}", token_sid(&ended)?);
        let bearer = Some(token(&current)?);
        auth_json(
            &auth,
            (Method::DELETE, &path),
            Value::Null,
            bearer,
            StatusCode::OK,
        )
        .await?;
        leave_unused(&auth, token_sid(&idle)?).await?;
        let inbound = AccountInbound::new(auth.clone());
        let database = auth.database.connection();
        let idle_limit = auth.settings.browser_idle;

        assert!(session_is_live_in(database, account, token_sid(&current)?, idle_limit).await?);
        for session in [
            Uuid::now_v7(),
            token_sid(&other)?,
            token_sid(&ended)?,
            token_sid(&idle)?,
        ] {
            let refused = inbound
                .change_session(account, session, SecondStepPass::Passed)
                .await;
            assert!(
                matches!(refused, Err(InboundError::NotFound)),
                "{refused:?}"
            );
            assert!(!session_is_live_in(database, account, session, idle_limit).await?);
        }
        delete_account(&harness.state, account).await?;
        let refused = inbound
            .change_session(account, token_sid(&current)?, SecondStepPass::Passed)
            .await;
        assert!(
            matches!(refused, Err(InboundError::AccountDeleted)),
            "{refused:?}"
        );
        assert!(!session_is_live_in(database, account, token_sid(&current)?, idle_limit).await?);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn live_sessions_in_returns_only_open_and_recently_used_sessions() -> Result<()> {
    with_database(async |db| {
        let (_harness, auth) = two_person_org(db).await?;
        let current = browser_device(&auth, 2).await?;
        let ended = browser_device(&auth, 3).await?;
        let idle = browser_device(&auth, 4).await?;
        let path = format!("/me/sessions/{}", token_sid(&ended)?);
        auth_json(
            &auth,
            (Method::DELETE, &path),
            Value::Null,
            Some(token(&current)?),
            StatusCode::OK,
        )
        .await?;
        leave_unused(&auth, token_sid(&idle)?).await?;
        let ids = [
            Uuid::now_v7(),
            token_sid(&current)?,
            token_sid(&ended)?,
            token_sid(&idle)?,
        ];
        assert_eq!(
            live_sessions_in(
                auth.database.connection(),
                auth.clock.now(),
                &ids,
                auth.settings.browser_idle
            )
            .await?,
            HashSet::from([token_sid(&current)?]),
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn delete_account_sessions_for_set_up_ends_session_signed_in_after_cutoff() -> Result<()> {
    with_database(async |db| {
        let (harness, auth) = profile_account(db).await?;
        let cutoff = harness.state.clock.now() - Duration::from_secs(3600);
        let kept = browser_device(&auth, 2).await?;
        let later = browser_device(&auth, 3).await?;

        let ended = AccountInbound::new(auth.clone())
            .delete_account_sessions(
                token_sub(&kept)?,
                Some(token_sid(&kept)?),
                SessionsEnd::SecondStepSetUp,
                cutoff.into(),
            )
            .await?;

        assert_eq!(ended.sessions, [token_sid(&later)?]);
        Ok(())
    })
    .await
}

async fn mark(
    auth: &AuthState,
    tokens: &Value,
    pass: SecondStepPass,
) -> Result<lorebay_auth::ChangedSession> {
    Ok(AccountInbound::new(auth.clone())
        .change_session(token_sub(tokens)?, token_sid(tokens)?, pass)
        .await?)
}

async fn two_person_org(db: &TestDatabase) -> Result<(AuthHarness, AuthState)> {
    let harness = AuthHarness::new(db).await?;
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, _) = harness.apply_org(org, "org-a", &["alice", "bob"]).await?;
    Ok((harness, auth))
}

/// The API cannot age a session, so the row is written directly.
async fn leave_unused(auth: &AuthState, session: Uuid) -> Result<()> {
    let update = Query::update()
        .table(Alias::new("session"))
        .value(
            Alias::new("last_used_at"),
            chrono::DateTime::UNIX_EPOCH.fixed_offset(),
        )
        .and_where(Expr::col(Alias::new("id")).eq(session))
        .to_owned();
    let transaction = auth.database.begin_write().await?;
    transaction.execute(&update).await?;
    auth.database.commit_write(transaction).await?;
    Ok(())
}
