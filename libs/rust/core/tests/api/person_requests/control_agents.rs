use anyhow::{Context, Result};
use lorebay_core::{
    AgentAdmissionInput, Caller, PageOptions, SpaceMemberFilters, agent_join_code,
    list_space_members, rename_agent_memberships, resolve_space,
};
use serde_json::json;

use super::super::helpers::{Fixture, SPACE, browser, with_postgres, with_sqlite};
use super::control_changes::{approve, ask_on, request, step_up_state};

#[tokio::test]
async fn approve_request_removes_original_agent_after_rename() {
    with_postgres(async |fixture| removes_original(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| removes_original(fixture).await.unwrap()).await;
}

async fn removes_original(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let target = fixture.agent_named(&fixture.person, "Worker").await;
    let asked = ask_on(
        &fixture.state,
        &fixture.agent,
        SPACE,
        ("remove_agent", json!({"agent":"Worker"})),
    )
    .await?;
    rename(fixture, &target).await?;
    let stranger = fixture.agent_named(&fixture.person, "Worker").await;
    let read = request(fixture, &asked.request.details.id).await?;
    let words = serde_json::to_value(read.details.words)?;
    assert_eq!(words["action"], "Remove Renamed from Team");
    approve(
        &step_up_state(fixture),
        &browser(&fixture.person),
        &asked.request.details.id,
    )
    .await?;
    let ids = agent_ids(fixture).await?;
    assert!(!ids.contains(&target.agent()?.to_owned()));
    assert!(ids.contains(&stranger.agent()?.to_owned()));
    Ok(())
}

async fn agent_ids(fixture: &Fixture) -> Result<Vec<String>> {
    let page = list_space_members(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, lorebay_http::PageSizes::default())?,
        SpaceMemberFilters::default(),
    )
    .await?;
    Ok(page
        .items
        .into_iter()
        .flat_map(|group| group.agents.into_iter().map(|member| member.agent.id))
        .collect())
}

async fn rename(fixture: &Fixture, caller: &Caller) -> Result<()> {
    let mut agent = caller.agent.clone().context("an agent caller")?;
    agent.name = "Renamed".into();
    fixture
        .state
        .run_write(async |write| {
            let space = resolve_space(write.transaction(), caller, SPACE).await?;
            let code = agent_join_code(write.transaction(), &caller.tenant_id, &space.id).await?;
            write
                .begin_agent_join(caller, &space.id, &agent.name, false)
                .await?;
            let input = AgentAdmissionInput::builder()
                .agent(agent.clone())
                .code(code)
                .now(lorebay_types::now_millis()?)
                .graph_changed(true)
                .build();
            rename_agent_memberships(write, caller, input).await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
}
