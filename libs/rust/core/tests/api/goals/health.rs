use lorebay_core::restore_space;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::DateTime;
use lorebay_core::{LibraryState, SpaceHoldScope, change_goal_health, change_space_hold};
use uuid::Uuid;

use super::changes::title_change;
use super::*;
use crate::catch_up::SharedChannelResolver;
use crate::helpers::{self, Gates, Pause, complete_registered_file, next_pid, register, target};
use crate::person_requests::relays::{decision, relay_state};
use crate::space_hold::hold_for_review;
use crate::task_claims::StepClock;

pub(super) fn clock() -> Arc<StepClock> {
    Arc::new(StepClock::at(SystemTime::from(
        DateTime::parse_from_rfc3339("2026-12-01T12:00:00Z").unwrap(),
    )))
}
pub(crate) async fn tick(state: &LibraryState) {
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
pub(super) async fn current(state: &LibraryState, caller: &Caller, key: &str) -> Goal {
    get_goal(state, caller, SPACE, key, None)
        .await
        .unwrap()
        .goal
}

pub(super) async fn assert_recipients(f: &Fixture, operation: &str, expected: &[Uuid]) {
    let matches = |event: &lorebay_core::Event| {
        event.kind == "goal.health_changed" && event.operation == operation
    };
    let events = wait_for_events(&f.database, 1, matches).await.unwrap();
    for event in events.iter().filter(|event| matches(event)) {
        assert_eq!(event.recipients, expected, "{event:?}");
    }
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
        assert_recipients(f, "ChangeGoalHealth", &[uid(f.person.person_id())]).await;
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
        helpers::archive_space_confirmed(&state, &f.person, SPACE)
            .await
            .unwrap();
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

const DAY: u64 = 86_400;

pub(super) async fn rules_goal(
    f: &Fixture,
    due: &str,
    cadence: &str,
) -> (LibraryState, Arc<StepClock>) {
    f.space().await;
    let clock = clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    set_rules_goal(f, &state, due, cadence).await;
    (state, clock)
}

async fn set_rules_goal(f: &Fixture, state: &LibraryState, due: &str, cadence: &str) {
    let mut goal = input();
    goal.due = due.into();
    goal.cadence = Some(cadence.into());
    goal.budget = Some(NewGoalBudget {
        amount: 400.0,
        unit: "USD".into(),
        words: None,
    });
    state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    super::pursuit::pursue(state, &f.agent, "G-1")
        .await
        .unwrap();
}

pub(super) fn has_reason(goal: &Goal, text: &str) -> bool {
    goal.health.reason.contains(text) || goal.health.fired.iter().any(|r| r.reason.contains(text))
}

pub(super) async fn spend_now(
    state: &LibraryState,
    clock: &StepClock,
    agent: &Caller,
    amount: f64,
) {
    use lorebay_types::Clock;
    let now: chrono::DateTime<chrono::Utc> = clock.now().into();
    let input = lorebay_core::SpendInput::builder()
        .amount(Some(amount))
        .unit(Some("USD".into()))
        .basis(Some("metered".into()))
        .as_of(Some(now.to_rfc3339()))
        .build();
    state
        .run_write(async |w| {
            lorebay_core::add_spend_report(w, agent, super::pursuit::at("G-1"), input).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn goal_health_no_check_passed_fires_at_late_share() {
    databases(async |f| {
        let (state, clock) = rules_goal(f, "2026-12-05", "daily").await;
        clock.advance(81 * 3600 - 1);
        tick(&state).await;
        assert_rule(&state, &f.person, ("G-1", "No check passed"), false).await;
        clock.advance(1);
        tick(&state).await;
        let goal = current(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.health,
            Some(lorebay_core::GoalHealthValue::AtRisk)
        );
        assert_eq!(goal.health.reason, "No check passed at 75% of time");
    })
    .await;
}

#[tokio::test]
async fn goal_health_spend_ahead_stops_when_coverage_lapses() {
    databases(async |f| {
        let (state, clock) = rules_goal(f, "2026-12-31", "daily").await;
        clock.advance(36 * 3600);
        tick(&state).await;
        spend_now(&state, &clock, &f.agent, 40.0).await;
        assert_rule(&state, &f.person, ("G-1", "of budget spent"), false).await;
        spend_now(&state, &clock, &f.agent, 312.0).await;
        let goal = current(&state, &f.person, "G-1").await;
        assert_eq!(goal.spend.coverage, Some(true));
        assert!(goal.health.reason.contains("78% of budget spent"));
        clock.advance(2 * DAY);
        tick(&state).await;
        let goal = current(&state, &f.person, "G-1").await;
        assert_eq!(goal.spend.coverage, Some(false));
        assert!(goal.spend.words.ends_with(" · spend partly reported"));
        assert!(!has_reason(&goal, "of budget spent"));
        assert_ne!(
            goal.health.health,
            Some(lorebay_core::GoalHealthValue::AtRisk)
        );
        let stopped = &goal.spend.stopped[0];
        assert_eq!(stopped.agent.id.to_string(), f.agent.agent().unwrap());
        assert_eq!(stopped.sponsor.id.to_string(), f.person.person_id());
        assert_eq!(stopped.last.amount, 312.0);
        assert!(stopped.words.starts_with("reports stopped 2 d ago"));
    })
    .await;
}

#[tokio::test]
async fn goal_health_silent_pursuer_fires_at_threshold() {
    databases(async |f| {
        let (state, clock) = rules_goal(f, "2026-12-31", "daily").await;
        clock.advance(3 * DAY - 1);
        tick(&state).await;
        assert_rule(&state, &f.person, ("G-1", "written nothing"), false).await;
        clock.advance(1);
        tick(&state).await;
        let goal = current(&state, &f.person, "G-1").await;
        assert!(goal.health.reason.contains("has written nothing for 3 d"));
    })
    .await;
}

async fn activity_goal(f: &Fixture) -> (LibraryState, Arc<StepClock>, lorebay_core::CreatedTask) {
    f.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now() - Duration::from_secs(DAY)));
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: Duration::from_secs(2 * DAY),
            ..Default::default()
        }),
        ..Gates::default()
    });
    set_rules_goal(f, &state, "2099-12-31", "daily").await;
    let task = super::tasks::start(&state, &f.agent, SPACE, "Release work", Some("G-1")).await;
    (state, clock, task)
}

