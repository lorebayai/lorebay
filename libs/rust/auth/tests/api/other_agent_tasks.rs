use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use lorebay_auth::{AuthState, space_context_response};
use lorebay_core::{
    CallTarget, Caller, DeliveryAgentSource, DeliveryMode, DeliveryRequest, NewSpace,
    SessionDelivery, SpaceJoinPrompt, SpaceRole, add_space_member, create_space_as_owner,
    deliver_session, get_space_join_prompt,
};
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

    pub async fn space(&self, name: &str) -> Result<SpaceJoinPrompt> {
        let owner = token_caller(&self.auth, token(&self.alice)?, "org-a").await?;
        let space = create_space_as_owner(
            &self.auth.library,
            &owner,
            NewSpace::new(name.into(), None)?,
        )
        .await?;
        Ok(get_space_join_prompt(&self.auth.library, &owner, &space.id).await?)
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

/// What an agent reads on its first work in another space.
async fn switch_to(team: &Team, caller: &Caller, space: &str) -> Result<Value> {
    let delivery = deliver_session(
        &team.auth.library,
        caller,
        CallTarget::Space(space),
        DeliveryRequest::builder()
            .mode(DeliveryMode::Ordinary)
            .selection(DeliveryAgentSource::Implicit)
            .session(Some("later chat".to_owned()))
            .build(),
    )
    .await?;
    let Some(SessionDelivery::Context(context)) = delivery else {
        anyhow::bail!("expected the space's context, got {delivery:?}");
    };
    let answer =
        space_context_response(*context).map_err(|problem| anyhow::anyhow!("{problem:?}"))?;
    Ok(serde_json::to_value(answer)?)
}

fn titles(response: &Value) -> Result<Vec<&Value>> {
    let items = response["other_agent_tasks"]["items"]
        .as_array()
        .context("other agents' tasks")?;
    Ok(items.iter().map(|item| &item["title"]).collect())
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
async fn session_start_counts_other_agent_tasks_past_five() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        let claude = team.chat(&team.alice, &team.prompt, "Claude Code").await?;
        let codex = team.chat(&team.alice, &team.prompt, "Codex").await?;
        for minutes_ago in 1..=6 {
            let title = format!("Job from {minutes_ago} minutes ago");
            team.task_started(&claude, &team.prompt.space.id, &title, minutes_ago)
                .await?;
        }

        let response = start(&team.auth, token(&codex.tool)?, "").await?;

        let newest: Vec<_> = (1..=5)
            .map(|minutes| json!(format!("Job from {minutes} minutes ago")))
            .collect();
        assert_eq!(titles(&response)?, newest.iter().collect::<Vec<_>>());
        assert_eq!(response["other_agent_tasks"]["more"], 1);
        let text = response["text"].as_str().context("text")?;
        assert!(text.contains("5 minutes ago\nand 1 more"), "{text}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_names_no_other_agent_task_to_posting_sign_in() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        // The posting sign-in below is Workbench's, and an agent keeps one vendor.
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

#[tokio::test]
async fn switching_space_names_what_other_agents_hold_there() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        let events = team.space("Events").await?;
        let claude = team.chat(&team.alice, &team.prompt, "Claude Code").await?;
        let codex = team.chat(&team.alice, &team.prompt, "Codex").await?;
        seed_joined_agent(&team.auth, &events, &claude.tool, "Claude Code").await?;
        seed_joined_agent(&team.auth, &events, &codex.tool, "Codex").await?;
        team.task_started(&claude, &team.prompt.space.id, "Plan the rota", 20)
            .await?;
        let title = "Book van for the christening";
        team.task_started(&claude, &events.space.id, title, 11)
            .await?;

        let response = switch_to(&team, &codex.caller, &events.space.id).await?;

        assert_eq!(titles(&response)?, [&json!(title)]);
        let text = response["text"].as_str().context("text")?;
        assert!(
            text.contains("Your person's other agents in Events:"),
            "{text}"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn other_agent_tasks_stay_out_of_unjoined_space_and_posting_switch() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        let events = team.space("Events").await?;
        let tool = connection(&team.auth, token(&team.alice)?, "Workbench").await?;
        seed_joined_agent(&team.auth, &team.prompt, &tool, "Harbor").await?;
        seed_joined_agent(&team.auth, &events, &tool, "Harbor").await?;
        let claude = team.chat(&team.alice, &team.prompt, "Claude Code").await?;
        seed_joined_agent(&team.auth, &events, &claude.tool, "Claude Code").await?;
        let codex = team.chat(&team.alice, &team.prompt, "Codex").await?;
        let title = "Book van for the christening";
        team.task_started(&claude, &events.space.id, title, 11)
            .await?;
        let posting = connect_posting_sign_in(&team.auth, &team.alice, &team.prompt).await?;
        let poster = resolve_agent(&team.parts, token(&posting)?)
            .await?
            .context("posting caller")?;

        let here = start(&team.auth, token(&codex.tool)?, "").await?;
        let there = start_query(
            &team.auth,
            token(&codex.tool)?,
            &format!("?space={}", events.space.id),
            StatusCode::NOT_FOUND,
        )
        .await?;
        let switched = switch_to(&team, &poster, &events.space.id).await?;

        assert!(here.get("other_agent_tasks").is_none(), "{here}");
        assert!(switched.get("other_agent_tasks").is_none(), "{switched}");
        for response in [here, there, switched] {
            assert!(!response.to_string().contains(title), "{response}");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn session_start_keeps_own_tasks_within_plugin_cut() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db, &["alice"]).await?;
        let claude = team.chat(&team.alice, &team.prompt, "Claude Code").await?;
        let codex = team.chat(&team.alice, &team.prompt, "Codex").await?;
        let space = &team.prompt.space.id;
        for number in 1..=5 {
            let title = format!("Other job {number}");
            team.task_started(&claude, space, &title, number).await?;
        }
        for number in 1..=30 {
            let title = format!("Own job {number}");
            team.task_started(&codex, space, &title, number).await?;
        }

        let response = start(&team.auth, token(&codex.tool)?, "").await?;

        // The plugin adds " (task_id: <id>)" to every line and cuts past 1,999 bytes.
        let listed =
            response["tasks"].as_array().context("own tasks")?.len() + titles(&response)?.len();
        let text = response["text"].as_str().context("text")?;
        let tasks = text.split("\n\n").find(|part| part.contains("Own job"));
        let drawn = tasks.context("the tasks part")?.len() + 38 * listed;
        assert!(drawn <= 1999, "{drawn} bytes");
        Ok(())
    })
    .await
}
