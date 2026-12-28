use anyhow::Result;
use axum::http::StatusCode;
use lorebay_auth::AuthState;
use lorebay_core::SpaceJoinPrompt;
use serde_json::Value;

use super::helpers::{cli_sign_in, token, token_sid, with_database};
use super::named_agents::{
    agent_org, connection_history, declared_connection, join, seed_org_admin, team_prompt,
};
use super::tokens::token_caller;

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

// Waiting out the refresh lifetime would expire the first organization's sign-in too.

async fn claude_code(auth: &AuthState, person: &Value) -> Result<Value> {
    declared_connection(auth, token(person)?, "Claude Code", "claude-code").await
}

async fn join_team(auth: &AuthState, tool: &Value, prompt: &SpaceJoinPrompt) -> Result<Value> {
    let target = (prompt.space.id.as_str(), prompt.join_code.as_str());
    join(auth, token(tool)?, target, "Alpha", StatusCode::OK).await
}