#[derive(Clone, Copy, Debug)]
enum TaskActivity {
    Ask,
    Checkpoint,
    Child,
    File,
}

#[tokio::test]
async fn goal_health_keeps_task_activity_after_task_takeover() {
    for activity in [
        TaskActivity::Checkpoint,
        TaskActivity::Ask,
        TaskActivity::File,
        TaskActivity::Child,
    ] {
        databases(async |f| {
            let (state, clock, task) = activity_goal(f).await;
            clock.advance(DAY);
            let child = record_task_activity(f, &state, &task, activity, &clock).await;
            let other = f.agent_named(&f.agent, "Replacement").await;
            clock.advance(2 * DAY + 1);
            if let Some(child) = child {
                state
                    .run_write(async |w| lorebay_core::claim_task(w, &other, target(&child)).await)
                    .await
                    .unwrap();
            }
            state
                .run_write(async |w| lorebay_core::take_over_task(w, &other, target(&task)).await)
                .await
                .unwrap();
            let goal = current(&state, &f.person, "G-1").await;
            assert!(
                !has_reason(&goal, "written nothing"),
                "{activity:?}: {:?}",
                goal.health
            );
            clock.advance(DAY - 1);
            tick(&state).await;
            assert_rule(&state, &f.person, ("G-1", "written nothing"), true).await;
        })
        .await;
    }
}

