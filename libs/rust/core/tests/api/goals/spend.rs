use crate::helpers::target;
use lorebay_core::{NewCheckpoint, add_checkpoint};
use std::sync::Arc;
use std::time::Duration;

use lorebay_core::{
    AgentFileError, AgentSpend, Caller, GoalError, GoalHealthValue, GoalOutlineInput, GoalQuery,
    LibraryState, NamedSpace, NewGoalBudget, PageOptions, RecordedSpendReport, SpaceRole,
    SpendInput, add_spend_report, get_goal_outline, list_goals, read_agent_spend, read_pursuit,
    set_goal,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind};

use serde_json::json;

use super::pursuit::{at, clocked, pursue, read};
use super::tasks::{ask, start};
use super::{databases, input, member};
use crate::declined_duplicates::RefuseReadTarget;
use crate::helpers::{Fixture, Gates, Records, SPACE, mk_space, page};
use crate::pins::{mark_content, space_id};

const SHARE_BASIS: &str = "subscription_share";

pub(super) fn report(amount: f64, unit: &str) -> SpendInput {
    SpendInput::builder()
        .amount(Some(amount))
        .unit(Some(unit.to_owned()))
        .basis(Some("estimated".to_owned()))
        .as_of(Some("2026-12-01T12:00:00Z".to_owned()))
        .build()
}

async fn setup(f: &Fixture, budget: f64) -> LibraryState {
    f.space().await;
    let (state, _) = clocked(f);
    let mut goal = input();
    goal.budget = Some(NewGoalBudget {
        amount: budget,
        unit: "USD".into(),
        words: None,
    });
    state
        .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    state
}

async fn send(
    state: &LibraryState,
    caller: &Caller,
    input: SpendInput,
) -> Result<RecordedSpendReport, GoalError> {
    state
        .run_write(async |w| add_spend_report(w, caller, at("G-1"), input).await)
        .await
}

async fn report_at(
    state: &LibraryState,
    agent: &Caller,
    goal: &str,
    (amount, unit, basis, time): (f64, &str, &str, &str),
) {
    let mut spend = report(amount, unit);
    spend.basis = Some(basis.into());
    spend.as_of = Some(time.into());
    state
        .run_write(async |w| add_spend_report(w, agent, at(goal), spend).await)
        .await
        .unwrap();
}

async fn spend_figure(state: &LibraryState, person: &Caller) -> AgentSpend {
    read_agent_spend(
        state,
        person,
        NamedSpace {
            slug_or_id: Some(SPACE),
            id: None,
        },
        (Some("America/New_York"), page()),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn agent_spend_rounds_a_day_from_its_first_baseline_and_final_report() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        for (amount, time) in [
            (100.0, "2026-12-01T10:00:00Z"),
            (1.0000005, "2026-12-01T11:00:00Z"),
        ] {
            report_at(&state, &f.agent, "G-1", (amount, "USD", "metered", time)).await;
        }
        let figure = spend_figure(&state, &f.person).await;
        let item = &figure.page.items[0];
        assert_eq!(item.points[13].amount, 1.000001);
        assert_eq!(item.total.amount, 1.000001);
        assert!(item.intervals.is_empty());
    })
    .await;
}

#[tokio::test]
async fn agent_spend_preserves_a_small_correction_when_goal_amounts_cancel() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        let first = read(&state, &f.person, "G-1").await;
        let second = state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        let (decreasing, increasing) = if first.id < second.id {
            ("G-1", "G-2")
        } else {
            ("G-2", "G-1")
        };
        for (key, amounts) in [
            (decreasing, [100.0, 100.0, 0.0, 1.0000005]),
            (increasing, [0.0, 0.0, 0.0, 100.0]),
        ] {
            pursue(&state, &f.agent, key).await.unwrap();
            for (amount, time) in amounts.into_iter().zip([
                "2026-11-30T11:00:00Z",
                "2026-12-01T09:00:00Z",
                "2026-12-01T10:00:00Z",
                "2026-12-01T11:00:00Z",
            ]) {
                report_at(&state, &f.agent, key, (amount, "USD", "metered", time)).await;
            }
        }
        let figure = spend_figure(&state, &f.person).await;
        let item = &figure.page.items[0];
        assert_eq!(item.points[13].amount, 1.000001);
        assert!(item.intervals.is_empty());
    })
    .await;
}

#[tokio::test]
async fn agent_spend_preserves_large_whole_amounts() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        let bytes = 1_000_000_000_001.0;
        report_at(
            &state,
            &f.agent,
            "G-1",
            (bytes, "bytes", "metered", "2026-12-01T11:00:00Z"),
        )
        .await;
        let figure = spend_figure(&state, &f.person).await;
        let item = &figure.page.items[0];
        assert_eq!(item.points[13].amount, bytes);
        assert_eq!(item.total.amount, bytes);
    })
    .await;
}

