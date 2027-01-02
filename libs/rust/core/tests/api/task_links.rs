use lorebay_core::{
    AgentFileError, Caller, CancelTaskInput, CreatedTask, FileAt, FileVersionDeletion, FoundLink,
    LibraryState, LinkAddress, LinkKind, LinkReadError, NewAgentFileLink, NewTask, PersonDetails,
    RemoveTaskBlockerInput, TaskCancelCode, TaskCancelReason, TaskError, TaskFlagKind,
    TaskGroupQuery, TaskOutlineInput, TaskState, add_person, cancel_task, claim_task,
    delete_file_version, link_agent_file, list_arrivals, list_namespace_tasks, list_task_groups,
    plan_task, read_browser_link, read_item_link, read_linked_file, read_space, read_task,
    read_task_by_id, read_task_outline, remove_task_blocker,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind};
use serde_json::json;
use uuid::Uuid;

use super::agent_file_stores::support::{erase_with_cause, put, report, start};
use super::declined_duplicates::{refused_state, task_id};
use super::helpers::{
    Fixture, OTHER_TENANT_ID, SPACE, filters, page, spawn_tenant, target, title,
    with_local_blob_stores, with_postgres, with_sqlite,
};
use super::pins::{space_id, tombstone};
use super::space_target;

#[tokio::test]
async fn read_task_names_linked_tasks_only_to_their_readers() {
    with_postgres(assert_reader_policy).await;
    with_sqlite(async |fixture, _| assert_reader_policy(fixture).await).await;
}

#[tokio::test]
async fn read_task_drops_linked_tasks_when_erased() {
    with_postgres(assert_erased_links).await;
    with_sqlite(async |fixture, _| assert_erased_links(fixture).await).await;
}

#[tokio::test]
async fn cancel_task_refuses_unreadable_duplicate() {
    with_postgres(assert_refused_cancel).await;
    with_sqlite(async |fixture, _| assert_refused_cancel(fixture).await).await;
}

async fn plan(fixture: &Fixture, parent: &CreatedTask, name: &str) -> CreatedTask {
    fixture
        .state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                parent.task_id.expose(),
                title(name),
            )
            .await
        })
        .await
        .unwrap()
}

async fn assert_reader_policy(fixture: &Fixture) {
    let (t1, t2, t3) = setup_links(fixture).await;
    assert_link_reads(&fixture.state, fixture, &t1, (&t2, &t3), true).await;
    assert_outline_reads(&fixture.state, fixture, &t1, (&t2, &t3), true).await;

    let refused_child = refused_state(fixture, t2.task_id.expose().clone());
    assert_sub_tasks(&refused_child, fixture, &t1, &[]).await;

    let refused_task = refused_state(fixture, t1.task_id.expose().clone());
    assert_link_reads(&refused_task, fixture, &t1, (&t2, &t3), false).await;
    assert_outline_reads(&refused_task, fixture, &t1, (&t2, &t3), false).await;
    let planned = refused_task
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                t1.task_id.expose(),
                title("Second child"),
            )
            .await
        })
        .await
        .unwrap();
    assert!(planned.parent.is_none());
    let claimed = refused_task
        .run_write(async |w| claim_task(w, &fixture.agent, target(&planned)).await)
        .await
        .unwrap();
    assert!(claimed.task.parent.is_none());

    assert_blocker_reads(fixture, (&t1, &t2)).await;

    let space = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap()
        .id;
    let refused_space = refused_state(fixture, space);
    assert_link_reads(&refused_space, fixture, &t1, (&t2, &t3), false).await;
}

async fn assert_blocker_reads(fixture: &Fixture, (parent, blocker): (&CreatedTask, &CreatedTask)) {
    let child = NewTask::builder()
        .title(title("Blocked child"))
        .blocked_by(vec![blocker.key.clone()])
        .build();
    let blocked = fixture
        .state
        .run_write(async |w| {
            plan_task(w, &fixture.agent, SPACE, parent.task_id.expose(), child).await
        })
        .await
        .unwrap();
    let refused = refused_state(fixture, blocker.task_id.expose().clone());
    for (state, links) in [(&fixture.state, 1), (&refused, 0)] {
        let task = read_task(state, &fixture.person, SPACE, &blocked.key, None)
            .await
            .unwrap()
            .task;
        assert_eq!(task.blocked_by.len(), links);
        let flags = task.flags.iter();
        let blocked_flags = flags.filter(|flag| flag.kind == TaskFlagKind::Blocked);
        assert_eq!(blocked_flags.count(), links);
    }
}

