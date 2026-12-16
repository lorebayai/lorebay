use lorebay_core::{
    Caller, PersonDetails, SpaceRole, TaskAccessError, TaskError, TenantKind, add_person,
    add_space_member, claim_task,
};

use super::helpers::{SPACE, target, with_postgres};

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
