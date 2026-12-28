use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use futures_util::future::BoxFuture;
use lorebay_core::{
    Caller, GoalHealthValue, GoalUpdateVerification, LibraryState, NewGoalUpdate, PersonTimeZones,
    RecordedGoalUpdate, add_goal_update, get_goal,
};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::health::{clock, tick};
use super::pursuit::{at, pursue, read};
use super::{databases, input};
use crate::helpers::{Fixture, Gates, SPACE, new_space, target};
use crate::task_claims::StepClock;

fn report(health: GoalHealthValue) -> NewGoalUpdate {
    NewGoalUpdate {
        headline: Some("The release is ready for review".into()),
        health: Some(health),
        ..NewGoalUpdate::default()
    }
}

async fn setup(f: &Fixture, cadence: &str) -> (LibraryState, Arc<StepClock>) {
    f.space().await;
    let clock = clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let mut goal = input();
    for wording in ["The rollout is documented", "The export has ten rows"] {
        let mut check = goal.checks[0].clone();
        check.wording = Some(wording.into());
        goal.checks.push(check);
    }
    goal.cadence = Some(cadence.into());
    state
        .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    pursue(&state, &f.agent, "G-1").await.unwrap();
    (state, clock)
}

async fn send(
    state: &LibraryState,
    caller: &Caller,
    input: NewGoalUpdate,
) -> Result<RecordedGoalUpdate, lorebay_core::GoalError> {
    state
        .run_write(async |w| add_goal_update(w, caller, at("G-1"), input).await)
        .await
}

#[tokio::test]
async fn goal_update_closes_earliest_period_and_joins_it_until_due() {
    databases(async |f| {
        let (state, clock) = setup(f, "daily").await;
        let first = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        clock.advance(1);
        let delivered = record_work(f, &state).await;
        clock.advance(1);
        let mut update = report(GoalHealthValue::OnTrack);
        update.results.push(delivered.clone());
        let second = send(&state, &f.agent, update).await.unwrap();
        let linked = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .latest_update
            .unwrap();
        assert_eq!(linked.results[0].task, delivered.task);
        assert_eq!(linked.results[0].version, 1);
        assert_eq!(first.period, 1);
        assert_eq!(second.period, 1);
        assert_eq!(first.counts.rounds, 0);
        assert_eq!(second.counts.rounds, 1);
        assert_eq!(
            (
                second.counts.results,
                second.counts.tasks_ended,
                second.counts.findings
            ),
            (1, 1, 1)
        );
        assert_eq!(second.fired.len(), 1);
        clock.advance(2 * 24 * 3600);
        tick(&state).await;
        let third = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(third.period, 2);
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.health.history.len(), 1);
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OffTrack)
        );
    })
    .await;
}

#[tokio::test]
async fn goal_update_spend_counts_on_its_goal() {
    databases(async |f| {
        let (state, _) = setup(f, "weekly").await;
        let mut update = report(GoalHealthValue::OnTrack);
        update.spend = Some(
            lorebay_core::SpendInput::builder()
                .amount(Some(12.0))
                .unit(Some("usd".into()))
                .basis(Some("metered".into()))
                .as_of(Some("2026-12-01T12:00:00Z".into()))
                .build(),
        );
        send(&state, &f.agent, update).await.unwrap();
        let read = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        assert_eq!(read.goal.spend.other_units[0].amount, 12.0);
        assert!(read.latest_update.unwrap().spend_report_id.is_some());
    })
    .await;
}

#[tokio::test]
async fn goal_update_refuses_non_pursuers_and_incomplete_updates_without_writing() {
    databases(async |f| {
        let (state, _) = setup(f, "weekly").await;
        let other = f.agent_named(&f.person, "Scout").await;
        f.join_agent(&other, SPACE).await;
        let cases = [
            (&other, report(GoalHealthValue::OnTrack), "goal.not_pursuer"),
            (
                &f.person,
                report(GoalHealthValue::OnTrack),
                "goal.not_pursuer",
            ),
            (
                &f.agent,
                NewGoalUpdate {
                    headline: None,
                    ..report(GoalHealthValue::OnTrack)
                },
                "validation.failed",
            ),
            (
                &f.agent,
                NewGoalUpdate {
                    health: None,
                    ..report(GoalHealthValue::OnTrack)
                },
                "validation.failed",
            ),
        ];
        for (caller, input, code) in cases {
            let error = send(&state, caller, input).await.unwrap_err();
            assert_eq!(error.problem().unwrap().code.code, code);
        }
        assert!(
            get_goal(&state, &f.person, SPACE, "G-1", None)
                .await
                .unwrap()
                .latest_update
                .is_none()
        );
    })
    .await;
}