#[tokio::test]
async fn agent_spend_refuses_unrepresentable_sums() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        for key in ["G-1", "G-2"] {
            pursue(&state, &f.agent, key).await.unwrap();
            report_at(
                &state,
                &f.agent,
                key,
                (1e308, "bytes", "metered", "2026-12-01T11:00:00Z"),
            )
            .await;
        }
        let result = read_agent_spend(
            &state,
            &f.person,
            NamedSpace {
                slug_or_id: Some(SPACE),
                id: None,
            },
            (None, page()),
        )
        .await;
        assert!(matches!(result, Err(AgentFileError::Internal(_))));
    })
    .await;
}

#[tokio::test]
async fn agent_spend_counts_a_same_time_correction_on_the_report_day() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        for (amount, time) in [
            (0.0, "2026-11-29T09:00:00Z"),
            (100.0, "2026-12-01T09:00:00Z"),
            (120.0, "2026-12-01T09:00:00Z"),
        ] {
            clock.advance(1);
            report_at(&state, &f.agent, "G-1", (amount, "USD", "metered", time)).await;
        }
        let figure = spend_figure(&state, &f.person).await;
        let item = &figure.page.items[0];
        assert_eq!(item.intervals.len(), 1);
        assert_eq!(item.intervals[0].amount, 100.0);
        assert_eq!(item.points[13].amount, 20.0);
        assert_eq!(item.latest.amount, 120.0);
    })
    .await;
}

#[tokio::test]
async fn agent_spend_assigns_signed_deltas_to_days_and_keeps_unsplit_intervals() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        for (amount, time) in [
            (10.0, "2026-11-17T23:00:00Z"),
            (16.0, "2026-11-18T06:00:00Z"),
            (13.0, "2026-11-18T07:00:00Z"),
        ] {
            report_at(&state, &f.agent, "G-1", (amount, "USD", SHARE_BASIS, time)).await;
        }
        let figure = spend_figure(&state, &f.person).await;
        let item = &figure.page.items[0];
        assert_eq!(item.points.len(), 14);
        assert_eq!(
            item.points[0].start.wire_value(),
            "2026-11-18T05:00:00.000Z"
        );
        assert_eq!(item.points[0].amount, -3.0);
        assert!(item.points[0].incomplete);
        assert!(!item.points[1].incomplete);
        assert!(item.points[13].incomplete);
        assert_eq!(item.intervals.len(), 1);
        assert_eq!(item.intervals[0].amount, 6.0);
        assert_eq!(
            item.intervals[0].from.wire_value(),
            "2026-11-17T23:00:00.000Z"
        );
        assert!(!item.reporting);
        let longer_window = f.state_with(Gates {
            clock: Some(super::health::clock()),
            task_timers: Some(lorebay_core::TaskSettings {
                goal_spend_fresh_for: Duration::from_secs(30 * 86_400),
                ..Default::default()
            }),
            ..Gates::default()
        });
        assert!(spend_figure(&longer_window, &f.person).await.page.items[0].reporting);
    })
    .await;
}

#[tokio::test]
async fn agent_spend_totals_latest_reports_on_readable_goals_only() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        let removed = state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        for key in ["G-1", "G-2", "G-3"] {
            pursue(&state, &f.agent, key).await.unwrap();
        }
        for (key, spend) in [
            ("G-1", (13.0, "USD", "metered", "2026-12-01T07:00:00Z")),
            ("G-2", (90.0, "USD", "estimated", "2026-12-01T08:00:00Z")),
            ("G-3", (7.0, "usd", SHARE_BASIS, "2026-11-17T18:00:00Z")),
        ] {
            report_at(&state, &f.agent, key, spend).await;
        }
        let scope = Scope {
            kind: ScopeKind::Record,
            id: removed.id,
        };
        mark_content(f, space_id(f).await, scope, ErasureCause::Deletion).await;

        let figure = spend_figure(&state, &f.person).await;
        let item = &figure.page.items[0];
        assert_eq!(item.total.amount, 20.0);
        assert_eq!(
            item.total.bases,
            ["metered".into(), SHARE_BASIS.into()].into()
        );
        assert_eq!(item.latest.amount, 13.0);
        let newest = read(&state, &f.person, "G-1").await;
        assert_eq!(item.latest.goal.id, newest.id);
        assert_eq!(item.points[13].amount, 13.0);
        assert!(item.intervals.is_empty());
        assert!(item.reporting);
        let denied = f.state_with(Gates {
            clock: Some(super::health::clock()),
            caller_policy: Some(Arc::new(RefuseReadTarget {
                operation: "get_goal",
                target: newest.id.to_string(),
                agent_only: false,
            })),
            ..Gates::default()
        });
        let visible = spend_figure(&denied, &f.person).await;
        let item = &visible.page.items[0];
        assert_eq!(item.total.amount, 7.0);
        assert_ne!(item.latest.goal.id, newest.id);
        assert!(item.points.iter().all(|point| point.amount == 0.0));
        assert!(item.intervals.is_empty());
    })
    .await;
}

