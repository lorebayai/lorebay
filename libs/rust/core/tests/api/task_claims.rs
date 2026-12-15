mod membership;

use lorebay_core::{claim_task, plan_task};
use tokio::sync::mpsc;

use super::helpers::{Gates, Pause, SPACE, next_pid, target, with_postgres};

#[tokio::test]
async fn claim_task_allows_exactly_one_concurrent_claim_of_planned_task() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let title = "Queued work".to_owned().try_into().unwrap();
        let planned = fixture
            .state
            .run_write(async |write| plan_task(write, &fixture.person, SPACE, title).await)
            .await
            .unwrap();
        let mut other = fixture.agent.clone();
        other.agent = Some(lorebay_core::AgentIdentity {
            id: uuid::Uuid::now_v7().to_string(),
            name: "other worker".into(),
        });
        fixture.join_agent(&other, SPACE).await;
        let held = Pause::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let task = planned.clone();
        let caller = fixture.agent.clone();
        let winner = tokio::spawn(async move {
            first
                .run_write(async |write| claim_task(write, &caller, target(&task)).await)
                .await
        });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let task = planned.clone();
        let caller = other;
        let loser = tokio::spawn(async move {
            second
                .run_write(async |write| claim_task(write, &caller, target(&task)).await)
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        let winner = winner.await.unwrap().unwrap();
        let loser = loser.await.unwrap().unwrap_err();
        assert_eq!(loser.code(), "task.held");
        assert!(
            loser
                .to_string()
                .contains(winner.task.holder.as_deref().unwrap())
        );
        let stored = fixture.read(&planned).await;
        assert_eq!(stored.task.holder, winner.task.holder);
        assert_eq!(stored.task.person, winner.task.person);
        assert_eq!(stored.task.planner.as_deref(), Some("alice"));
        membership::check(fixture).await.unwrap();
    })
    .await;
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
    clippy::unwrap_used,
    reason = "scenario verifies exclusive ownership and empty records for own claims"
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
    let caller = fixture.agent_named(&fixture.agent, "replacement").await;
    let refused = state
        .run_write(async |write| claim_task(write, &caller, target(&task)).await)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "task.held");
    let detail = refused.to_string();
    assert!(detail.contains(&task.key));
    assert!(detail.contains("since"));
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        before
    );
    let committed = records.lock().unwrap().clone();
    assert_eq!(committed.len(), 1);
    assert!(committed[0].is_empty());
}
