use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use lorebay_core::{
    AgentAdmissionInput, AgentIdentity, Caller, LogHandler, OrgRole, Position, ReviewerRef,
    TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, TaskTarget, TaskTitle,
    TenantKind, Write, admit_named_agent, agent_join_code, create_task, finish_task,
    people_in_tenant, read_events, resolve_space,
};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::core_types;
use lorebay_storage::{ErasureCause, Scope, ScopeKind};
use serde_json::json;
use uuid::Uuid;

use super::erasure::{erasure, tombstone};
use super::helpers::{InboxHarness, TestDatabase, until, with_database};
use super::pipeline::{Directory, commit_part, consumer};

const NEW_WORK: &str = "/namespaces/team/inbox?new_work=true";

#[tokio::test]
async fn list_inbox_new_work_holds_finished_task_until_its_results_are_marked_read() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        harness.space("alice").await?;
        let ready = finished_task(db, &harness, "alice", None).await?;
        let review = ReviewerRef::Id(harness.person.to_string());
        finished_task(db, &harness, "alice", Some(review)).await?;
        deliver_to_alice(db, &harness, 2).await?;
        let (_, listed) = harness.get_uri(NEW_WORK, "password:alice").await?;
        let (_, counted) = harness.get("team", "password:alice").await?;
        let task = json!({"task": ready});
        let (status, marked) = harness.mark_read("team", "password:alice", &task).await?;

        assert_eq!(listed["total"], 1, "{listed}");
        assert_eq!(listed["items"][0]["record_id"], ready);
        assert_eq!(listed["items"][0]["record_title"], "Ship it", "{listed}");
        assert_eq!(counted["new_work"], 1, "{counted}");
        assert_eq!((status, &marked["marked"]), (StatusCode::OK, &json!(1)));
        let (_, after) = harness.get_uri(NEW_WORK, "password:alice").await?;
        assert_eq!(after["total"], 0, "{after}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn list_inbox_names_task_of_update_outside_new_work() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        harness.space("alice").await?;
        let review = ReviewerRef::Id(harness.person.to_string());
        finished_task(db, &harness, "alice", Some(review)).await?;
        deliver_to_alice(db, &harness, 1).await?;

        let (_, all) = harness
            .get_uri("/namespaces/team/inbox", "password:alice")
            .await?;

        assert_eq!(all["items"][0]["record_title"], "Ship it", "{all}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mark_inbox_read_by_task_changes_only_the_callers_updates_in_its_org() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        harness.space("alice").await?;
        let ready = finished_task(db, &harness, "alice", None).await?;
        deliver_to_alice(db, &harness, 1).await?;
        let task = json!({"task": ready});

        let (_, by_bob) = harness.mark_read("team", "password:bob", &task).await?;
        let (_, elsewhere) = harness.mark_read("alice", "password:alice", &task).await?;

        assert_eq!(by_bob["marked"], 0, "{by_bob}");
        assert_eq!(elsewhere["marked"], 0, "{elsewhere}");
        let (_, counted) = harness.get("team", "password:alice").await?;
        assert_eq!(counted["new_work"], 1, "{counted}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mark_inbox_read_by_task_leaves_removed_task_unread() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        harness.space("alice").await?;
        let removed = finished_task(db, &harness, "alice", None).await?;
        let stored = deliver_to_alice(db, &harness, 1).await?;
        let scope = Scope::builder()
            .kind(ScopeKind::Record)
            .id(stored[0])
            .build();
        let removal = erasure(scope, Some(harness.tenant), ErasureCause::Removal);
        tombstone(db, &removal).await?;

        let task = json!({"task": removed});
        let (_, marked) = harness.mark_read("team", "password:alice", &task).await?;

        assert_eq!(marked["marked"], 0, "{marked}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn list_inbox_new_work_leaves_out_task_in_space_reader_cant_open() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        harness.space("bob").await?;
        let hidden = finished_task(db, &harness, "bob", None).await?;
        deliver_to_alice(db, &harness, 1).await?;

        let (_, listed) = harness.get_uri(NEW_WORK, "password:alice").await?;
        let (_, counted) = harness.get("team", "password:alice").await?;
        let task = json!({"task": hidden});
        let (_, marked) = harness.mark_read("team", "password:alice", &task).await?;

        assert_eq!(listed["total"], 0, "{listed}");
        assert_eq!(counted["new_work"], 0, "{counted}");
        assert_eq!(marked["marked"], 0, "{marked}");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn inbox_new_work_refuses_other_callers_and_shapes() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let id = "00000000000000000000000000";

        let (cli, by_cli) = harness.get_uri(NEW_WORK, "cli_sign_in:alice").await?;
        let read_too = format!("{NEW_WORK}&unread=false");
        let (unread, _) = harness.get_uri(&read_too, "password:alice").await?;

        assert_eq!(cli, StatusCode::FORBIDDEN);
        assert_eq!(by_cli["code"], "caller.browser_only");
        assert_eq!(unread, StatusCode::UNPROCESSABLE_ENTITY);
        for bad in [json!({"task": "T-1"}), json!({"task": id, "read": true})] {
            let (status, body) = harness.mark_read("team", "password:alice", &bad).await?;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        }
        Ok(())
    })
    .await
}

/// A task `username`'s agent finished in the space named after them; returns its public ID.
pub(super) async fn finished_task(
    db: &TestDatabase,
    harness: &InboxHarness,
    username: &str,
    reviewer: Option<ReviewerRef>,
) -> Result<String> {
    let connection = db.database.connection();
    let person = people_in_tenant(connection, &harness.tenant.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == username)
        .context("missing person")?;
    let agent = Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(person.id)
        .agent(Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "new-work-agent".to_owned(),
        }))
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .build();
    // The harness's auth library refuses an ask from an agent without a sign-in, as this one is.
    let library = &db.library;
    library
        .run_write(async |write| admit(write, &agent, username).await)
        .await?;
    let title = TaskTitle::try_from("Ship it".to_owned())?;
    let task = library
        .run_write(async |write| create_task(write, &agent, username, title).await)
        .await?;
    let id = task.task_id.expose().to_owned();
    let result = TaskResultDraft::builder()
        .headline(Some("Shipped".to_owned()))
        .build();
    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(TaskResultInput::try_new(result)?))
        .reviewer(reviewer)
        .build();
    let target = TaskTarget::builder()
        .path_space(None)
        .task_id(id.as_str())
        .build();
    library
        .run_write(async |write| finish_task(write, &agent, target, finish).await)
        .await?;
    Ok(id)
}

async fn admit(write: &mut Write<'_>, agent: &Caller, space: &str) -> Result<()> {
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

/// Projects the `finished` task events to Alice's Inbox, whoever Core addressed them to;
/// returns the stored IDs of their tasks.
async fn deliver_to_alice(
    db: &TestDatabase,
    harness: &InboxHarness,
    finished: usize,
) -> Result<Vec<Uuid>> {
    let mut events = until(async || {
        let mut events = read_events(db.database.connection(), Position::START, 100).await?;
        events.retain(|event| event.kind == "task.finished");
        Ok((events.len() == finished).then_some(events))
    })
    .await?;
    for event in &mut events {
        event.recipients = vec![harness.person];
    }
    let directory = Directory {
        accounts: HashMap::from([(harness.person, harness.account)]),
        ..Directory::default()
    };
    let bus = Arc::new(InProcessLiveBus::default());
    let producer = consumer(core_types(), directory, bus, 0)?;
    db.register(producer.clone()).await?;
    let read = producer.read(&db.database, &events).await?;
    for event in &events {
        commit_part(&db.database, &producer, event, &read, None).await?;
    }
    Ok(events
        .iter()
        .filter_map(|event| event.refs.record.as_ref().map(|record| record.id))
        .collect())
}