#[tokio::test]
async fn agent_spend_pages_by_unit_and_refuses_a_cursor_from_another_reader_or_space() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        for unit in ["USD", "EUR"] {
            send(&state, &f.agent, report(10.0, unit)).await.unwrap();
        }
        let other = mk_space(&state, &f.person, "ops").await;
        let reader = member(f, "reviewer", SpaceRole::Viewer).await;
        let read = async |caller: &Caller, space: &str, cursor| {
            read_agent_spend(
                &state,
                caller,
                NamedSpace {
                    slug_or_id: Some(space),
                    id: None,
                },
                (
                    None,
                    PageOptions {
                        page_size: 1,
                        cursor,
                    },
                ),
            )
            .await
        };
        let first = read(&f.person, SPACE, None).await.unwrap().page;
        assert_eq!(first.items[0].unit, "EUR");
        let cursor = first.next_cursor.unwrap();
        let second = read(&f.person, SPACE, Some(cursor.clone()))
            .await
            .unwrap()
            .page;
        assert_eq!(second.items[0].unit, "USD");
        assert!(second.next_cursor.is_none());
        for (caller, space) in [(&reader, SPACE), (&f.person, other.as_str())] {
            assert!(matches!(
                read(caller, space, Some(cursor.clone())).await,
                Err(AgentFileError::InvalidCursor)
            ));
        }
    })
    .await;
}

#[tokio::test]
async fn unicode_spend_units_match_budgets_and_replace_the_agents_previous_figure() {
    databases(async |f| {
        f.space().await;
        check_unicode_spend(f, "G-1", &["ÖRE"]).await;
        check_unicode_spend(f, "G-2", &["ÖRE", "öre"]).await;
    })
    .await;
}

async fn check_unicode_spend(f: &Fixture, key: &str, units: &[&str]) {
    let records = Records::default();
    let state = f.state_with(Gates {
        clock: Some(super::health::clock()),
        records: Some(records.clone()),
        ..Gates::default()
    });
    let mut terms = input();
    terms.budget = Some(NewGoalBudget {
        amount: 400.0,
        unit: "ÖRE".into(),
        words: None,
    });
    state
        .run_write(async |w| lorebay_core::set_goal(w, &f.person, SPACE, terms).await)
        .await
        .unwrap();
    pursue(&state, &f.agent, key).await.unwrap();
    for (index, unit) in units.iter().enumerate() {
        let passed = index == units.len() - 1;
        let amount = if passed { 410.0 } else { 390.0 };
        let report = state
            .run_write(async |w| add_spend_report(w, &f.agent, at(key), report(amount, unit)).await)
            .await
            .unwrap();
        let goal = read(&state, &f.person, key).await;
        assert_eq!(goal.spend.total.unwrap().amount, amount);
        assert!(goal.spend.other_units.is_empty());
        assert_eq!(goal.spend.figures.len(), 1);
        assert_eq!(goal.spend.figures[0].unit, *unit);
        if passed {
            assert_eq!(goal.health.health, Some(GoalHealthValue::OffTrack));
            assert_eq!(goal.health.reason, "Spend 103% of budget");
        } else {
            assert_ne!(goal.health.health, Some(GoalHealthValue::OffTrack));
        }
        let committed = records.lock().unwrap();
        let event = committed
            .iter()
            .flatten()
            .find(|r| {
                r.event_kind == Some(lorebay_core::SPEND_REPORT_ADDED)
                    && r.metadata["report_id"] == json!(report.id)
            })
            .unwrap();
        assert_eq!(event.metadata["passed_budget"], json!(passed));
    }
}

