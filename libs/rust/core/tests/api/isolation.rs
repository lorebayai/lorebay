use std::env;

use lorebay_core::{
    Caller, CheckpointContent, CreatedTask, NewTenant, PersonDetails, PersonGrantChanges,
    TaskInclude, TaskRead, TenantDetails, TenantKind, add_checkpoint, add_person,
    change_person_grants, create_tenant, delete_agent_file, delete_checkpoint, delete_task,
    delete_tenant, list_namespace_tasks, person_by_id, read_task, tenants_by_id,
};
use sea_orm::TransactionTrait;
use uuid::Uuid;

use super::helpers::{
    Fixture, SPACE, complete_registered_file, new_space, new_task, page, register, target,
    with_postgres, with_sqlite,
};

// A separate scenario is needed for operations with no daemon route. It uses
// the library's real caller boundary, never a service-side database assertion.
#[tokio::test]
async fn isolation_sweep_org_and_user_namespace() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| isolation(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(isolation).await;
    }
}

async fn isolation(fixture: &Fixture) {
    fixture.space().await;
    let other = other_tenant(fixture).await;
    let agent = fixture.agent_named(&other, "other-agent").await;
    let task = new_task(&fixture.state, &agent, "Other tenant task").await;
    assert!(
        list_namespace_tasks(&fixture.state, &fixture.person, page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let checkpoint = fixture
        .state
        .run_write(async |write| {
            add_checkpoint(
                write,
                &agent,
                target(&task),
                CheckpointContent::try_from("Other checkpoint".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let file = register(&fixture.state, &fixture.streams, &agent, &task).await;
    let completed = complete_registered_file(&fixture.state, &fixture.streams, &agent, &file).await;
    assert_eq!(completed.agent_file.id, file.id);
    assert_foreign_deletes(fixture, &task, checkpoint.time, &file.key).await;
    let before = read_task(
        &fixture.state,
        &other,
        SPACE,
        &task.key,
        Some(TaskInclude::Outline(page())),
    )
    .await
    .unwrap();
    assert_eq!(before.outline.as_ref().unwrap().items.len(), 1);
    assert_eq!(before.task.title, "Other tenant task");
    assert_foreign_grants(fixture, &other).await;
    super::person_requests::cross_tenant_pass(fixture, &other)
        .await
        .unwrap();
    assert_other_tenant_survives(fixture, other, &task, before).await;
}

pub(super) async fn other_tenant(fixture: &Fixture) -> Caller {
    let mut caller = fixture.person.clone();
    caller.tenant_id = Uuid::now_v7().to_string();
    caller.person_id = Uuid::now_v7().to_string();
    let tx = fixture.database.begin().await.unwrap();
    fixture
        .state
        .run_write_in_transaction(&tx, async |write| {
            create_tenant(
                write,
                None,
                NewTenant::builder()
                    .id(caller.tenant_id.clone())
                    .creator_person_id(None)
                    .details(
                        TenantDetails::new(
                            "Other".to_owned(),
                            "other".to_owned().try_into().unwrap(),
                        )
                        .unwrap(),
                    )
                    .build(),
            )
            .await
            .unwrap();
            add_person(
                write,
                &caller.tenant_id,
                TenantKind::Org,
                &caller.person_id,
                PersonDetails::new("other-person".to_owned(), "Other person".to_owned()).unwrap(),
            )
            .await
            .unwrap();
            new_space(write, &caller, SPACE).await.unwrap();
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
    tx.commit().await.unwrap();
    caller
}

async fn assert_foreign_deletes(fixture: &Fixture, task: &CreatedTask, time: i64, file: &str) {
    let error = fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.not_found");
    let error = fixture
        .state
        .run_write(async |write| {
            delete_checkpoint(write, &fixture.person, target(task), time).await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.not_found");
    let error = fixture
        .state
        .run_write(async |write| {
            delete_agent_file(write, &fixture.person, target(task), file).await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.not_found");
}

async fn assert_foreign_grants(fixture: &Fixture, other: &Caller) {
    let tx = fixture.database.begin().await.unwrap();
    let before = person_by_id(&tx, &other.tenant_id, &other.person_id)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    let error = fixture
        .state
        .run_write(async |write| {
            change_person_grants(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &other.person_id,
                PersonGrantChanges::new(Some(Some("first".to_owned()))).unwrap(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "person.not_found");
    let tx = fixture.database.begin().await.unwrap();
    let after = person_by_id(&tx, &other.tenant_id, &other.person_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.grants, before.grants);
    assert_eq!(after.name, before.name);
    assert_eq!(after.username, before.username);
    tx.commit().await.unwrap();
}

async fn assert_other_tenant_survives(
    fixture: &Fixture,
    other: Caller,
    task: &CreatedTask,
    before: TaskRead,
) {
    let before_delete = task_snapshot(&before);
    fixture
        .state
        .run_write(async |write| {
            delete_tenant(
                write,
                None,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.registry,
            )
            .await
        })
        .await
        .unwrap();
    let after = read_task(
        &fixture.state,
        &other,
        SPACE,
        &task.key,
        Some(TaskInclude::Outline(page())),
    )
    .await
    .unwrap();
    assert_eq!(task_snapshot(&after), before_delete);
    let tx = fixture.database.begin().await.unwrap();
    assert!(tenants_by_id(&tx, &[other.tenant_id]).await.unwrap().len() == 1);
    tx.commit().await.unwrap();
}

fn task_snapshot(read: &TaskRead) -> serde_json::Value {
    serde_json::json!({"task":read.task, "files":read.files,
    "outline":read.outline.as_ref().map(|outline| serde_json::json!({
        "items":outline.items.iter().map(|checkpoint| serde_json::json!({
            "time":checkpoint.time, "agent_name":checkpoint.agent_name, "content":checkpoint.content
        })).collect::<Vec<_>>(), "next_cursor":outline.next_cursor
    }))})
}