async fn assert_erased_links(fixture: &Fixture) {
    let (t1, t2, t3) = setup_links(fixture).await;
    let child = plan(fixture, &t1, "Erased child").await;
    let id = task_id(fixture, &child.key).await;
    tombstone(
        fixture,
        space_id(fixture).await,
        Scope {
            kind: ScopeKind::Record,
            id,
        },
    )
    .await;
    assert_sub_tasks(&fixture.state, fixture, &t1, &[&t2]).await;
    let id = task_id(fixture, &t1.key).await;
    tombstone(
        fixture,
        space_id(fixture).await,
        Scope {
            kind: ScopeKind::Record,
            id,
        },
    )
    .await;
    assert_link_reads(&fixture.state, fixture, &t1, (&t2, &t3), false).await;
    assert_outline_reads(&fixture.state, fixture, &t1, (&t2, &t3), false).await;
}

async fn assert_sub_tasks(
    state: &LibraryState,
    fixture: &Fixture,
    parent: &CreatedTask,
    visible: &[&CreatedTask],
) {
    let task = read_task(state, &fixture.person, SPACE, &parent.key, None)
        .await
        .unwrap()
        .task;
    let keys: Vec<_> = task.subtasks.iter().map(|link| &link.key).collect();
    assert_eq!(
        keys,
        visible.iter().map(|task| &task.key).collect::<Vec<_>>()
    );
    assert!(task.more_subtasks.is_none());
}

async fn assert_refused_cancel(fixture: &Fixture) {
    fixture.space().await;
    let t1 = fixture.task("Primary task").await;
    let t2 = fixture.task("Candidate duplicate").await;
    let missing = cancel_as_duplicate(&fixture.state, &fixture.agent, &t2, "T-999")
        .await
        .unwrap_err();
    assert_invalid_duplicate(&missing);
    let space = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap()
        .id;
    for state in [
        refused_state(fixture, t1.task_id.expose().clone()),
        refused_state(fixture, space),
    ] {
        let error = cancel_as_duplicate(&state, &fixture.agent, &t2, &t1.key)
            .await
            .unwrap_err();
        assert_invalid_duplicate(&error);
        assert_eq!(error.to_string(), missing.to_string());
    }
    let id = task_id(fixture, &t1.key).await;
    tombstone(
        fixture,
        space_id(fixture).await,
        Scope {
            kind: ScopeKind::Record,
            id,
        },
    )
    .await;
    let erased = cancel_as_duplicate(&fixture.state, &fixture.agent, &t2, &t1.key)
        .await
        .unwrap_err();
    assert_invalid_duplicate(&erased);
    assert_eq!(erased.to_string(), missing.to_string());
    let read = read_task(&fixture.state, &fixture.person, SPACE, &t2.key, None)
        .await
        .unwrap()
        .task;
    assert_eq!(read.state, TaskState::Working);
    assert!(read.cancel_reason.is_none());
}

async fn setup_links(fixture: &Fixture) -> (CreatedTask, CreatedTask, CreatedTask) {
    fixture.space().await;
    let t1 = fixture.task("Primary task").await;
    let t2 = fixture
        .state
        .run_write(async |w| {
            plan_task(
                w,
                &fixture.agent,
                SPACE,
                t1.task_id.expose(),
                title("Child task"),
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| claim_task(w, &fixture.agent, target(&t2)).await)
        .await
        .unwrap();
    let t3 = fixture.task("Duplicate task").await;
    cancel_as_duplicate(&fixture.state, &fixture.agent, &t3, &t1.key)
        .await
        .unwrap();
    (t1, t2, t3)
}

async fn cancel_as_duplicate(
    state: &LibraryState,
    agent: &lorebay_core::Caller,
    task: &CreatedTask,
    of: &str,
) -> Result<(), TaskError> {
    let input = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Duplicate,
            words: "Merged".to_owned().try_into().unwrap(),
            of: Some(of.to_owned()),
        },
        side_effects: None,
        confirm: true,
    };
    state
        .run_write(async |w| cancel_task(w, agent, space_target(&task.key), input).await)
        .await?;
    Ok(())
}

