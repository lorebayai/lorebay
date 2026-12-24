use lorebay_core::{
    CancelTaskInput, CreatedTask, LibraryState, NewTask, TaskCancelCode, TaskCancelReason,
    TaskError, TaskFlagKind, TaskGroupQuery, TaskOutlineInput, TaskState, cancel_task, claim_task,
    list_namespace_tasks, list_task_groups, plan_task, read_space, read_task, read_task_by_id,
    read_task_outline, resolve_task_viewer,
};
use lorebay_storage::{Scope, ScopeKind};

use super::declined_duplicates::refused_state;
use super::helpers::{Fixture, SPACE, filters, page, target, title, with_postgres, with_sqlite};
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

async fn assert_reader_policy(fixture: &Fixture) {
    let (t1, t2, t3) = setup_links(fixture).await;
    assert_link_reads(&fixture.state, fixture, &t1, (&t2, &t3), true).await;
    assert_outline_reads(&fixture.state, fixture, &t1, (&t2, &t3), true).await;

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
    let id = resolve_task_viewer(
        &fixture.state,
        &fixture.person,
        ("team", SPACE),
        &t1.key,
        |_| Vec::new(),
    )
    .await
    .unwrap()
    .0;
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
    let id = resolve_task_viewer(
        &fixture.state,
        &fixture.person,
        ("team", SPACE),
        &t1.key,
        |_| Vec::new(),
    )
    .await
    .unwrap()
    .0;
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
