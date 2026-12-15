mod membership;

use lorebay_core::{
    Caller, CreatedTask, PersonDetails, SpaceRole, TaskAccessError, TaskChanges, TaskError,
    TaskState, TenantKind, Write, add_person, add_space_member, change_task, claim_task, plan_task,
};
use tokio::sync::mpsc;

use super::helpers::{Fixture, Gates, Pause, SPACE, next_pid, target, with_postgres};

#[tokio::test]
async fn claim_task_allows_exactly_one_concurrent_claim_of_planned_task() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let parent = fixture.task("Planning work").await;
        let title = "Queued work".to_owned().try_into().unwrap();
        let planned = fixture
            .state
            .run_write(async |write| {
                plan_task(write, &fixture.agent, SPACE, parent.task_id.expose(), title).await
            })
            .await
            .unwrap();
        let other = fixture.agent_named(&fixture.agent, "other worker").await;
        for ending in [false, true] {
            claim_while_task_changes(fixture, &planned, &other, ending).await;
        }
        membership::check(fixture).await.unwrap();
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "the lock barrier verifies a claim against the task's committed state"
)]
async fn claim_while_task_changes(
    fixture: &Fixture,
    planned: &CreatedTask,
    other: &Caller,
    ending: bool,
) {
    let held = Pause::default();
    let first = fixture.state_with(Gates {
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let task = planned.clone();
    let caller = fixture.agent.clone();
    let operation = async move |write: &mut Write<'_>| {
        if ending {
            change_task(
                write,
                &caller,
                target(&task),
                TaskChanges::builder()
                    .title(None)
                    .state(Some(TaskState::Done))
                    .result(None)
                    .build(),
            )
            .await
            .map(|updated| updated.read)
        } else {
            claim_task(write, &caller, target(&task)).await
        }
    };
    let winner = tokio::spawn(async move { first.run_write(operation).await });
    held.reached().await;
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let second = fixture.state_with(Gates {
        report_pid: Some(report_pid),
        ..Gates::default()
    });
    let task = planned.clone();
    let caller = other.clone();
    let loser = tokio::spawn(async move {
        second
            .run_write(async |write| claim_task(write, &caller, target(&task)).await)
            .await
    });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    held.release();
    let winner = winner.await.unwrap().unwrap();
    let loser = loser.await.unwrap().unwrap_err();
    if ending {
        assert_eq!(loser.code(), "task.state_invalid");
        assert!(loser.to_string().contains("done; create a new task"));
    } else {
        assert_eq!(loser.code(), "task.held");
        assert!(loser.to_string().contains("research since"));
    }
    let stored = fixture.read(planned).await;
    assert_eq!(stored.task.holder, winner.task.holder);
    assert_eq!(stored.task.state, winner.task.state);
    assert_eq!(stored.task.person, winner.task.person);
    assert_eq!(stored.task.planner.as_deref(), Some("alice"));
}

#[tokio::test]
async fn claim_task_omits_record_for_current_holder_and_refuses_takeover() {
    with_postgres(async |fixture| claim_records(fixture).await).await;
}

#[tokio::test]
async fn claim_task_omits_record_for_current_holder_and_refuses_takeover_sqlite() {
    super::helpers::with_sqlite(async |fixture, _| claim_records(fixture).await).await;
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "one ownership boundary across sponsors, including empty records for own claims"
)]
async fn claim_records(fixture: &super::helpers::Fixture) {
    use super::helpers::Records;
    fixture.space().await;
    let task = fixture.task("Holder records").await;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let before = serde_json::to_value(fixture.read(&task).await.task).unwrap();
    state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        before
    );
    let id = uuid::Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new("bob".into(), "Bob".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let other = fixture
        .agent_named(
            &Caller {
                person_id: id,
                ..fixture.person.clone()
            },
            "Other sponsor",
        )
        .await;
    let peer = fixture.agent_named(&fixture.agent, "replacement").await;
    for (caller, same_sponsor) in [(&peer, true), (&other, false)] {
        let refused = state
            .run_write(async |write| claim_task(write, caller, target(&task)).await)
            .await
            .unwrap_err();
        assert!(match &refused {
            TaskError::Access(TaskAccessError::Held(_)) => same_sponsor,
            TaskError::Access(TaskAccessError::HeldByAnotherParty(_)) => !same_sponsor,
            _ => false,
        });
        assert_eq!(refused.code(), "task.held");
        let detail = refused.to_string();
        assert!(detail.contains(&task.key));
        assert!(detail.contains("research since"));
    }
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        before
    );
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.len(), 1);
    assert!(committed[0].is_empty());
}