async fn assert_link_reads(
    state: &LibraryState,
    fixture: &Fixture,
    t1: &CreatedTask,
    (t2, t3): (&CreatedTask, &CreatedTask),
    visible: bool,
) {
    let caller = &fixture.person;
    let r2 = read_task(state, caller, SPACE, &t2.key, None)
        .await
        .unwrap()
        .task;
    let r2_id = read_task_by_id(state, caller, t2.task_id.expose(), None)
        .await
        .unwrap()
        .task;
    let r3 = read_task(state, caller, SPACE, &t3.key, None)
        .await
        .unwrap()
        .task;
    let r3_id = read_task_by_id(state, caller, t3.task_id.expose(), None)
        .await
        .unwrap()
        .task;
    let query = TaskGroupQuery {
        filters: filters(None),
        group: None,
        without_prompt: false,
    };
    let groups = list_task_groups(state, caller, SPACE, page(), query)
        .await
        .unwrap();
    let g2 = groups.items.iter().find(|item| item.key == t2.key).unwrap();
    let g3 = groups.items.iter().find(|item| item.key == t3.key).unwrap();
    let namespace = list_namespace_tasks(state, caller, page()).await.unwrap();
    let n2 = namespace
        .items
        .iter()
        .find(|item| item.summary.key == t2.key)
        .unwrap();
    for parent in [&r2.parent, &r2_id.parent, &g2.parent, &n2.summary.parent] {
        assert_parent(parent.as_ref(), t1, visible);
    }
    let expected_reason = if visible {
        format!("duplicate of {}", t1.key)
    } else {
        "duplicate".to_owned()
    };
    for task in [&r3, &r3_id] {
        assert_eq!(task.state_reason.as_deref(), Some(expected_reason.as_str()));
        assert_eq!(
            task.state_reason_code.as_deref(),
            Some("work_end.duplicate")
        );
        let values = if visible {
            serde_json::json!({"task":t1.key})
        } else {
            serde_json::json!({})
        };
        assert_eq!(task.state_reason_values.as_ref(), Some(&values));
        let of = task.cancel_reason.as_ref().unwrap().of.as_ref();
        assert_parent(of, t1, visible);
    }
    assert_eq!(g3.state_reason.as_deref(), Some(expected_reason.as_str()));
}

async fn assert_outline_reads(
    state: &LibraryState,
    fixture: &Fixture,
    t1: &CreatedTask,
    (t2, t3): (&CreatedTask, &CreatedTask),
    visible: bool,
) {
    let input = TaskOutlineInput::builder().build();
    let o2 = read_task_outline(state, &fixture.person, SPACE, &t2.key, input.clone())
        .await
        .unwrap()
        .header
        .unwrap();
    let o3 = read_task_outline(state, &fixture.person, SPACE, &t3.key, input)
        .await
        .unwrap()
        .header
        .unwrap();
    assert_parent(o2.summary.parent.as_ref(), t1, visible);
    let expected = if visible {
        format!("duplicate of {}", t1.key)
    } else {
        "duplicate".to_owned()
    };
    assert_eq!(o3.summary.state_reason.as_deref(), Some(expected.as_str()));
}

fn assert_parent(parent: Option<&lorebay_core::ParentTask>, t1: &CreatedTask, visible: bool) {
    if visible {
        let parent = parent.unwrap();
        assert_eq!(parent.key, t1.key);
        assert_eq!(parent.task_id.expose(), t1.task_id.expose());
    } else {
        assert!(parent.is_none());
    }
}

fn assert_invalid_duplicate(error: &TaskError) {
    assert_eq!(error.code(), "validation.failed");
    assert!(matches!(
        error,
        TaskError::Validation {
            field: "reason.of",
            code: "invalid",
            ..
        }
    ));
}

#[tokio::test]
async fn linked_version_not_kept_opens_current() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Linked versions").await;
        let mut versions = Vec::new();
        for _ in 0..2 {
            let file = start(store, &fixture.state, &task, 4).await.unwrap();
            put(store, &task, &file, 0, b"note".to_vec()).await.unwrap();
            report(store, &fixture.state, &task, &file, 4)
                .await
                .unwrap();
            versions.push(file);
        }
        let first = &versions[0];
        let scope = Scope {
            kind: ScopeKind::Version,
            id: first.id.parse().unwrap(),
        };
        erase_with_cause(store, scope, ErasureCause::Erasure).await;
        let link = first.short_link.as_ref().unwrap();
        let token = link.rsplit('/').next().unwrap();
        let found = FoundLink::File {
            tenant_id: fixture.person.tenant_id.clone(),
            space_id: first.space_id.clone(),
            id: first.file_id.clone(),
        };
        let outsider = linked_file_outsider(fixture).await;
        let state = &fixture.state;
        let kind = LinkKind::File;
        let read = async |caller: &Caller, asked| {
            [
                read_item_link(state, caller, &found, token, Some(asked)).await,
                read_browser_link(state, caller, (&found, token), kind, Some(asked)).await,
            ]
        };
        for asked in [1, 9] {
            for got in read(&fixture.person, asked).await {
                let got = got.unwrap();
                assert_eq!(got["id"], json!(first.file_id));
                assert_eq!(got["version"], asked);
                assert_eq!(got["latest_version"], 2);
                assert_eq!(
                    got["notice"],
                    format!("v{asked} isn't kept. You're reading v2, the current version.")
                );
            }
            for refused in read(&outsider, asked).await {
                assert!(matches!(refused, Err(LinkReadError::NotFound)));
            }
        }
    })
    .await;
}