async fn record_task_activity(
    f: &Fixture,
    state: &LibraryState,
    task: &lorebay_core::CreatedTask,
    activity: TaskActivity,
    clock: &StepClock,
) -> Option<lorebay_core::CreatedTask> {
    use lorebay_types::{Clock, unix_millis};
    match activity {
        TaskActivity::Checkpoint => {
            let input = lorebay_core::NewCheckpoint {
                used: Vec::new(),
                headline: "Release prepared".to_owned().try_into().unwrap(),
                body: None,
                steps: None,
                result: None,
                spend: None,
            };
            state
                .run_write(async |w| {
                    lorebay_core::add_checkpoint(w, &f.agent, target(task), input).await
                })
                .await
                .unwrap();
        }
        TaskActivity::Ask => {
            super::tasks::ask(
                state,
                (&f.agent, &f.person),
                task,
                ("Which route?", None, false),
            )
            .await;
        }
        TaskActivity::File => {
            let file = register(state, &f.streams, &f.agent, task).await;
            let done = complete_registered_file(state, &f.streams, &f.agent, &file).await;
            // File publication uses wall time, so align the test clock with its API answer.
            let elapsed = done.agent_file.completed_at - unix_millis(clock.now()).unwrap();
            clock.advance(u64::try_from(elapsed).unwrap().div_ceil(1000));
        }
        TaskActivity::Child => {
            return Some(
                super::tasks::try_plan(
                    state,
                    (&f.agent, SPACE),
                    task.task_id.expose(),
                    "Release child",
                    None,
                )
                .await
                .unwrap(),
            );
        }
    }
    None
}

#[tokio::test]
async fn goal_health_keeps_finished_activity_after_result_is_returned_and_reclaimed() {
    databases(async |f| {
        let (state, clock, task) = activity_goal(f).await;
        clock.advance(2 * DAY);
        let finish = lorebay_core::TaskFinishInput::builder()
            .ending(lorebay_core::TaskEnding::Done)
            .result(Some(
                lorebay_core::TaskResultInput::try_new(
                    lorebay_core::TaskResultDraft::builder()
                        .headline(Some("Release prepared".into()))
                        .build(),
                )
                .unwrap(),
            ))
            .build();
        state
            .run_write(async |w| {
                lorebay_core::finish_task(w, &f.agent, target(&task), finish).await
            })
            .await
            .unwrap();
        let returned = lorebay_core::ReturnTaskInput::builder()
            .version(1)
            .reason(lorebay_core::TaskReason::try_from("Check the release".to_owned()).unwrap())
            .build();
        state
            .run_write(async |w| {
                lorebay_core::return_task(w, &f.person, target(&task), returned).await
            })
            .await
            .unwrap();
        let other = f.agent_named(&f.agent, "Replacement").await;
        clock.advance(DAY);
        state
            .run_write(async |w| lorebay_core::claim_task(w, &other, target(&task)).await)
            .await
            .unwrap();
        assert_rule(&state, &f.person, ("G-1", "written nothing"), false).await;
        clock.advance(2 * DAY);
        tick(&state).await;
        assert_rule(&state, &f.person, ("G-1", "written nothing"), true).await;
    })
    .await;
}
async fn question_on_goal(
    f: &Fixture,
    state: &LibraryState,
) -> (lorebay_core::CreatedTask, lorebay_core::AskedRequest) {
    let task =
        super::tasks::start(state, &f.agent, SPACE, "Choose release route", Some("G-1")).await;
    let question = super::tasks::ask(
        state,
        (&f.agent, &f.person),
        &task,
        ("Which release route?", None, false),
    )
    .await;
    (task, question)
}

#[tokio::test]
async fn goal_health_holds_rules_back_without_hiding_stated_at_risk() {
    databases(async |f| {
        let (state, clock) = rules_goal(f, "2026-12-31", "weekly").await;
        let (_, _) = question_on_goal(f, &state).await;
        clock.advance(4 * 3600 + 1);
        tick(&state).await;
        let goal = current(&state, &f.person, "G-1").await;
        assert!(goal.health.health.is_none());
        assert!(has_reason(&goal, "R-1 waiting"));
        let input = lorebay_core::NewGoalUpdate {
            headline: Some("Route needs review".into()),
            health: Some(lorebay_core::GoalHealthValue::AtRisk),
            ..Default::default()
        };
        state
            .run_write(async |w| {
                lorebay_core::add_goal_update(w, &f.agent, super::pursuit::at("G-1"), input).await
            })
            .await
            .unwrap();
        let goal = current(&state, &f.person, "G-1").await;
        assert!(
            goal.health
                .reason
                .contains("says at risk · Route needs review")
        );
        assert!(
            goal.health
                .fired
                .iter()
                .any(|r| r.reason.contains("R-1 waiting"))
        );
        clock.advance(8 * DAY);
        tick(&state).await;
        let goal = current(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.health,
            Some(lorebay_core::GoalHealthValue::AtRisk)
        );
        assert!(!goal.health.reason.contains("says at risk"));
    })
    .await;
}

