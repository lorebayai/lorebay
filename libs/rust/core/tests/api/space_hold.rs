use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use lorebay_core::{
    CreatedTask, Event, LibraryState, NewSpace, SPACE_HOLD_CHANGED, SpaceError, SpaceHoldInput,
    SpaceHoldScope, TaskTimers, TenantError, change_lapsed_claims, change_space_hold,
    create_space_as_owner, read_space, read_task_by_id,
};
use lorebay_types::Clock;
use serde_json::json;
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, SPACE, new_task, wait_for_events, with_postgres, with_sqlite,
};
use super::task_claims::StepClock;

fn input(sentence: &str) -> SpaceHoldInput {
    SpaceHoldInput::builder()
        .reason("review_required")
        .sentence(sentence)
        .build()
}

pub(super) fn review_hold() -> SpaceHoldInput {
    input("Space under review.")
}

pub(super) async fn hold_for_review(
    state: &LibraryState,
    tenant: &str,
    scope: SpaceHoldScope,
) -> Result<(), SpaceError> {
    change_space_hold(state, tenant, scope, Some(review_hold()))
        .await
        .map(|_| ())
}

#[tokio::test]
async fn change_space_hold_records_scope_precedence_and_redacts_sentences() {
    with_postgres(async |fixture| scope_lifecycle(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| scope_lifecycle(fixture).await.unwrap()).await;
}

async fn scope_lifecycle(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let caller = &fixture.person;
    let tenant = &caller.tenant_id;
    let space = read_space(&fixture.state, caller, SPACE).await?;
    let scope = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock),
        ..Gates::default()
    });
    let unknown = change_space_hold(&state, tenant, SpaceHoldScope::Space(Uuid::now_v7()), None)
        .await
        .unwrap_err();
    assert!(matches!(unknown, SpaceError::Tenant(TenantError::NotFound)));
    for sentence in ["Review open.", "Review continues.", "Review closing."] {
        let hold = change_space_hold(&state, tenant, scope, Some(input(sentence))).await?;
        assert!(hold.changed);
        assert_eq!(hold.hold.as_ref().unwrap().sentence, sentence);
        assert_eq!(hold.effective_hold, hold.hold);
    }
    let repeat = change_space_hold(&state, tenant, scope, Some(input("Review closing."))).await?;
    assert!(!repeat.changed);
    let org_hold = change_space_hold(
        &state,
        tenant,
        SpaceHoldScope::Tenant,
        Some(input("Namespace review.")),
    )
    .await?;
    assert_eq!(read_space(&state, caller, SPACE).await?.hold, org_hold.hold);
    let new =
        create_space_as_owner(&state, caller, NewSpace::new("Follow-up".into(), None)?).await?;
    assert_eq!(new.hold, org_hold.hold);
    let lifted = change_space_hold(&state, tenant, scope, None).await?;
    assert_eq!(lifted.effective_hold, org_hold.hold);
    assert!(lifted.hold.is_none());
    change_space_hold(&state, tenant, SpaceHoldScope::Tenant, None).await?;
    assert!(read_space(&state, caller, SPACE).await?.hold.is_none());
    assert_hold_events(fixture).await
}

async fn assert_hold_events(fixture: &Fixture) -> anyhow::Result<()> {
    let hold_event = |event: &Event| event.kind == SPACE_HOLD_CHANGED.name;
    let events: Vec<_> = wait_for_events(&fixture.database, 6, hold_event)
        .await?
        .into_iter()
        .filter(hold_event)
        .collect();
    assert_eq!(events.len(), 6);
    for (index, event) in events[..3].iter().enumerate() {
        assert_eq!(event.metadata["after"]["revision"], json!(index + 1));
        assert_eq!(
            event.metadata["after"]["set_at"],
            events[0].metadata["after"]["set_at"]
        );
        assert!(event.actor.is_none());
    }
    assert!(events.iter().all(
        |event| !json!(event.metadata).to_string().contains("Review")
            && event.metadata["reason"] == "review_required"
    ));
    assert_eq!(events[3].refs.record.as_ref().unwrap().kind, "tenant");
    assert_eq!(events[4].metadata["after"]["held"], false);
    Ok(())
}