#[tokio::test]
async fn linked_file_refuses_versions_without_history() {
    with_postgres(assert_versionless_file_refusal).await;
    with_sqlite(async |fixture, _| assert_versionless_file_refusal(fixture).await).await;
}

async fn assert_versionless_file_refusal(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Linked report").await;
    let input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/report".to_owned()).unwrap())
        .build();
    let linked = fixture
        .state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(&task), input).await)
        .await
        .unwrap();
    let at = FileAt {
        space: SPACE,
        file: &linked.file.id,
    };
    for version in [9, 0, -1] {
        let refused =
            read_linked_file(&fixture.state, &fixture.person, at.clone(), Some(version)).await;
        assert!(matches!(refused, Err(AgentFileError::NotFound)));
    }
}

async fn linked_file_outsider(fixture: &Fixture) -> Caller {
    let outsider = Caller {
        tenant_id: OTHER_TENANT_ID.to_owned(),
        person_id: Uuid::now_v7().to_string(),
        ..fixture.person.clone()
    };
    spawn_tenant(fixture.state.clone(), outsider.clone())
        .await
        .unwrap()
        .unwrap();
    let details = PersonDetails::new("bob".to_owned(), "Bob".to_owned()).unwrap();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &outsider.tenant_id,
                outsider.tenant_kind,
                &outsider.person_id,
                details,
            )
            .await
        })
        .await
        .unwrap();
    outsider
}

#[tokio::test]
async fn deleted_version_links_open_newest_kept_version() {
    for deleted in [1, 2] {
        with_local_blob_stores(async |store| {
            let fixture = &store.fixture;
            fixture.space().await;
            let task = fixture.task("Deleted version links").await;
            let mut versions = Vec::new();
            for _ in 0..2 {
                let file = start(store, &fixture.state, &task, 4).await.unwrap();
                put(store, &task, &file, 0, b"note".to_vec()).await.unwrap();
                report(store, &fixture.state, &task, &file, 4)
                    .await
                    .unwrap();
                versions.push(file);
            }
            let first = &versions[0];
            let token = first
                .short_link
                .as_ref()
                .unwrap()
                .rsplit('/')
                .next()
                .unwrap();
            let found = FoundLink::File {
                tenant_id: fixture.person.tenant_id.clone(),
                space_id: first.space_id.clone(),
                id: first.file_id.clone(),
            };
            delete_link_version(fixture, &first.key, deleted).await;
            let current = 3 - deleted;
            for asked in [deleted, current] {
                assert_deleted_link_answers(fixture, (&found, token), (asked, current)).await;
            }
        })
        .await;
    }
}

async fn assert_deleted_link_answers(
    fixture: &Fixture,
    (found, token): (&FoundLink, &str),
    (asked, current): (i64, i64),
) {
    for got in [
        read_item_link(&fixture.state, &fixture.person, found, token, Some(asked)).await,
        read_browser_link(
            &fixture.state,
            &fixture.person,
            (found, token),
            LinkKind::File,
            Some(asked),
        )
        .await,
    ] {
        let got = got.unwrap();
        assert_eq!(got["version"], asked);
        assert_eq!(got["latest_version"], current);
        if asked == current {
            assert!(got["notice"].is_null());
        } else {
            assert_eq!(
                got["notice"],
                format!("v{asked} isn't kept. You're reading v{current}, the current version.")
            );
        }
    }
}

