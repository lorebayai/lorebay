use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use lorebay_auth::AuthState;
use lorebay_core::{Caller, SpaceJoinPrompt, SpaceRole, add_space_member};
use lorebay_types::Parts;
use serde_json::{Value, json};

use super::helpers::{
    AuthHarness, TestDatabase, aligned_now, cli_sign_in, resolve_agent, token, with_database,
};
use super::named_agents::{
    agent_org, connect_posting_sign_in, connection, create_named_task, seed_joined_agent, start,
    start_query, team_prompt,
};
use super::tokens::token_caller;

pub(super) struct Team {
    pub harness: AuthHarness,
    pub auth: AuthState,
    pub parts: Parts,
    pub alice: Value,
    pub prompt: SpaceJoinPrompt,
    pub now: SystemTime,
}

pub(super) struct Chat {
    pub tool: Value,
    pub caller: Caller,
}

impl Team {
    pub async fn new(db: &TestDatabase, people: &[&str]) -> Result<Self> {
        let (harness, auth, parts) = agent_org(db, people).await?;
        let now = aligned_now()?;
        harness.clock.set(now);
        let alice = cli_sign_in(&auth, "alice").await?;
        let prompt = team_prompt(&auth, &alice).await?;
        Ok(Self {
            harness,
            auth,
            parts,
            alice,
            prompt,
            now,
        })
    }

    pub async fn chat(&self, person: &Value, prompt: &SpaceJoinPrompt, name: &str) -> Result<Chat> {
        let tool = connection(&self.auth, token(person)?, &format!("{name} tool")).await?;
        seed_joined_agent(&self.auth, prompt, &tool, name).await?;
        let caller = resolve_agent(&self.parts, token(&tool)?)
            .await?
            .context("agent caller")?;
        Ok(Chat { tool, caller })
    }

    async fn task_started(
        &self,
        chat: &Chat,
        space: &str,
        title: &str,
        minutes_ago: u64,
    ) -> Result<String> {
        self.harness
            .clock
            .set(self.now - Duration::from_secs(minutes_ago * 60));
        let task = create_named_task(&self.auth.library, &chat.caller, space, title).await?;
        self.harness.clock.set(self.now);
        Ok(task.key)
    }
}

#[tokio::test]
async fn session_start_names_what_persons_other_agents_hold() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        let claude = team
            .chat(&team.alice, &team.prompt, "Claude Code")
            .await?;
        let codex = team.chat(&team.alice, &team.prompt, "Codex").await?;
        let space = &team.prompt.space.id;
        let title = "Book van for the christening";
        let key = team.task_started(&claude, space, title, 11).await?;

        let response = start(&team.auth, token(&codex.tool)?, "").await?;

        let item = &response["other_agent_tasks"]["items"][0];
        assert_eq!(item["key"], key);
        assert_eq!(item["agent_name"], "Claude Code");
        assert_eq!(item["state"], "working");
        assert_eq!(item["started"], "11 minutes ago");
        let started_at = item["started_at"].as_str().context("start time")?;
        assert_eq!(
            DateTime::parse_from_rfc3339(started_at)?,
            DateTime::<Utc>::from(team.now - Duration::from_secs(660))
        );
        assert_eq!(response["tasks"], json!([]));
        let part = format!(
            "Your person's other agents in Team:\n{key} · {title} · Claude Code · Working · started 11 minutes ago"
        );
        let text = response["text"].as_str().context("text")?;
        assert!(text.contains(&part), "{text}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_names_no_task_to_teammates_agent() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice", "bob"]).await?;
        let owner = token_caller(&team.auth, token(&team.alice)?, "org-a").await?;
        let space = &team.prompt.space.id;
        add_space_member(
            &team.auth.library,
            &owner,
            space,
            "bob",
            SpaceRole::Contributor,
        )
        .await?;
        let bob = cli_sign_in(&team.auth, "bob").await?;
        let claude = team.chat(&team.alice, &team.prompt, "Claude Code").await?;
        let quill = team.chat(&bob, &team.prompt, "Quill").await?;
        let title = "Book van for the christening";
        team.task_started(&claude, space, title, 11).await?;

        let response = start(&team.auth, token(&quill.tool)?, "").await?;

        assert!(response.get("other_agent_tasks").is_none(), "{response}");
        assert!(!response.to_string().contains(title), "{response}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_names_no_other_agent_task_to_posting_sign_in() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        let tool = connection(&team.auth, token(&team.alice)?, "Workbench").await?;
        seed_joined_agent(&team.auth, &team.prompt, &tool, "Harbor").await?;
        let claude = team.chat(&team.alice, &team.prompt, "Claude Code").await?;
        let title = "Book van for the christening";
        team.task_started(&claude, &team.prompt.space.id, title, 11)
            .await?;
        let posting = connect_posting_sign_in(&team.auth, &team.alice, &team.prompt).await?;

        let response =
            start_query(&team.auth, token(&posting)?, "?space=team", StatusCode::OK).await?;

        assert!(response.get("other_agent_tasks").is_none(), "{response}");
        assert!(!response.to_string().contains(title), "{response}");
        Ok(())
    })
    .await
}