#[tokio::test]
async fn lift_restarts_claim_at_configured_duration_and_worker_uses_shorter_deadline() {
    with_postgres(async |fixture| shorter_restart(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shorter_restart(fixture).await.unwrap()).await;
}

async fn shorter_restart(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let start = timed(fixture, &clock, 3600);
    let task = new_task(&start, &fixture.agent, "Review procedure").await;
    let planned = start
        .run_write(async |write| {
            lorebay_core::plan_task(
                write,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                "Follow-up plan".to_owned().try_into().unwrap(),
            )
            .await
        })
        .await?;
    start
        .run_write(async |write| {
            lorebay_core::claim_task(write, &fixture.agent, super::helpers::target(&planned)).await
        })
        .await?;
    let later_space = seed_skipped_page(fixture, &clock).await?;
    clock.advance(300);
    let tenant = &fixture.person.tenant_id;
    hold_for_review(&start, tenant, SpaceHoldScope::Tenant).await?;
    clock.advance(300);
    hold_for_review(&start, tenant, later_space).await?;
    let lift = timed(fixture, &clock, 1800);
    change_space_hold(&lift, tenant, SpaceHoldScope::Tenant, None).await?;
    let expected_lift = clock.now();
    clock.advance(1);
    change_space_hold(&timed(fixture, &clock, 259_200), tenant, later_space, None).await?;
    let expected = DateTime::<Utc>::from(expected_lift).timestamp_millis() + 1_800_000;
    let new_config = timed(fixture, &clock, 7200);
    let claim = read(&new_config, fixture, &task).await?.claim.unwrap();
    assert_eq!(claim.lapses_at, expected);
    assert!(!claim.lapsed);
    assert_lapse_scan(fixture, &new_config, &clock, (&task, &planned), expected).await
}

async fn assert_lapse_scan(
    fixture: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
    (task, planned): (&CreatedTask, &CreatedTask),
    expected: i64,
) -> anyhow::Result<()> {
    clock.advance(1801);
    let after_skipped = state
        .run_write(async |w| change_lapsed_claims(w, None).await)
        .await?;
    assert!(after_skipped.is_some());
    let lapse_fact = |record: &Event| {
        record.kind == "task.flags_changed"
            && record.metadata["after"]["flags"]
                .as_array()
                .is_some_and(|flags| flags.contains(&json!("claim_lapsed")))
    };
    let early =
        lorebay_core::read_events(&fixture.database, lorebay_core::Position::START, 1_000).await?;
    assert!(!early.iter().any(lapse_fact));
    drain_lapses(state, after_skipped).await?;
    let events = wait_for_events(&fixture.database, 2, lapse_fact).await?;
    assert_eq!(
        events
            .iter()
            .filter(|event| lapse_fact(event))
            .map(|event| event.occurred_at.timestamp_millis())
            .collect::<Vec<_>>(),
        [expected, expected]
    );
    clock.advance(86_400);
    drain_lapses(state, None).await?;
    for (task, outcome) in [(task, "failed"), (planned, "planned")] {
        let read = read(state, fixture, task).await?;
        let deadline = expected + 86_400_000;
        assert_eq!(read.state.as_str(), outcome);
        assert_eq!(read.state_changed_at, deadline);
        assert_eq!(read.ended_at, (outcome == "failed").then_some(deadline));
    }
    Ok(())
}

async fn seed_skipped_page(
    fixture: &Fixture,
    clock: &Arc<StepClock>,
) -> anyhow::Result<SpaceHoldScope> {
    let state = timed(fixture, clock, 1200);
    let input = NewSpace::new("Long running queue".into(), None)?;
    let space = create_space_as_owner(&state, &fixture.person, input).await?;
    fixture.join_agent(&fixture.agent, &space.id).await;
    for number in 1..=32 {
        state
            .run_write(async |write| {
                lorebay_core::create_task(
                    write,
                    &fixture.agent,
                    &space.id,
                    format!("Review item {number}").try_into().unwrap(),
                )
                .await
            })
            .await?;
    }
    Ok(SpaceHoldScope::Space(Uuid::parse_str(&space.id)?))
}

async fn drain_lapses(
    state: &LibraryState,
    mut after: Option<lorebay_core::LapseCursor>,
) -> anyhow::Result<()> {
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await?
    {
        after = Some(next);
    }
    Ok(())
}

#[tokio::test]
async fn overlapping_holds_freeze_elapsed_work_until_the_last_lift() {
    with_postgres(async |fixture| overlap(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| overlap(fixture).await.unwrap()).await;
}

async fn overlap(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = timed(fixture, &clock, 1800);
    let tenant = &fixture.person.tenant_id;
    let space = read_space(&state, &fixture.person, SPACE).await?;
    let specific = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    let org = SpaceHoldScope::Tenant;
    for (first, last) in [(org, specific), (specific, org)] {
        for lift_first in [true, false] {
            let task = new_task(&state, &fixture.agent, "Continue after review").await;
            change_space_hold(&state, tenant, first, Some(input("Initial review."))).await?;
            clock.advance(60);
            change_space_hold(&state, tenant, last, Some(input("Overlapping review."))).await?;
            clock.advance(3600);
            let (early, late) = if lift_first {
                (first, last)
            } else {
                (last, first)
            };
            change_space_hold(&state, tenant, early, None).await?;
            assert!(!read(&state, fixture, &task).await?.claim.unwrap().lapsed);
            clock.advance(60);
            change_space_hold(&state, tenant, late, None).await?;
            let expected = DateTime::<Utc>::from(clock.now()).timestamp_millis() + 1_800_000;
            assert_eq!(
                read(&state, fixture, &task).await?.claim.unwrap().lapses_at,
                expected
            );
        }
    }
    Ok(())
}

fn timed(fixture: &Fixture, clock: &Arc<StepClock>, seconds: u64) -> LibraryState {
    fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(TaskTimers {
            claim_lease: Duration::from_secs(seconds),
            ..TaskTimers::default()
        }),
        ..Gates::default()
    })
}

async fn read(
    state: &LibraryState,
    fixture: &Fixture,
    task: &CreatedTask,
) -> anyhow::Result<lorebay_core::Task> {
    let read = read_task_by_id(state, &fixture.person, task.task_id.expose(), None).await?;
    Ok(read.task)
}