#[tokio::test]
async fn goal_health_question_wait_follows_task_moves_and_departure() {
    databases(async |f| {
        let (state, clock) = rules_goal(f, "2026-12-31", "daily").await;
        let mut second = input();
        second.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, second).await)
            .await
            .unwrap();
        clock.advance(36 * 3600);
        tick(&state).await;
        let (task, _) = question_on_goal(f, &state).await;
        clock.advance(4 * 3600 + 1);
        tick(&state).await;
        assert_rule(&state, &f.person, ("G-1", "R-1 waiting"), true).await;
        super::plans::work_done(&state, &f.agent, &task.key, "Route documented").await;
        assert_rule(&state, &f.person, ("G-1", "R-1 waiting"), true).await;
        let changes = lorebay_core::TaskChanges::builder()
            .goal(lorebay_core::TaskGoalChange::Under("G-2".into()))
            .build();
        state
            .run_write(async |w| {
                lorebay_core::change_task(w, &f.person, target(&task), changes).await
            })
            .await
            .unwrap();
        assert_rule(&state, &f.person, ("G-1", "R-1 waiting"), false).await;
        assert_rule(&state, &f.person, ("G-2", "R-1 waiting"), true).await;
        lorebay_core::remove_agent(&state, &f.person, SPACE, f.agent.agent().unwrap(), true)
            .await
            .unwrap();
        assert_rule(&state, &f.person, ("G-2", "R-1 waiting"), false).await;
    })
    .await;
}

