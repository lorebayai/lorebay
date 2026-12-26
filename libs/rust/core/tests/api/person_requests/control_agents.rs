use anyhow::{Context, Result};
use lorebay_core::{
    AgentAdmissionInput, Caller, PageOptions, PersonRequestStatus, SpaceMemberFilters, SpaceRole,
    WriteOperation, agent_join_code, list_space_members, remove_agent, rename_agent_memberships,
    resolve_space,
};
use serde_json::json;

use super::super::helpers::{Fixture, Records, SPACE, browser, with_postgres, with_sqlite};
use super::control_changes::{approve, ask_on, assert_resolved};
use super::writes::{member, person};

#[tokio::test]
async fn approve_request_removes_agent_when_agent_asked() {
    with_postgres(async |fixture| removes_agent(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| removes_agent(fixture).await.unwrap()).await;
}

async fn removes_agent(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let sponsor = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let target = fixture.agent_named(&sponsor, "Worker").await;
    let other = fixture.agent_named(&sponsor, "Other").await;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let raised = ask_on(
        &state,
        &fixture.agent,
        SPACE,
        ("remove_agent", json!({"agent":target.agent()?})),
    )
    .await?;
    let before = agent_ids(fixture).await?;
    assert!(before.contains(&target.agent()?.to_owned()));
    assert_resolved(
        &approve(
            &state,
            &browser(&fixture.person),
            &raised.request.details.id,
        )
        .await?,
    );
    let after = agent_ids(fixture).await?;
    assert!(!after.contains(&target.agent()?.to_owned()));
    remove_agent(
        &state,
        &browser(&fixture.person),
        SPACE,
        other.agent()?,
        true,
    )
    .await?;
    let records = records
        .lock()
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let changes = records
        .iter()
        .flatten()
        .filter(|record| record.operation == WriteOperation::RemoveAgent)
        .collect::<Vec<_>>();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].caller, changes[1].caller);
    assert_eq!(
        changes[0].metadata["effects"],
        changes[1].metadata["effects"]
    );
    assert_eq!(
        changes[0].metadata["request"],
        json!(raised.request.details.id)
    );
    assert_eq!(
        changes[0].metadata["asked_by"],
        json!(fixture.agent.agent()?)
    );
    Ok(())
}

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
    approve(
        &fixture.state,
        &browser(&fixture.person),
        &asked.request.details.id,
    )
    .await?;
    let ids = agent_ids(fixture).await?;
    assert!(!ids.contains(&target.agent()?.to_owned()));
    assert!(ids.contains(&stranger.agent()?.to_owned()));
    Ok(())
}

#[tokio::test]
async fn approve_request_resolves_when_agent_is_already_out() {
    with_postgres(async |fixture| already_out(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| already_out(fixture).await.unwrap()).await;
}

async fn already_out(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let target = fixture.agent_named(&fixture.person, "Worker").await;
    let asked = ask_on(
        &fixture.state,
        &fixture.agent,
        SPACE,
        ("remove_agent", json!({"agent":"Worker"})),
    )
    .await?;
    remove_agent(
        &fixture.state,
        &fixture.person,
        SPACE,
        target.agent()?,
        true,
    )
    .await?;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let outcome = approve(&state, &browser(&fixture.person), &asked.request.details.id).await?;
    assert_resolved(&outcome);
    assert!(
        !records
            .lock()
            .map_err(|error| anyhow::anyhow!(error.to_string()))?
            .iter()
            .flatten()
            .any(|record| record.operation == WriteOperation::RemoveAgent)
    );
    let (read, _) =
        lorebay_core::read_person_request_by_id(&state, &fixture.person, &asked.request.details.id)
            .await?;
    assert_eq!(read.details.status, PersonRequestStatus::Resolved);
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
