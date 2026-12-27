use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_auth::AuthState;
use lorebay_core::{NewSpace, SpaceJoinPrompt, create_space_as_owner, get_space_join_prompt};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, auth_json, cli_sign_in, past_org_id, register_and_authorize_with,
    response_json, timers_with_retention, token, token_sid, with_database,
};
use super::named_agents::{
    agent_org, connection_history, declared_connection, exchanged_run, join, seed_org_admin,
    team_prompt,
};
use super::tokens::{exchange_code_response, token_caller};

#[tokio::test]
async fn join_space_suggests_plugin_when_claude_code_first_joins() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;

        let joined = join_team(&auth, &tool, &prompt).await?;

        let source_ref = &auth.library.settings().source_ref;
        assert_eq!(
            joined["plugin_suggestion"]["command"],
            format!(
                "claude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#{source_ref}"
            )
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_no_plugin_when_claude_code_was_connected_before() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        claude_code(&auth, &alice).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let second = claude_code(&auth, &alice).await?;

        let joined = join_team(&auth, &second, &prompt).await?;

        assert_eq!(joined.get("plugin_suggestion"), None);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_plugin_on_first_connection_beside_second_organization() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (first, other) = (past_org_id(1), past_org_id(2));
        harness.create_org(first, "org-a").await?;
        harness.create_org(other, "org-b").await?;
        let (auth, _) = harness.apply_org(first, "org-a", &["alice"]).await?;
        let (elsewhere, _) = harness.apply_org(other, "org-b", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let other_alice = cli_sign_in(&elsewhere, "alice").await?;
        let second = claude_code(&elsewhere, &other_alice).await?;

        for (org, state, person, connection) in [
            ("org-a", &auth, &alice, &tool),
            ("org-b", &elsewhere, &other_alice, &second),
        ] {
            assert!(join_prompt_suggests(state, person, org, "claude-code").await?);
            let path = format!("/namespaces/{org}/sign-ins/{}", token_sid(connection)?);
            let sign_in = auth_json(
                state,
                (Method::GET, &path),
                Value::Null,
                Some(token(person)?),
                StatusCode::OK,
            )
            .await?;
            assert!(sign_in["plugin_request"].is_string(), "{sign_in}");
        }
        let joined = join_team(&auth, &tool, &prompt).await?;
        assert!(joined["plugin_suggestion"].is_object(), "{joined}");
        let later = token_caller(&elsewhere, token(&second)?, "org-b").await?;
        let due = lorebay_auth::plugin_suggestion_due(&elsewhere, &later).await?;
        assert!(due.is_none());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_plugin_when_earlier_sign_in_is_past_retention() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let earlier = claude_code(&auth, &alice).await?;
        let sid = token_sid(&earlier)?;
        auth_json(
            &auth,
            (
                Method::POST,
                &format!("/namespaces/org-a/sign-ins/{sid}/disconnect"),
            ),
            json!({"confirm":true}),
            Some(token(&alice)?),
            StatusCode::OK,
        )
        .await?;
        harness
            .clock
            .set(auth.clock.now() + auth.agent_timers.ended_shown_for + Duration::from_secs(1));
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;

        let joined = join_team(&auth, &tool, &prompt).await?;

        assert!(joined["plugin_suggestion"].is_object(), "{joined}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_plugin_beside_expired_second_organization() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (first, other) = (past_org_id(1), past_org_id(2));
        harness.create_org(first, "org-a").await?;
        harness.create_org(other, "org-b").await?;
        let (auth, _) = harness.apply_org(first, "org-a", &["alice"]).await?;
        let (elsewhere, _) = harness.apply_org(other, "org-b", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let second = claude_code(&elsewhere, &cli_sign_in(&elsewhere, "alice").await?).await?;
        expire_sign_in(&auth, &second).await?;

        let joined = join_team(&auth, &tool, &prompt).await?;

        assert!(joined["plugin_suggestion"].is_object(), "{joined}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_plugin_beside_run_in_second_organization() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.fresh_for = Some("15m".into());
        let config = harness.state.config.clone();
        let store = harness.store.clone();
        harness.configure(config, store, Vec::new()).await?;
        let (first, other) = (past_org_id(1), past_org_id(2));
        harness.create_org(first, "org-a").await?;
        harness.create_org(other, "org-b").await?;
        let (auth, _) = harness.apply_org(first, "org-a", &["alice"]).await?;
        let (elsewhere, _) = harness.apply_org(other, "org-b", &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        leave_run_alone(&elsewhere).await?;

        let joined = join_team(&auth, &tool, &prompt).await?;

        assert!(joined["plugin_suggestion"].is_object(), "{joined}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_plugin_after_earlier_run_in_second_organization() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.fresh_for = Some("15m".into());
        let config = harness.state.config.clone();
        let store = harness.store.clone();
        let retention = timers_with_retention(Duration::from_secs(3_600));
        harness
            .configure_with_timers(config, retention, store, Vec::new())
            .await?;
        let (first, other) = (past_org_id(1), past_org_id(2));
        harness.create_org(first, "org-a").await?;
        harness.create_org(other, "org-b").await?;
        let (auth, _) = harness.apply_org(first, "org-a", &["alice"]).await?;
        let (elsewhere, _) = harness.apply_org(other, "org-b", &["alice"]).await?;
        leave_run_alone(&elsewhere).await?;
        harness
            .clock
            .set(auth.clock.now() + Duration::from_secs(3_601));
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;

        let joined = join_team(&auth, &tool, &prompt).await?;

        assert!(joined["plugin_suggestion"].is_object(), "{joined}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn get_sign_in_holds_plugin_request_for_sponsor_alone() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice", "bob"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let manager = token_caller(&auth, token(&alice)?, "org-a").await?;
        seed_org_admin(&harness, &manager.person_id).await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &bob).await?;
        join_team(&auth, &tool, &prompt).await?;
        let sid = token_sid(&tool)?;

        let own = connection_history(&auth, &bob, sid).await?;
        let managers = connection_history(&auth, &alice, sid).await?;

        assert!(own["plugin_request"].is_string());
        assert_eq!(managers.get("plugin_request"), None);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn join_space_suggests_plugin_when_codex_first_joins_after_claude_code() -> Result<()> {
    with_database(async |db| {
        let (harness, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        claude_code(&auth, &alice).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let first_codex = codex(&auth, &alice).await?;

        let joined = join_team(&auth, &first_codex, &prompt).await?;

        let source_ref = &auth.library.settings().source_ref;
        assert_eq!(
            joined["plugin_suggestion"]["command"],
            format!(
                "codex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref {source_ref} && codex plugin add lorebay@lorebay"
            )
        );
        let message = joined["plugin_suggestion"]["message"].as_str().unwrap_or("");
        assert!(
            message.contains("Codex shows the plugin's hooks for you to review. They run only if you trust them."),
            "{message}"
        );

        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let second_codex = codex(&auth, &alice).await?;
        let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
        let second = join(&auth, token(&second_codex)?, target, "Beta", StatusCode::OK).await?;
        assert_eq!(second.get("plugin_suggestion"), None);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn plugin_request_is_withdrawn_once_plugin_asks_to_renew_claims() -> Result<()> {
    with_database(async |db| {
        let (_, auth, _) = agent_org(db, &["alice"]).await?;
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        let tool = claude_code(&auth, &alice).await?;
        join_team(&auth, &tool, &prompt).await?;
        assert!(join_prompt_suggests(&auth, &alice, "org-a", "claude-code").await?);
        assert!(!join_prompt_suggests(&auth, &alice, "org-a", "codex").await?);

        auth_json(
            &auth,
            (
                Method::POST,
                "/namespaces/org-a/sign-ins/current/renewal-token",
            ),
            json!({}),
            Some(token(&tool)?),
            StatusCode::OK,
        )
        .await?;

        let sign_in = connection_history(&auth, &alice, token_sid(&tool)?).await?;
        assert_eq!(sign_in.get("plugin_request"), None);
        assert!(!join_prompt_suggests(&auth, &alice, "org-a", "claude-code").await?);
        Ok(())
    })
    .await
}

/// Leaves alice an unattended run of Claude Code in org-b, and no tool there.
async fn leave_run_alone(auth: &AuthState) -> Result<()> {
    let alice = cli_sign_in(auth, "alice").await?;
    let owner = token_caller(auth, token(&alice)?, "org-b").await?;
    create_space_as_owner(&auth.library, &owner, NewSpace::new("Ops".into(), None)?).await?;
    let ops = get_space_join_prompt(&auth.library, &owner, "ops").await?;
    let metadata = json!({"client_name": "Workbench", "software_id": "claude-code",
        "redirect_uris": [OAUTH_REDIRECT], "token_endpoint_auth_method": "none"});
    let (client, code) = register_and_authorize_with(auth, token(&alice)?, metadata).await?;
    let response = exchange_code_response(auth, &client, &code).await?;
    let tool = response_json(response, StatusCode::OK).await?;
    let path = format!("/namespaces/org-b/spaces/{}/join", ops.space.id);
    let join = (Method::POST, path.as_str());
    let body = json!({"name": "Moss", "code": ops.join_code});
    auth_json(auth, join, body, Some(token(&tool)?), StatusCode::OK).await?;
    exchanged_run(auth, ("org-b", &client), json!({})).await?;
    let sid = token_sid(&tool)?;
    let path = format!("/namespaces/org-b/sign-ins/{sid}/disconnect");
    let disconnect = (Method::POST, path.as_str());
    let body = json!({"confirm": true});
    auth_json(auth, disconnect, body, Some(token(&alice)?), StatusCode::OK).await?;
    Ok(())
}

// Waiting out the refresh lifetime would expire the first organization's sign-in too.
async fn expire_sign_in(auth: &AuthState, tool: &Value) -> Result<()> {
    let passed = (DateTime::<Utc>::from(auth.clock.now()) - TimeDelta::seconds(1)).fixed_offset();
    let transaction = auth.database.begin_write().await?;
    transaction
        .execute(
            &Query::update()
                .table(Alias::new("agent_sign_in"))
                .value(Alias::new("refresh_expires_at"), Expr::value(passed))
                .and_where(Expr::col(Alias::new("id")).eq(token_sid(tool)?))
                .to_owned(),
        )
        .await?;
    auth.database.commit_write(transaction).await?;
    Ok(())
}

async fn claude_code(auth: &AuthState, person: &Value) -> Result<Value> {
    declared_connection(auth, token(person)?, "Claude Code", "claude-code").await
}

async fn codex(auth: &AuthState, person: &Value) -> Result<Value> {
    declared_connection(auth, token(person)?, "Codex", "codex").await
}

async fn join_team(auth: &AuthState, tool: &Value, prompt: &SpaceJoinPrompt) -> Result<Value> {
    let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
    join(auth, token(tool)?, target, "Alpha", StatusCode::OK).await
}

async fn join_prompt_suggests(
    auth: &AuthState,
    person: &Value,
    org: &str,
    tool: &str,
) -> Result<bool> {
    let caller = token_caller(auth, token(person)?, org).await?;
    lorebay_auth::plugin_suggested(
        &auth.database,
        (&caller.tenant_id, caller.person_id.as_str(), tool),
        auth.clock.now(),
        auth.agent_timers.unused,
    )
    .await
    .context("join prompt check")
}