#[tokio::test]
async fn spend_totals_keep_latest_report_per_agent_and_unit() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        let empty = read(&state, &f.person, "G-1").await;
        assert_eq!(empty.spend.words, "$400 budget · nothing reported");
        pursue(&state, &f.agent, "G-1").await.unwrap();
        send(&state, &f.agent, report(0.0, "usd")).await.unwrap();
        assert_eq!(
            read(&state, &f.person, "G-1").await.spend.words,
            "Spend $0 of $400"
        );
        send(&state, &f.agent, report(210.0, "usd")).await.unwrap();
        send(&state, &f.agent, report(310.0, "USD")).await.unwrap();
        let mut older = report(900.0, "usd");
        older.as_of = Some("2026-01-01T00:00:00Z".into());
        send(&state, &f.agent, older).await.unwrap();
        send(&state, &f.agent, report(7.0, "EUR")).await.unwrap();
        let other = f.agent_named(&f.person, "Reviewer").await;
        start(&state, &other, SPACE, "Check launch", Some("G-1")).await;
        send(&state, &other, report(90.0, "usd")).await.unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.spend.total.unwrap().amount, 400.0);
        assert_eq!(
            (goal.spend.other_units[0].amount, goal.spend.figures.len()),
            (7.0, 3)
        );
        assert!(
            goal.spend
                .figures
                .iter()
                .all(|figure| figure.words.contains("estimated"))
        );
        assert_ne!(goal.health.health, Some(GoalHealthValue::OffTrack));
        let listed = list_goals(&state, &f.person, SPACE, GoalQuery::default(), page())
            .await
            .unwrap();
        assert_eq!(listed.items[0].spend.words, "Spend $400 of $400");
    })
    .await;
}

#[tokio::test]
async fn spend_requires_work_and_accepts_a_waiting_holder() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        for caller in [&f.person, &f.agent] {
            let error = send(&state, caller, report(1.0, "usd")).await.unwrap_err();
            assert_eq!(error.problem().unwrap().code.code, "goal.not_joined");
        }
        let waiting = start(&state, &f.agent, SPACE, "Waiting work", Some("G-1")).await;
        ask(
            &state,
            (&f.agent, &f.person),
            &waiting,
            ("Which date?", None, true),
        )
        .await;
        send(&state, &f.agent, report(12.0, "usd")).await.unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.spend.total.unwrap().amount, 12.0);
        assert!(goal.pursuer.is_none());
    })
    .await;
}

#[tokio::test]
async fn spend_bounds_give_the_prompt_only_to_the_sponsor() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        start(&state, &f.agent, SPACE, "Draft launch", Some("G-1")).await;
        let other = member(f, "sam", lorebay_core::SpaceRole::Contributor).await;
        let quill = f.agent_named(&other, "Quill").await;
        start(&state, &quill, SPACE, "Check launch", Some("G-1")).await;
        send(&state, &quill, report(10.0, "usd")).await.unwrap();
        let own = read(&state, &f.person, "G-1").await.spend;
        assert_eq!(own.figures[0].by.name, "Quill");
        let own = own.bounds.unwrap();
        assert_eq!(own.words, "Each agent's own tool enforces its limits.");
        assert_eq!(own.stop_prompt.as_deref(), Some("Finish T-1, then stop."));
        for caller in [&other, &f.agent, &quill] {
            let goal = read(&state, caller, "G-1").await;
            let spend = goal.spend;
            let bounds = spend.bounds.unwrap();
            assert!(bounds.stop_prompt.is_none());
            assert!(bounds.stop_route.contains("stops"));
            if caller.person_id() == f.agent.person_id() && caller.is_agent() {
                assert_eq!(spend.figures[0].by.name, "sam's Quill");
            }
            let pursued = read_pursuit(&state, caller, &goal.id.to_string())
                .await
                .unwrap();
            assert_eq!(
                pursued.goal.spend.bounds.unwrap().stop_route,
                bounds.stop_route
            );
            let outline = get_goal_outline(
                &state,
                caller,
                at("G-1"),
                GoalOutlineInput::builder().build(),
            )
            .await
            .unwrap();
            assert_eq!(
                outline
                    .header
                    .unwrap()
                    .goal
                    .goal
                    .spend
                    .bounds
                    .unwrap()
                    .stop_route,
                bounds.stop_route
            );
        }
    })
    .await;
}

#[tokio::test]
async fn checkpoint_spend_updates_goal_total_before_task_finishes() {
    databases(async |f| {
        let state = setup(f, 400.0).await;
        let task = start(&state, &f.agent, SPACE, "Draft launch", Some("G-1")).await;
        let checkpoint = NewCheckpoint {
            used: Vec::new(),
            headline: "Draft ready".to_owned().try_into().unwrap(),
            body: None,
            steps: None,
            result: None,
            spend: Some(report(12.0, "usd")),
        };

        state
            .run_write(async |w| add_checkpoint(w, &f.agent, target(&task), checkpoint).await)
            .await
            .unwrap();

        assert_eq!(
            read(&state, &f.person, "G-1")
                .await
                .spend
                .total
                .unwrap()
                .amount,
            12.0
        );
    })
    .await;
}