#[tokio::test]
async fn goal_update_refuses_results_from_another_goal_or_space() {
    databases(async |f| {
        let (state, _) = setup(f, "weekly").await;
        for reference in foreign_results(f, &state).await {
            let mut input = report(GoalHealthValue::OnTrack);
            input.results.push(lorebay_core::NewRoundUsed {
                task: reference,
                version: 1,
            });
            let error = send(&state, &f.agent, input)
                .await
                .unwrap_err()
                .problem()
                .unwrap();
            assert_eq!(error.code.code, "validation.failed");
            assert_eq!(error.errors[0].field, "results.0.task");
        }
    })
    .await;
}

#[tokio::test]
async fn stopped_update_ends_pursuit_but_done_never_achieves_goal() {
    databases(async |f| {
        let (state, _) = setup(f, "weekly").await;
        state
            .run_write(async |w| {
                lorebay_core::add_finding(
                    w,
                    &f.person,
                    at("G-1"),
                    "C-1",
                    lorebay_core::NewFinding {
                        verdict: Some(lorebay_core::GoalVerdict::Pass),
                        note: Some("The release opens in the browser".into()),
                        wording_version: Some(1),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        let mut done = report(GoalHealthValue::OnTrack);
        done.done = true;
        done.verified.push(GoalUpdateVerification {
            check: "C-1".into(),
            text: "The export is usable".into(),
        });
        send(&state, &f.agent, done).await.unwrap();
        let goal = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        assert_eq!(goal.goal.state, lorebay_core::GoalState::Active);
        assert!(goal.latest_update.unwrap().words.contains("1 of 3 checked"));
        let mut stopped = report(GoalHealthValue::AtRisk);
        stopped.stopped = Some("The tool reached its limit".into());
        let answer = send(&state, &f.agent, stopped).await.unwrap();
        assert!(answer.next_update_due.is_none());
        let goal = read(&state, &f.person, "G-1").await;
        assert!(goal.pursuer.is_none());
        assert_eq!(goal.released.unwrap().reason, "The tool reached its limit");
    })
    .await;
}

#[tokio::test]
async fn missed_update_sets_health_and_records_one_history_entry() {
    databases(async |f| {
        let (state, clock) = setup(f, "daily").await;
        let goal = read(&state, &f.person, "G-1").await;
        assert!(
            goal.health
                .reason
                .starts_with("New · first update due Dec 2")
        );
        clock.advance(3 * 24 * 3600);
        tick(&state).await;
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.health.health, Some(GoalHealthValue::UpdateMissing));
        assert_eq!(goal.health.history.len(), 1);
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(
            read(&state, &f.person, "G-1").await.health.health,
            Some(GoalHealthValue::OnTrack)
        );
    })
    .await;
}

#[tokio::test]
async fn stated_health_counts_before_first_due_and_never_hides_a_failed_check() {
    databases(async |f| {
        let (state, _) = setup(f, "weekly").await;
        for health in [GoalHealthValue::AtRisk, GoalHealthValue::OffTrack] {
            send(&state, &f.agent, report(health)).await.unwrap();
            let goal = read(&state, &f.person, "G-1").await;
            assert_eq!(goal.health.health, Some(health));
            assert!(goal.health.stated.unwrap().contains("says"));
        }
        state
            .run_write(async |w| {
                lorebay_core::add_finding(
                    w,
                    &f.person,
                    at("G-1"),
                    "C-1",
                    lorebay_core::NewFinding {
                        verdict: Some(lorebay_core::GoalVerdict::Fail),
                        note: Some("The export is empty".into()),
                        wording_version: Some(1),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.health.health, Some(GoalHealthValue::OffTrack));
        assert!(goal.health.reason.starts_with("C-1 failed"));
    })
    .await;
}

struct Berlin;
impl PersonTimeZones for Berlin {
    fn time_zones<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, anyhow::Result<HashMap<Uuid, String>>> {
        Box::pin(async move {
            Ok(people
                .iter()
                .map(|&id| (id, "Europe/Berlin".into()))
                .collect())
        })
    }
}

#[tokio::test]
async fn goal_periods_preserve_monthly_due_day_and_cross_clock_changes() {
    databases(async |f| {
        f.space().await;
        for (number, at_time, cadence, expected) in [
            (
                1,
                "2027-01-31T12:00:00Z",
                "monthly",
                "2027-02-28T22:59:59.999Z",
            ),
            (
                2,
                "2027-03-21T12:00:00Z",
                "weekly",
                "2027-03-28T21:59:59.999Z",
            ),
        ] {
            let clock = Arc::new(StepClock::at(SystemTime::from(
                chrono::DateTime::parse_from_rfc3339(at_time).unwrap(),
            )));
            let state = f.state_with(Gates {
                clock: Some(clock.clone()),
                person_time_zones: Some(Arc::new(Berlin)),
                ..Gates::default()
            });
            let mut goal = input();
            goal.cadence = Some(cadence.into());
            state
                .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, goal).await)
                .await
                .unwrap();
            let key = format!("G-{number}");
            pursue(&state, &f.agent, &key).await.unwrap();
            let goal = read(&state, &f.person, &key).await;
            assert_eq!(goal.next_update_due.unwrap().wire_value(), expected);
            if number == 1 {
                next_month(f, &state, &clock, &key).await;
            }
        }
    })
    .await;
}

async fn next_month(f: &Fixture, state: &LibraryState, clock: &StepClock, key: &str) {
    clock.advance(29 * 24 * 3600);
    tick(state).await;
    state
        .run_write(async |w| {
            add_goal_update(w, &f.agent, at(key), report(GoalHealthValue::OnTrack)).await
        })
        .await
        .unwrap();
    assert_eq!(
        read(state, &f.person, key)
            .await
            .next_update_due
            .unwrap()
            .wire_value(),
        "2027-03-31T21:59:59.999Z"
    );
}

#[tokio::test]
async fn unpursued_periods_are_skipped_and_reopening_starts_the_next_period() {
    databases(async |f| {
        let (state, clock) = setup(f, "daily").await;
        state
            .run_write(async |w| {
                lorebay_core::release_goal(w, &f.agent, at("G-1"), "Waiting for a new brief").await
            })
            .await
            .unwrap();
        clock.advance(4 * 24 * 3600);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert!(goal.next_update_due.is_none());
        assert_ne!(goal.health.health, Some(GoalHealthValue::UpdateMissing));
        state
            .run_write(async |w| {
                lorebay_core::drop_goal(
                    w,
                    &f.person,
                    SPACE,
                    "G-1",
                    lorebay_core::GoalDrop {
                        reason: "The launch changed".into(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap();
        clock.advance(24 * 3600);
        state
            .run_write(async |w| lorebay_core::reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        let update = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert!(update.period > 1);
        assert_eq!(
            read(&state, &f.person, "G-1").await.state,
            lorebay_core::GoalState::Active
        );
    })
    .await;
}

#[tokio::test]
async fn goal_update_advances_elapsed_period_before_assigning_update() {
    databases(async |f| {
        let (state, clock) = setup(f, "daily").await;
        let first = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(first.period, 1);
        clock.advance(2 * 24 * 3600);
        let second = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(second.period, 2);
        tick(&state).await;
        assert!(
            lorebay_core::goal_updates_due(&state, &f.agent)
                .await
                .unwrap()
                .is_empty()
        );
        clock.advance(36 * 3600);
        tick(&state).await;
        assert_ne!(
            read(&state, &f.person, "G-1").await.health.health,
            Some(GoalHealthValue::UpdateMissing)
        );
    })
    .await;
}

#[tokio::test]
async fn elapsed_period_keeps_prior_health_when_next_period_changes_health() {
    databases(async |f| {
        let (state, clock) = setup(f, "daily").await;
        let mut p1 = report(GoalHealthValue::OnTrack);
        p1.headline = Some("Period 1 healthy".into());
        assert_eq!(send(&state, &f.agent, p1).await.unwrap().period, 1);
        clock.advance(2 * 24 * 3600);
        let mut p2 = report(GoalHealthValue::OffTrack);
        p2.headline = Some("Period 2 blocked".into());
        assert_eq!(send(&state, &f.agent, p2).await.unwrap().period, 2);
        let history = read(&state, &f.person, "G-1").await.health.history;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].health, Some(GoalHealthValue::OnTrack));
        assert!(history[0].reason.contains("Period 1 healthy"));
        assert!(!history[0].reason.contains("Period 2 blocked"));
    })
    .await;
}

#[tokio::test]
async fn missed_period_keeps_missing_health_when_later_update_arrives_before_job() {
    databases(async |f| {
        let (state, clock) = setup(f, "weekly").await;
        clock.advance(9 * 24 * 3600);
        let mut update = report(GoalHealthValue::OnTrack);
        update.headline = Some("Back on track".into());
        assert_eq!(send(&state, &f.agent, update).await.unwrap().period, 2);
        let history = read(&state, &f.person, "G-1").await.health.history;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].health, Some(GoalHealthValue::UpdateMissing));
        assert!(!history[0].reason.contains("Back on track"));
    })
    .await;
}

async fn record_work(f: &Fixture, state: &LibraryState) -> lorebay_core::NewRoundUsed {
    let task = super::tasks::start(state, &f.agent, SPACE, "Prepare the launch", Some("G-1")).await;
    finish_result(state, &f.agent, &task).await;
    let finding = lorebay_core::NewRoundFinding {
        check: "C-1".into(),
        finding: lorebay_core::NewFinding {
            verdict: Some(lorebay_core::GoalVerdict::Fail),
            evidence: Some("https://ci.example.com/runs/42".into()),
            ..Default::default()
        },
    };
    state
        .run_write(async |w| {
            lorebay_core::add_round(
                w,
                &f.agent,
                at("G-1"),
                lorebay_core::NewRound {
                    headline: "Peer review finished".into(),
                    findings: vec![finding],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    lorebay_core::NewRoundUsed {
        task: task.task_id.expose().to_owned(),
        version: 1,
    }
}

async fn finish_result(state: &LibraryState, caller: &Caller, task: &lorebay_core::CreatedTask) {
    let result = lorebay_core::TaskResultInput::try_new(
        lorebay_core::TaskResultDraft::builder()
            .headline(Some("Launch preparation delivered".to_owned()))
            .build(),
    )
    .unwrap();
    let input = lorebay_core::TaskFinishInput::builder()
        .ending(lorebay_core::TaskEnding::Done)
        .result(Some(result))
        .build();
    state
        .run_write(async |w| lorebay_core::finish_task(w, caller, target(task), input).await)
        .await
        .unwrap();
}

async fn foreign_results(f: &Fixture, state: &LibraryState) -> Vec<String> {
    state
        .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, input()).await)
        .await
        .unwrap();
    let other_goal = super::tasks::start(
        state,
        &f.agent,
        SPACE,
        "Prepare a different goal",
        Some("G-2"),
    )
    .await;
    finish_result(state, &f.agent, &other_goal).await;
    let (space, _) = state
        .run_write(async |w| new_space(w, &f.person, "elsewhere").await)
        .await
        .unwrap();
    let other = f.agent_named(&f.person, "Other space agent").await;
    f.join_agent(&other, &space.id).await;
    let other_space = super::tasks::start(state, &other, &space.id, "Private delivery", None).await;
    finish_result(state, &other, &other_space).await;
    vec![
        other_goal.task_id.expose().to_owned(),
        other_space.task_id.expose().to_owned(),
    ]
}

#[tokio::test]
async fn changing_terms_clears_earlier_stated_health() {
    databases(async |f| {
        let (state, clock) = setup(f, "weekly").await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert!(goal.health.stated.is_some());
        assert_eq!(goal.health.health, Some(GoalHealthValue::OnTrack));
        clock.advance(10);
        let title_only = lorebay_core::GoalChanges {
            version: 1,
            title: Some("Renamed launch".into()),
            ..Default::default()
        };
        state
            .run_write(async |w| {
                lorebay_core::change_goal(w, &f.person, SPACE, "G-1", title_only).await
            })
            .await
            .unwrap();
        let renamed = read(&state, &f.person, "G-1").await;
        assert!(renamed.health.stated.is_some());
        assert_eq!(renamed.health.health, Some(GoalHealthValue::OnTrack));
        clock.advance(10);
        let changes = lorebay_core::GoalChanges {
            version: 2,
            checks: vec![lorebay_core::GoalCheckChange {
                check: Some("C-1".into()),
                wording: Some("Every test passes in staging".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        state
            .run_write(async |w| {
                lorebay_core::change_goal(w, &f.person, SPACE, "G-1", changes).await
            })
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert!(goal.health.stated.is_none());
        assert!(!goal.health.reason.contains("says"));
        assert_eq!(goal.health.health, None);
        clock.advance(8 * 24 * 3600);
        tick(&state).await;
        let captured = read(&state, &f.person, "G-1").await;
        assert_eq!(captured.health.history.len(), 1);
        assert_eq!(
            captured.health.history[0].health,
            Some(GoalHealthValue::OnTrack)
        );
        assert!(
            !captured.health.history[0].reason.contains("says"),
            "{}",
            captured.health.history[0].reason
        );
    })
    .await;
}
