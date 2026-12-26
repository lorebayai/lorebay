use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use lorebay_core::{
    CreatedTask, Event, LibraryState, NewSpace, SPACE_HOLD_CHANGED, SpaceError, SpaceHoldInput,
    SpaceHoldScope, TaskSettings, TenantError, change_space_hold, create_space_as_owner,
    read_space, read_task_by_id,
};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_types::Clock;
use serde_json::json;
use uuid::Uuid;

use super::helpers::messages;
use super::helpers::{
    Fixture, Gates, SPACE, new_task, wait_for_events, with_postgres, with_sqlite,
};
use super::task_claims::StepClock;

const HOLD_SENTENCES: [&str; 4] = [
    "Review open.",
    "Review continues.",
    "Review closing.",
    "Namespace review.",
];

fn input(sentence: &str) -> SpaceHoldInput {
    SpaceHoldInput::builder()
        .reason("review_required")
        .sentence(message!(
            messages,
            "review-required",
            sentence = MessageValue::Text(sentence.into())
        ))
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
async fn unregistered_space_hold_is_refused_without_changing_hold() {
    with_postgres(async |fixture| unregistered_hold(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| unregistered_hold(fixture).await.unwrap()).await;
}

async fn unregistered_hold(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (state, caller) = (&fixture.state, &fixture.person);
    let space = read_space(state, caller, SPACE).await?;
    let scope = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    let mut unregistered = review_hold();
    unregistered.reason = "unknown_hold".into();
    let error = change_space_hold(state, &caller.tenant_id, scope, Some(unregistered))
        .await
        .unwrap_err();
    assert!(matches!(error, SpaceError::Internal(_)));
    assert!(error.to_string().contains("unknown_hold"));
    assert_eq!(read_space(state, caller, SPACE).await?.hold, space.hold);
    hold_for_review(state, &caller.tenant_id, scope).await?;
    let before = read_space(state, caller, SPACE).await?.hold;
    let mut unregistered = review_hold();
    unregistered.reason = "unknown_hold".into();
    assert!(
        change_space_hold(state, &caller.tenant_id, scope, Some(unregistered))
            .await
            .is_err()
    );
    assert_eq!(read_space(state, caller, SPACE).await?.hold, before);
    Ok(())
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
    for sentence in &HOLD_SENTENCES[..3] {
        let hold = change_space_hold(&state, tenant, scope, Some(input(sentence))).await?;
        assert!(hold.changed);
        assert_eq!(hold.hold.as_ref().unwrap().sentence, *sentence);
        assert_eq!(
            json!(hold.hold.as_ref().unwrap().values),
            json!({"sentence":sentence})
        );
        assert_eq!(hold.effective_hold, hold.hold);
    }
    let repeat = change_space_hold(&state, tenant, scope, Some(input(HOLD_SENTENCES[2]))).await?;
    assert!(!repeat.changed);
    let org_hold = change_space_hold(
        &state,
        tenant,
        SpaceHoldScope::Tenant,
        Some(input(HOLD_SENTENCES[3])),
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
    for event in &events {
        for snapshot in ["before", "after"] {
            assert!(event.metadata[snapshot].get("sentence").is_none());
        }
        let metadata = json!(event.metadata).to_string();
        assert!(
            HOLD_SENTENCES
                .iter()
                .all(|sentence| !metadata.contains(sentence))
        );
        assert_eq!(event.metadata["reason"], "review_required");
    }
    assert_eq!(events[3].refs.record.as_ref().unwrap().kind, "tenant");
    assert_eq!(events[4].metadata["after"]["held"], false);
    Ok(())
}

#[tokio::test]
async fn lift_restarts_frozen_claims_after_the_last_hold() {
    with_postgres(async |fixture| restart_claims(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| restart_claims(fixture).await.unwrap()).await;
}

async fn restart_claims(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let initial = timed(fixture, &clock, 3600);
    let lift = timed(fixture, &clock, 1800);
    let later = timed(fixture, &clock, 7200);
    let tenant = &fixture.person.tenant_id;
    let space = read_space(&initial, &fixture.person, SPACE).await?;
    let local = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    let org = SpaceHoldScope::Tenant;
    for (first, overlap, last) in [
        (org, None, org),
        (org, Some(local), org),
        (org, Some(local), local),
        (local, Some(org), org),
        (local, Some(org), local),
    ] {
        let task = new_task(&initial, &fixture.agent, "Continue after review").await;
        clock.advance(60);
        hold_for_review(&initial, tenant, first).await?;
        if let Some(second) = overlap {
            clock.advance(60);
            hold_for_review(&initial, tenant, second).await?;
            let early = if last == first { second } else { first };
            clock.advance(3600);
            change_space_hold(&lift, tenant, early, None).await?;
            assert!(!read(&later, fixture, &task).await?.claim.unwrap().lapsed);
        }
        clock.advance(3600);
        change_space_hold(&lift, tenant, last, None).await?;
        let expected = DateTime::<Utc>::from(clock.now()).timestamp_millis() + 1_800_000;
        assert_eq!(
            read(&later, fixture, &task).await?.claim.unwrap().lapses_at,
            expected
        );
    }
    Ok(())
}

fn timed(fixture: &Fixture, clock: &Arc<StepClock>, seconds: u64) -> LibraryState {
    fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(TaskSettings {
            claim_lease: Duration::from_secs(seconds),
            ..TaskSettings::default()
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