async fn expire_health_hold(f: &Fixture, id: &str) {
    use sea_orm::{
        ConnectionTrait,
        sea_query::{Alias, Expr, ExprTrait, Query},
    };
    f.database
        .execute(
            &Query::update()
                .table(Alias::new("space_request_hold"))
                .value(
                    Alias::new("deadline_at"),
                    chrono::Utc::now() - chrono::Duration::minutes(1),
                )
                .and_where(Expr::col(Alias::new("request_id")).eq(uid(id)))
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await
        .unwrap();
}

async fn answer_health_question(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
    body: Value,
) -> lorebay_core::DecidedRequest {
    let input = serde_json::from_value(body).unwrap();
    state
        .run_write(async |w| lorebay_core::answer_request(w, caller, SPACE, id, input).await)
        .await
        .unwrap()
}

async fn shared_health(f: &Fixture, clock: &Arc<StepClock>) {
    let shared = f.state_with(Gates {
        clock: Some(clock.clone()),
        caller: Some(Arc::new(SharedChannelResolver)),
        ..Gates::default()
    });
    let goal = current(&shared, &f.person, "G-1").await;
    assert!(goal.health.reason.starts_with("A question waiting"));
    let goals = list_goals(&shared, &f.person, SPACE, GoalQuery::default(), page())
        .await
        .unwrap();
    assert_eq!(goals.items[0].health.reason, goal.health.reason);
    let input = lorebay_core::NewGoalUpdate {
        headline: Some("Route still waiting".into()),
        health: Some(lorebay_core::GoalHealthValue::OnTrack),
        ..Default::default()
    };
    let answer = shared
        .run_write(async |w| {
            lorebay_core::add_goal_update(w, &f.agent, super::pursuit::at("G-1"), input).await
        })
        .await
        .unwrap();
    assert!(
        answer
            .fired
            .iter()
            .any(|r| r.reason.starts_with("A question waiting"))
    );
    assert!(
        !serde_json::to_string(&answer.fired)
            .unwrap()
            .contains("R-1")
    );
}

#[tokio::test]
async fn goal_health_question_wait_clears_at_held_answer_deadline_and_returns_after_not_me() {
    for file_first in [false, true] {
        databases(async |f| {
            f.space().await;
            let clock = clock();
            let (state, relay) = relay_state(
                f,
                Gates {
                    clock: Some(clock.clone()),
                    ..Gates::default()
                },
            );
            set_rules_goal(f, &state, "2026-12-31", "daily").await;
            clock.advance(36 * 3600);
            let (task, id, option) = overdue_health_question(f, &state, &clock).await;
            shared_health(f, &clock).await;
            let web = Caller {
                channel: Some(lorebay_core::ActorChannel::Web),
                ..f.person.clone()
            };
            answer_health_question(&state, &web, &id, json!({"option":option,"hold":true})).await;
            freeze_health_hold(f, &id).await;
            spend_now(&state, &clock, &f.agent, 0.0).await;
            assert_rule(&state, &f.person, ("G-1", "R-1 waiting"), true).await;
            expire_health_hold(f, &id).await;
            clock.advance(3601);
            tick(&state).await;
            assert_rule(&state, &f.person, ("G-1", "R-1 waiting"), false).await;
            relayed_not_me_health((f, &state, &clock), (&relay, &web, &task), file_first).await;
        })
        .await;
    }
}

async fn relayed_not_me_health(
    (f, state, clock): (&Fixture, &LibraryState, &StepClock),
    (relay, web, task): (&Caller, &Caller, &lorebay_core::CreatedTask),
    file_first: bool,
) {
    let question = super::tasks::ask(
        state,
        (&f.agent, &f.person),
        task,
        ("Should we use East?", None, true),
    )
    .await;
    let id = question.request.details.id;
    clock.advance(4 * 3600 + 1);
    tick(state).await;
    assert_rule(state, &f.person, ("G-1", "R-2 waiting"), true).await;
    answer_health_question(
        state,
        relay,
        &id,
        json!({"text":"East","quote":"Use East."}),
    )
    .await;
    assert_rule(state, &f.person, ("G-1", "R-2 waiting"), false).await;
    let decision = decision(f, &id).await;
    let input = serde_json::from_value(json!({"decision":decision,"hold":true})).unwrap();
    state
        .run_write(async |w| {
            lorebay_core::not_me_request(w, web, lorebay_core::PersonRequestTarget::Id(&id), input)
                .await
        })
        .await
        .unwrap();
    freeze_health_hold(f, &id).await;
    spend_now(state, clock, &f.agent, 0.0).await;
    assert_rule(state, &f.person, ("G-1", "R-2 waiting"), false).await;
    expire_health_hold(f, &id).await;
    clock.advance(3601);
    if file_first {
        let file = register(state, &f.streams, &f.agent, task).await;
        complete_registered_file(state, &f.streams, &f.agent, &file).await;
        wait_for_events(&f.database, 1, |e| e.kind == "request.decision_voided")
            .await
            .unwrap();
    }
    tick(state).await;
    assert_rule(state, &f.person, ("G-1", "R-2 waiting"), true).await;
}

async fn failure_plan(f: &Fixture, state: &LibraryState, attempts: usize) {
    let items = (1..=attempts)
        .map(|i| lorebay_core::NewPlanItem {
            title: Some(format!("Release attempt {i}")),
            brief: Some("Try the rollout".into()),
            serves: vec!["C-1".into()],
            ..Default::default()
        })
        .collect();
    let input = lorebay_core::NewPlanRevision {
        base: 0,
        reason: "Try release routes".into(),
        items,
        ..Default::default()
    };
    state
        .run_write(async |w| {
            lorebay_core::revise_plan(w, &f.agent, super::pursuit::at("G-1"), input).await
        })
        .await
        .unwrap();
}

pub(super) async fn fail_health_task(
    f: &Fixture,
    state: &LibraryState,
    key: &str,
    spend: Option<lorebay_core::SpendInput>,
) {
    let input = lorebay_core::TaskFinishInput::builder()
        .ending(lorebay_core::TaskEnding::Failed(
            lorebay_core::TaskFailureInput::builder()
                .reason(lorebay_core::TaskReason::try_from("Route unavailable".to_owned()).unwrap())
                .build(),
        ))
        .spend(spend)
        .build();
    let target = lorebay_core::TaskTarget {
        path_space: Some(SPACE),
        task_id: key,
    };
    state
        .run_write(async |w| lorebay_core::finish_task(w, &f.agent, target, input).await)
        .await
        .unwrap();
    let task = lorebay_core::read_task(state, &f.person, SPACE, key, None)
        .await
        .unwrap()
        .task;
    assert_eq!(task.state, lorebay_core::TaskState::Failed, "{key}");
}

#[tokio::test]
async fn goal_health_counts_failed_tasks_across_revisions_and_refreshes_once() {
    for lapse in [false, true] {
        databases(async |f| {
            let (state, clock) = failure_setup(f).await;
            assert_rule(&state, &f.person, ("G-1", "tasks in a row failed"), false).await;
            if lapse {
                clock.advance(2 * DAY + 1);
                state
                    .run_write(async |w| lorebay_core::change_lapsed_claims(w, None).await)
                    .await
                    .unwrap();
                let task = lorebay_core::read_task(&state, &f.person, SPACE, "T-3", None)
                    .await
                    .unwrap()
                    .task;
                assert_eq!(task.state, lorebay_core::TaskState::Failed, "{task:?}");
            } else {
                clock.advance(3600);
                tick(&state).await;
                assert_rule(&state, &f.person, ("G-1", "written nothing"), true).await;
                let input = lorebay_core::SpendInput::builder()
                    .amount(Some(1.0))
                    .unit(Some("USD".into()))
                    .basis(Some("metered".into()))
                    .as_of(Some("2026-12-03T00:00:00Z".into()))
                    .build();
                fail_health_task(f, &state, "T-3", Some(input)).await;
            }
            let goal = current(&state, &f.person, "G-1").await;
            assert_eq!(
                goal.health.health,
                Some(lorebay_core::GoalHealthValue::AtRisk)
            );
            assert!(has_reason(&goal, "3 tasks in a row failed on C-1"));
            assert_failure_events(f, lapse).await;
        })
        .await;
    }
}

#[tokio::test]
async fn goal_health_clears_failure_streak_when_check_is_removed() {
    databases(async |f| {
        let (state, _) = failure_setup(f).await;
        fail_health_task(f, &state, "T-3", None).await;
        assert_rule(
            &state,
            &f.person,
            ("G-1", "3 tasks in a row failed on C-1"),
            true,
        )
        .await;
        let changes = lorebay_core::GoalChanges {
            version: 1,
            remove: vec!["C-1".into()],
            checks: vec![lorebay_core::GoalCheckChange {
                wording: Some("The replacement release is usable".into()),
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
        let goal = current(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.health,
            Some(lorebay_core::GoalHealthValue::OnTrack)
        );
        assert!(!has_reason(&goal, "tasks in a row failed"));
    })
    .await;
}

#[tokio::test]
async fn goal_health_keeps_serving_checks_on_original_goal_after_task_moves() {
    databases(async |f| {
        let (state, clock) = rules_goal(f, "2026-12-31", "daily").await;
        let mut second = input();
        second.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, second).await)
            .await
            .unwrap();
        clock.advance(36 * 3600);
        tick(&state).await;
        failure_plan(f, &state, 3).await;
        super::tasks::start(&state, &f.agent, SPACE, "Unassociated work", Some("G-1")).await;
        for key in ["T-1", "T-2", "T-3", "T-4"] {
            let task = lorebay_core::TaskTarget {
                path_space: Some(SPACE),
                task_id: key,
            };
            if key != "T-4" {
                state
                    .run_write(async |w| lorebay_core::claim_task(w, &f.agent, task).await)
                    .await
                    .unwrap();
            }
            let changes = lorebay_core::TaskChanges::builder()
                .goal(lorebay_core::TaskGoalChange::Under("G-2".into()))
                .build();
            state
                .run_write(async |w| lorebay_core::change_task(w, &f.person, task, changes).await)
                .await
                .unwrap();
            if key != "T-4" {
                fail_health_task(f, &state, key, None).await;
            }
            assert_rule(&state, &f.person, ("G-2", "tasks in a row failed"), false).await;
        }
    })
    .await;
}

async fn assert_failure_events(f: &Fixture, lapse: bool) {
    let completed = if lapse {
        "task.finished"
    } else {
        "spend_report.added"
    };
    let events = wait_for_events(&f.database, 1, |e| {
        e.kind == completed && (e.operation == "ChangeLapsedClaims" || !lapse)
    })
    .await
    .unwrap();
    let operation = if lapse {
        "ChangeLapsedClaims"
    } else {
        "FinishTask"
    };
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == "goal.health_changed" && e.operation == operation)
            .count(),
        usize::from(lapse)
    );
}