async fn delete_link_version(fixture: &Fixture, key: &str, version: i64) {
    fixture
        .state
        .run_write(async |write| {
            delete_file_version(
                write,
                &fixture.person,
                FileAt {
                    space: SPACE,
                    file: key,
                },
                FileVersionDeletion {
                    version,
                    reason: "Outdated".into(),
                    confirm: true,
                    confirmation: None,
                },
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn remove_task_blocker_starts_task_at_once_and_tells_planner() {
    with_postgres(assert_remove_blocker_starts_task).await;
    with_sqlite(async |fixture, _| assert_remove_blocker_starts_task(fixture).await).await;
}

#[tokio::test]
async fn remove_task_blocker_refuses_blocker_that_is_not_canceled() {
    with_postgres(assert_remove_blocker_refuses_open).await;
    with_sqlite(async |fixture, _| assert_remove_blocker_refuses_open(fixture).await).await;
}

#[tokio::test]
async fn remove_task_blocker_refuses_person_who_may_not_cancel() {
    with_postgres(assert_remove_blocker_refuses_contributor).await;
    with_sqlite(async |fixture, _| assert_remove_blocker_refuses_contributor(fixture).await).await;
}

async fn setup_blocked_planned_task(fixture: &Fixture) -> (CreatedTask, CreatedTask, CreatedTask) {
    fixture.space().await;
    let parent = fixture.task("Parent").await;
    let t39 = plan(fixture, &parent, "Open blocker").await;
    let t40 = fixture.task("Canceled blocker").await;
    cancel_as_duplicate(&fixture.state, &fixture.agent, &t40, &parent.key)
        .await
        .unwrap();
    let child = NewTask::builder()
        .title(title("Blocked task"))
        .blocked_by(vec![t40.key.clone(), t39.key.clone()])
        .build();
    let t41 = fixture
        .state
        .run_write(async |w| {
            plan_task(w, &fixture.agent, SPACE, parent.task_id.expose(), child).await
        })
        .await
        .unwrap();
    (t39, t40, t41)
}

async fn call_remove_blocker(
    fixture: &Fixture,
    caller: &Caller,
    task: &CreatedTask,
    blocker: &str,
) -> Result<lorebay_core::TaskWrite, TaskError> {
    let input = RemoveTaskBlockerInput::builder().blocker(blocker).build();
    fixture
        .state
        .run_write(async |w| remove_task_blocker(w, caller, target(task), input).await)
        .await
}

async fn assert_remove_blocker_starts_task(fixture: &Fixture) {
    let (t39, t40, t41) = setup_blocked_planned_task(fixture).await;
    list_arrivals(&fixture.state, &fixture.agent, None)
        .await
        .unwrap();
    let write = call_remove_blocker(fixture, &fixture.person, &t41, &t40.key)
        .await
        .unwrap();
    assert_eq!(write.read.task.blocked_by.len(), 1);
    assert_eq!(write.read.task.blocked_by[0].key, t39.key);
    assert!(
        !write
            .read
            .task
            .flags
            .iter()
            .any(|flag| flag.kind == TaskFlagKind::UpstreamCanceled)
    );
    let read = read_task(&fixture.state, &fixture.person, SPACE, &t41.key, None)
        .await
        .unwrap()
        .task;
    assert_eq!(read.blocked_by.len(), 1);
    assert_eq!(read.blockers_removed.len(), 1);
    assert_eq!(read.blockers_removed[0].task.key, t40.key);
    assert_eq!(read.blockers_removed[0].by.id, fixture.person.person_id);
    assert_eq!(read.blockers_removed[0].by.name, "alice");
    assert!(!read.blockers_removed[0].by.former);
    let arrivals = list_arrivals(&fixture.state, &fixture.agent, None)
        .await
        .unwrap();
    let notice = arrivals
        .items
        .iter()
        .find(|item| item.kind == "blocker_removed")
        .unwrap();
    assert_eq!(notice.key.as_deref(), Some(t41.key.as_str()));
    assert_eq!(read.state, TaskState::Planned);
}

async fn assert_remove_blocker_refuses_open(fixture: &Fixture) {
    let (t39, _, t41) = setup_blocked_planned_task(fixture).await;
    let error = call_remove_blocker(fixture, &fixture.person, &t41, &t39.key)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "task.state_invalid");
    let read = read_task(&fixture.state, &fixture.person, SPACE, &t41.key, None)
        .await
        .unwrap()
        .task;
    assert_eq!(read.blocked_by.len(), 2);
    assert!(read.blockers_removed.is_empty());
}

async fn assert_remove_blocker_refuses_contributor(fixture: &Fixture) {
    let (_, t40, t41) = setup_blocked_planned_task(fixture).await;
    let (contributor, _) = super::agent_file_stores::member(fixture, "writer", &[SPACE]).await;
    let error = call_remove_blocker(fixture, &contributor, &t41, &t40.key)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "access.role_not_allowed");
    let read = read_task(&fixture.state, &fixture.person, SPACE, &t41.key, None)
        .await
        .unwrap()
        .task;
    assert_eq!(read.blocked_by.len(), 2);
    assert!(read.blockers_removed.is_empty());
}
