use crate::helpers::delete_file_version;
use std::env;

use lorebay_core::{
    Caller, CommentError, CommentRecordRef, CommentTarget, CreatedTask, NewCheckpoint, NewTenant,
    PersonDetails, PersonGrantChanges, PersonalContextAccess, RemovalConfirmation, SpaceRole,
    SpaceRoleCapInput, TaskInclude, TaskRead, TenantDetails, TenantKind, add_checkpoint,
    add_person, add_pin, add_space_member, change_person_grants, change_space_role_cap,
    create_tenant, delete_task, delete_tenant, get_personal_context, list_comments,
    list_namespace_tasks, list_pins, move_pin, person_by_id, read_task, remove_pin, tenants_by_id,
};
use sea_orm::TransactionTrait;
use uuid::Uuid;

use super::helpers::{
    Fixture, Pc, SPACE, change_space_member_role, complete_registered_file, mk_space, new_space,
    new_task, org_member, page, pc_err, register, target, uid, with_postgres, with_sqlite,
};
use super::personal_context::Harness;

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
    fixture
        .state
        .run_write(async |write| {
            add_checkpoint(
                write,
                &agent,
                target(&task),
                NewCheckpoint {
                    spend: None,
                    headline: "Other checkpoint".to_owned().try_into().unwrap(),
                    body: None,
                    steps: None,
                    result: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let file = register(&fixture.state, &fixture.streams, &agent, &task).await;
    let completed = complete_registered_file(&fixture.state, &fixture.streams, &agent, &file).await;
    assert_eq!(completed.agent_file.id, file.file_id);
    assert_foreign_pins(fixture, &other, &file.file_id).await;
    assert_foreign_deletes(fixture, &task, &file.file_id).await;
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
    assert_comment_thread_not_found(fixture, &task).await;
    super::person_requests::cross_tenant_pass(fixture, &other)
        .await
        .unwrap();
    assert_same_space_personal_context_isolation(fixture).await;
    assert_other_tenant_survives(fixture, other, &task, before).await;
}

async fn assert_foreign_pins(fixture: &Fixture, other: &Caller, record: &str) {
    let (state, caller) = (&fixture.state, &fixture.person);
    state
        .run_write(async |w| add_pin(w, other, SPACE, (record, None), None).await)
        .await
        .unwrap();
    let add = state
        .run_write(async |w| add_pin(w, caller, SPACE, (record, None), None).await)
        .await
        .unwrap_err();
    let moved = state
        .run_write(async |w| move_pin(w, caller, SPACE, (record, 1), None).await)
        .await
        .unwrap_err();
    let removed = state
        .run_write(async |w| remove_pin(w, caller, SPACE, record, None).await)
        .await
        .unwrap_err();
    for error in [add, moved, removed] {
        assert_eq!(error.problem().unwrap().code.code, "not_found.generic");
    }
    let foreign = list_pins(state, other, SPACE, None, page()).await.unwrap();
    assert_eq!(foreign.items[0].target.id, record);
    assert_eq!(
        list_pins(state, caller, SPACE, None, page())
            .await
            .unwrap()
            .count,
        0
    );
}

async fn assert_comment_thread_not_found(fixture: &Fixture, task: &CreatedTask) {
    let thread = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::Result(task.task_id.expose()),
    };
    assert!(matches!(
        list_comments(&fixture.state, &fixture.person, thread, page()).await,
        Err(CommentError::NotFound)
    ));
}

async fn assert_same_space_personal_context_isolation(fix: &Fixture) {
    let h = Harness::from(fix, false);
    h.resolver
        .set_access("ben-tool", PersonalContextAccess::PersonalTool);
    let (s, ana) = (&h.state, &h.person);
    let (ben, bid) = org_member(s, &h.resolver, ana, "ben", &[SPACE]).await;
    let g = PersonGrantChanges::new(Some(Some("first".into()))).unwrap();
    s.run_write(async |w| change_person_grants(w, &ana.tenant_id, TenantKind::Org, &bid, g).await)
        .await
        .unwrap();
    let mut ben_a = fix.agent_named(&ben, "ben-tool").await;
    ben_a.agent_sign_in_id = Some("ben-tool".into());

    let pc = Pc(s, SPACE);
    let r = pc.get(ana).await.revision;
    let saved = pc.set(ana, &r, "Ana private").await.unwrap();
    let pid = pc
        .prop(&h.agent, &saved.revision, "Ana prop")
        .await
        .unwrap()
        .proposal
        .id;
    assert_ben_isolated(&pc, &ben, &ben_a, &pid).await;
    change_space_member_role(s, ana, SPACE, "ben", SpaceRole::Owner)
        .await
        .unwrap();
    assert_ben_isolated(&pc, &ben, &ben_a, &pid).await;

    let ana_p = person_by_id(&fix.database, &ana.tenant_id, &ana.person_id)
        .await
        .unwrap()
        .unwrap();
    let iso = mk_space(s, ana, "pc-iso").await;
    add_space_member(s, ana, &iso, "ben", SpaceRole::Owner)
        .await
        .unwrap();
    let pc_iso = Pc(s, &iso);
    let ir = pc_iso.get(ana).await.revision;
    pc_iso.set(ana, &ir, "Ana iso").await.unwrap();
    let who = (ana_p.username.as_str(), Some(uid(&ana.person_id)));
    pc_iso
        .rm(&ben, who, RemovalConfirmation::Confirmed)
        .await
        .unwrap();
    let ben_iso = pc_iso.get(&ben).await;
    assert_eq!((ben_iso.text, ben_iso.proposals), (None, Some(vec![])));
}

async fn assert_ben_isolated(pc: &Pc<'_>, ben: &Caller, ben_agent: &Caller, pid: &str) {
    let br = pc.get(ben).await;
    assert_eq!((br.text, br.proposals), (None, Some(vec![])));
    let ar = get_personal_context(pc.0, ben_agent, pc.1).await.unwrap();
    assert_eq!((ar.text, ar.proposals), (None, None));
    pc_err(pc.ok(ben, &br.revision, pid), "not_found.generic").await;
    pc_err(pc.no(ben, &br.revision, pid), "not_found.generic").await;
    let ag = pc.agree(ben_agent, &ar.revision, pid, "Ana prop");
    pc_err(ag, "not_found.generic").await;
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
                    .kind(TenantKind::Org)
                    .creator_account_id(None)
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

async fn assert_foreign_deletes(fixture: &Fixture, task: &CreatedTask, file: &str) {
    let error = fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.not_found");
    let error = fixture
        .state
        .run_write(async |write| {
            delete_file_version(write, &fixture.person, target(task), file).await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "agent_file.not_found");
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
    let error = fixture
        .state
        .run_write(async |write| {
            change_space_role_cap(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &other.person_id,
                None,
                SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policies")?,
                true,
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.problem().unwrap().code.code, "not_found.generic");
    let tx = fixture.database.begin().await.unwrap();
    let after = person_by_id(&tx, &other.tenant_id, &other.person_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.grants, before.grants);
    assert_eq!(after.space_role_cap, before.space_role_cap);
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
            "at":checkpoint.at, "agent":checkpoint.agent, "headline":checkpoint.headline, "body":checkpoint.body, "steps":checkpoint.steps, "chapter":checkpoint.chapter, "id":checkpoint.id
        })).collect::<Vec<_>>(), "next_cursor":outline.next_cursor
    }))})
}
