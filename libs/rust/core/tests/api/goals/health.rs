use std::sync::Arc;
use std::time::SystemTime;

use chrono::DateTime;
use lorebay_core::{LibraryState, SpaceHoldScope, change_goal_health, change_space_hold};

use super::changes::title_change;
use super::*;
use crate::helpers::Gates;
use crate::space_hold::hold_for_review;
use crate::task_claims::StepClock;

pub(super) fn clock() -> Arc<StepClock> {
    Arc::new(StepClock::at(SystemTime::from(
        DateTime::parse_from_rfc3339("2026-12-01T12:00:00Z").unwrap(),
    )))
}
pub(super) async fn tick(state: &LibraryState) {
    let mut after = None;
    loop {
        after = state
            .run_write(async |write| change_goal_health(write, after).await)
            .await
            .unwrap();
        if after.is_none() {
            break;
        }
    }
}
async fn current(state: &LibraryState, caller: &Caller, key: &str) -> Goal {
    get_goal(state, caller, SPACE, key, None)
        .await
        .unwrap()
        .goal
}

#[tokio::test]
async fn change_goal_health_turns_goals_at_risk_then_off_track() {
    databases(async |f| {
        f.space().await;
        let clock = clock();
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        });
        for due in ["2026-12-02", "2026-12-31"] {
            let mut terms = input();
            terms.due = due.into();
            state
                .run_write(async |write| set_goal(write, &f.person, SPACE, terms).await)
                .await
                .unwrap();
        }
        tick(&state).await;
        assert!(
            current(&state, &f.person, "G-1")
                .await
                .health
                .health
                .is_none()
        );
        clock.advance(24 * 3600 + 1);
        tick(&state).await;
        for key in ["G-1", "G-2"] {
            let goal = current(&state, &f.person, key).await;
            assert_eq!(
                goal.health.health,
                Some(lorebay_core::GoalHealthValue::AtRisk)
            );
            assert_eq!(goal.health.reason, format!("No agent is working on {key}"));
        }
        assert_past_deadline(f, &state, &clock).await;
    })
    .await;
}

#[tokio::test]
async fn change_goal_health_skips_goals_in_held_and_archived_spaces() {
    for mode in ["held", "archived"] {
        databases(async |f| frozen_health(f, mode).await).await;
    }
}

async fn frozen_health(f: &Fixture, mode: &str) {
    f.space().await;
    let clock = clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    state
        .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
        .await
        .unwrap();
    let space = lorebay_core::read_space(&state, &f.person, SPACE)
        .await
        .unwrap();
    let scope = SpaceHoldScope::Space(uid(&space.id));
    if mode == "held" {
        hold_for_review(&state, &f.person.tenant_id, scope)
            .await
            .unwrap();
    } else {
        archive_space(&state, &f.person, SPACE, true).await.unwrap();
    }
    clock.advance(25 * 3600);
    tick(&state).await;
    assert!(
        current(&state, &f.person, "G-1")
            .await
            .health
            .health
            .is_none()
    );
    let events = lorebay_core::read_events(&f.database, lorebay_core::Position::START, 1_000)
        .await
        .unwrap();
    assert!(
        events
            .iter()
            .all(|event| event.kind != "goal.health_changed")
    );
    if mode == "held" {
        change_space_hold(&state, &f.person.tenant_id, scope, None)
            .await
            .unwrap();
    } else {
        restore_space(&state, &f.person, SPACE).await.unwrap();
    }
    tick(&state).await;
    assert_eq!(
        current(&state, &f.person, "G-1").await.health.health,
        Some(lorebay_core::GoalHealthValue::AtRisk)
    );
}

#[tokio::test]
async fn change_goal_health_records_once_under_concurrent_runs() {
    with_postgres(async |f| {
        f.space().await;
        let clock = clock();
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        });
        state
            .run_write(async |write| set_goal(write, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        clock.advance(25 * 3600);
        let (one, two) = tokio::join!(
            state.run_write(async |write| change_goal_health(write, None).await),
            state.run_write(async |write| change_goal_health(write, None).await)
        );
        one.unwrap();
        two.unwrap();
        let events = wait_for_events(&f.database, 1, |event| event.kind == "goal.health_changed")
            .await
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "goal.health_changed")
                .count(),
            1
        );
    })
    .await;
}

async fn assert_past_deadline(f: &Fixture, state: &LibraryState, clock: &StepClock) {
    clock.advance(24 * 3600 - 1);
    let mut terms = input();
    terms.due = "2026-12-31".into();
    state
        .run_write(async |write| set_goal(write, &f.person, SPACE, terms).await)
        .await
        .unwrap();
    tick(state).await;
    let goal = current(state, &f.person, "G-1").await;
    assert_eq!(goal.health.reason, "1 d past deadline");
    assert_eq!(
        goal.health.fired[0].health,
        lorebay_core::GoalHealthValue::AtRisk
    );
    let listed = list_goals(state, &f.person, SPACE, GoalQuery::default(), page())
        .await
        .unwrap();
    assert_eq!(
        listed
            .items
            .iter()
            .map(|goal| goal.key.as_str())
            .collect::<Vec<_>>(),
        ["G-1", "G-2", "G-3"]
    );
    let changed = state
        .run_write(async |write| {
            lorebay_core::change_goal(
                write,
                &f.person,
                SPACE,
                "G-1",
                lorebay_core::GoalChanges {
                    due: Some("2026-12-11".into()),
                    ..title_change(1)
                },
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(
        changed.health.health,
        Some(lorebay_core::GoalHealthValue::AtRisk)
    );
    let events = wait_for_events(&f.database, 4, |event| event.kind == "goal.health_changed")
        .await
        .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "goal.health_changed")
            .count(),
        4
    );
}
