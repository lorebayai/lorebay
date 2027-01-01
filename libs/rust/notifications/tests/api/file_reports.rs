use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use lorebay_core::{
    AgentAdmissionInput, AgentIdentity, Caller, FILE_REPORTED, FileAt, LinkAddress, LinkText,
    LogHandler, NewAgentFileLink, OrgRole, Position, RemovalConfirmation, SpaceMemberError,
    SpaceRole, TaskTarget, TaskTitle, TenantKind, Write, add_space_member, admit_named_agent,
    agent_join_code, create_task, link_agent_file, people_in_tenant, read_events,
    remove_space_member, report_file_link, resolve_space,
};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::core_types;
use uuid::Uuid;

use super::helpers::{InboxHarness, TestDatabase, until, with_database};
use super::pipeline::{Directory, commit_part, consumer};

async fn person_caller(
    db: &TestDatabase,
    harness: &InboxHarness,
    username: &str,
) -> Result<Caller> {
    let person = people_in_tenant(db.database.connection(), &harness.tenant.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == username)
        .context("missing person")?;
    Ok(Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(person.id)
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .build())
}

async fn admit_agent(write: &mut Write<'_>, agent: &Caller, space: &str) -> Result<()> {
    let target = resolve_space(write.transaction(), agent, space).await?;
    let named = agent.agent.clone().context("an agent caller")?;
    let code = agent_join_code(write.transaction(), &agent.tenant_id, &target.id).await?;
    write
        .begin_agent_join(agent, &target.id, &named.name, true)
        .await?;
    let admission = AgentAdmissionInput {
        graph_changed: false,
        agent: named,
        code,
        held: None,
        now: lorebay_types::now_millis()?,
    };
    admit_named_agent(write, agent, admission).await?;
    Ok(())
}

async fn record_reported_link(
    db: &TestDatabase,
    harness: &InboxHarness,
) -> Result<(Caller, Caller, lorebay_core::AgentFileLinkOutcome)> {
    harness.space("alice").await?;
    let alice = person_caller(db, harness, "alice").await?;
    let bob = person_caller(db, harness, "bob").await?;
    add_space_member(&db.library, &alice, "alice", "bob", SpaceRole::Owner).await?;
    let agent = Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(alice.person_id())
        .agent(Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "link-agent".to_owned(),
        }))
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .build();
    db.library
        .run_write(async |write| admit_agent(write, &agent, "alice").await)
        .await?;
    let title = TaskTitle::try_from("Link work".to_owned())?;
    let task = db
        .library
        .run_write(async |write| create_task(write, &agent, "alice", title).await)
        .await?;
    let link = db
        .library
        .run_write(async |write| {
            let target = TaskTarget::builder()
                .path_space(None)
                .task_id(task.task_id.expose().as_str())
                .build();
            let input = NewAgentFileLink::builder()
                .address(LinkAddress::try_from("https://example.com/doc".to_owned())?)
                .title(Some(LinkText::try_from("Design doc".to_owned())?))
                .build();
            Ok::<_, anyhow::Error>(link_agent_file(write, &agent, target, input).await?)
        })
        .await?;
    let at = FileAt {
        space: "alice",
        file: &link.file.key,
    };
    db.library
        .run_write(async |write| report_file_link(write, &bob, at).await)
        .await?;
    Ok((alice, bob, link))
}

#[tokio::test]
async fn file_reported_creates_sponsor_inbox_update_and_hides_when_removed() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let (_, bob, link) = record_reported_link(db, &harness).await?;
        let events = until(async || {
            let mut events = read_events(db.database.connection(), Position::START, 100).await?;
            events.retain(|event| event.kind == FILE_REPORTED.name);
            Ok((events.len() == 1).then_some(events))
        })
        .await?;
        let directory = Directory {
            accounts: HashMap::from([(harness.person, harness.account)]),
            ..Directory::default()
        };
        let producer = consumer(
            core_types(),
            directory,
            Arc::new(InProcessLiveBus::new(100)),
            0,
        )?;
        db.register(producer.clone()).await?;
        let read = producer.read(&db.database, &events).await?;
        commit_part(&db.database, &producer, &events[0], &read, None).await?;
        let (status, inbox) = harness
            .get_uri("/namespaces/team/inbox", "password:alice")
            .await?;
        assert_eq!(status, StatusCode::OK);
        let item = &inbox["items"][0];
        assert_eq!(item["record_key"], link.file.key, "{inbox}");
        assert_eq!(item["record_id"], link.file.id, "{inbox}");
        assert!(
            item["text"].as_str().unwrap().contains("can't open"),
            "{item}"
        );
        let Err(SpaceMemberError::ConfirmPreview(preview)) = remove_space_member(
            &db.library,
            &bob,
            "alice",
            "alice",
            RemovalConfirmation::Preview,
        )
        .await
        else {
            anyhow::bail!("expected removal preview");
        };
        remove_space_member(
            &db.library,
            &bob,
            "alice",
            "alice",
            RemovalConfirmation::Confirmed(preview.confirmation),
        )
        .await?;
        let (_, after) = harness
            .get_uri("/namespaces/team/inbox", "password:alice")
            .await?;
        assert_eq!(after["items"].as_array().unwrap().len(), 0, "{after}");
        Ok(())
    })
    .await
}