#[tokio::test]
async fn goal_health_answer_waits_for_goal_change_on_postgres() {
    with_postgres(async |f| {
        let (state, _) = rules_goal(f, "2026-12-31", "daily").await;
        let (_, question) = question_on_goal(f, &state).await;
        let held = Pause::default();
        let changing = f.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let person = f.person.clone();
        let change = tokio::spawn(async move {
            changing
                .run_write(async |w| {
                    lorebay_core::change_goal(w, &person, SPACE, "G-1", title_change(1)).await
                })
                .await
        });
        held.reached().await;
        let (answering, mut pid) = f.state_reporting_pid();
        let person = f.person.clone();
        let id = question.request.details.id;
        let answer = tokio::spawn(async move {
            answer_health_question(&answering, &person, &id, json!({"text":"Use East"})).await
        });
        f.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        change.await.unwrap().unwrap();
        answer.await.unwrap();
    })
    .await;
}

async fn overdue_health_question(
    f: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
) -> (lorebay_core::CreatedTask, String, String) {
    let task =
        super::tasks::start(state, &f.agent, SPACE, "Decide release route", Some("G-1")).await;
    let question = super::tasks::ask(
        state,
        (&f.agent, &f.person),
        &task,
        ("Which route?", Some(json!([{"label":"East"}])), false),
    )
    .await;
    let id = question.request.details.id;
    let words = serde_json::to_value(question.request.details.words).unwrap();
    let option = words["options"][0]["id"].as_str().unwrap().to_owned();
    clock.advance(4 * 3600);
    tick(state).await;
    assert_rule(state, &f.person, ("G-1", "R-1 waiting"), false).await;
    clock.advance(1);
    tick(state).await;
    assert!(
        current(state, &f.person, "G-1")
            .await
            .health
            .reason
            .starts_with("R-1 waiting")
    );
    (task, id, option)
}

async fn freeze_health_hold(f: &Fixture, id: &str) {
    use sea_orm::{
        ConnectionTrait,
        sea_query::{Alias, Expr, ExprTrait, Query},
    };
    f.database
        .execute(
            &Query::update()
                .table(Alias::new("space_request_hold"))
                .value(
                    Alias::new("deadline_at"),
                    chrono::Utc::now() + chrono::Duration::hours(1),
                )
                .and_where(Expr::col(Alias::new("request_id")).eq(uid(id)))
                .and_where(Expr::col(Alias::new("state")).eq("held"))
                .to_owned(),
        )
        .await
        .unwrap();
}

pub(super) async fn failure_setup(f: &Fixture) -> (LibraryState, Arc<StepClock>) {
    f.space().await;
    let clock = clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(lorebay_core::TaskSettings {
            claim_lease: Duration::from_secs(DAY),
            goal_silent_after: Duration::from_secs(3600),
            ..Default::default()
        }),
        ..Gates::default()
    });
    set_rules_goal(f, &state, "2026-12-31", "daily").await;
    clock.advance(36 * 3600);
    failure_plan(f, &state, 2).await;
    for key in ["T-1", "T-2"] {
        let target = lorebay_core::TaskTarget {
            path_space: Some(SPACE),
            task_id: key,
        };
        state
            .run_write(async |w| lorebay_core::claim_task(w, &f.agent, target).await)
            .await
            .unwrap();
        fail_health_task(f, &state, key, None).await;
    }
    super::tasks::start(
        &state,
        &f.agent,
        SPACE,
        "Final release attempt",
        Some("G-1"),
    )
    .await;
    let input = lorebay_core::NewPlanRevision {
        base: 1,
        reason: "Retry the remaining route".into(),
        items: vec![lorebay_core::NewPlanItem {
            task: Some("T-3".into()),
            brief: Some("Try the remaining route".into()),
            serves: vec!["C-1".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    state
        .run_write(async |w| {
            lorebay_core::revise_plan(w, &f.agent, super::pursuit::at("G-1"), input).await
        })
        .await
        .unwrap();
    (state, clock)
}

async fn assert_rule(
    state: &LibraryState,
    caller: &Caller,
    (goal, reason): (&str, &str),
    expected: bool,
) {
    assert_eq!(
        has_reason(&current(state, caller, goal).await, reason),
        expected,
        "{goal}: {reason}"
    );
}
