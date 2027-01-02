use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::DateTime;
use lorebay_core::{
    Caller, GoalAcknowledgement, GoalAnswer, GoalBlock, GoalChanges, GoalCheckChange, GoalConfirm,
    GoalError, GoalHealthValue, GoalHistoryInput, GoalOutline, GoalOutlineContent,
    GoalOutlineInput, GoalOutlineObject, GoalOutlineTextInput, GoalQuery, GoalStandingInput,
    LibraryState, NewFinding, NewGoalBudget, NewPlanItem, NewPlanRevision, PageArgument,
    PersonRequestTarget, SpendInput, TaskEnding, TaskFailureInput, TaskFinishInput, TaskReason,
    TaskSettings, TaskTarget, ack_goal, add_finding, add_spend_report, answer_goal, block_goal,
    change_goal, claim_task, confirm_goal, finish_task, get_goal, get_goal_history,
    get_goal_outline, list_goals, make_goal_standing, read_goal_outline_text, revise_plan,
    set_goal, withdraw_person_request,
};
use lorebay_http::ApiTime;
use serde_json::json;
use uuid::Uuid;

use super::findings::{fail, pass};
use super::health::tick;
use super::pursuit::{at, clocked, drop_key, pursue, read, release};
use super::rounds::{round_input, send_round};
use super::updates::{Zone, report, send};
use super::{databases, input};
use crate::helpers::{Fixture, Gates, SPACE, page, target, wait_for_events};
use crate::request_reads::RequestReadExt;
use crate::task_claims::StepClock;

const DAY: u64 = 24 * 3600;
const FIRST_DUE: u64 = 36 * 3600 + 1;

enum Figure {
    Split(f64),
    Unsplit(f64),
}

async fn setup(f: &Fixture) -> (LibraryState, Arc<StepClock>) {
    f.space().await;
    let (state, clock) = clocked(f);
    let mut goal = input();
    goal.due.clear();
    goal.period = Some("day".into());
    goal.budget = Some(NewGoalBudget {
        amount: 100.0,
        unit: "usd".into(),
        words: None,
    });
    state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    (state, clock)
}

async fn finding(state: &LibraryState, caller: &Caller, input: NewFinding) {
    state
        .run_write(async |w| add_finding(w, caller, at("G-1"), "C-1", input).await)
        .await
        .unwrap();
}

async fn convert(state: &LibraryState, caller: &Caller) -> Result<lorebay_core::Goal, GoalError> {
    state
        .run_write(async |w| {
            make_goal_standing(
                w,
                caller,
                SPACE,
                "G-1",
                GoalStandingInput {
                    period: "day".into(),
                    budget: None,
                },
            )
            .await
        })
        .await
}

#[tokio::test]
async fn standing_periods_hold_fail_and_record_unpursued_periods_without_missing_updates() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        finding(&state, &f.person, pass()).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        assert_eq!(
            read(&state, &f.person, "G-1").await.terms.checks[0].state,
            "not_checked"
        );
        tick(&state).await;
        let first = read(&state, &f.person, "G-1").await.standing.unwrap();
        assert_eq!(first.periods[0].result, "held");
        assert_eq!((first.held_count, first.settled_count), (1, 1));
        finding(&state, &f.person, fail()).await;
        send(&state, &f.agent, report(GoalHealthValue::OffTrack))
            .await
            .unwrap();
        clock.advance(DAY);
        tick(&state).await;
        let second = read(&state, &f.person, "G-1").await.standing.unwrap();
        assert_eq!(second.periods[0].result, "failed");
        assert_eq!((second.held_count, second.settled_count), (1, 2));
        release(&state, &f.agent, "G-1", "Hand back this period")
            .await
            .unwrap();
        clock.advance(DAY);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        let periods = goal.standing.unwrap();
        assert_eq!(periods.periods[0].result, "update_missing");
        assert_eq!(periods.held, "Held 1 of 3");
        assert_eq!((periods.held_count, periods.settled_count), (1, 3));
        assert_ne!(goal.health.health, Some(GoalHealthValue::UpdateMissing));
        let refused = state
            .run_write(async |w| {
                confirm_goal(w, &f.person, at("G-1"), GoalConfirm::default()).await
            })
            .await;
        assert!(matches!(refused, Err(GoalError::StateInvalid(_))));
        assert_over_eight_periods(&state, &f.person, &clock).await;
    })
    .await;
}

async fn assert_over_eight_periods(state: &LibraryState, person: &Caller, clock: &StepClock) {
    for _ in 0..6 {
        clock.advance(DAY);
        tick(state).await;
    }
    let goal = read(state, person, "G-1").await;
    let standing = goal.standing.unwrap();
    assert_eq!(standing.periods.len(), 8);
    assert_eq!(standing.held, "Held 1 of 9");
    assert_eq!((standing.held_count, standing.settled_count), (1, 9));
    let history = get_goal_history(state, person, at("G-1"), GoalHistoryInput::default())
        .await
        .unwrap();
    let results: Vec<_> = history
        .items
        .iter()
        .map(|item| (item.heading.number, item.heading.period_result.as_deref()))
        .collect();
    assert_eq!(results[0], (10, None));
    assert_eq!(results[1], (9, Some("skipped")));
    assert_eq!(results[7], (3, Some("skipped")));
    assert_eq!(results[8], (2, Some("failed")));
    assert_eq!(results[9], (1, Some("held")));
    let text = read_goal_outline_text(state, person, at("G-1"), GoalOutlineTextInput::default())
        .await
        .unwrap();
    assert_eq!(text.chapters[0].period_result.as_deref(), Some("held"));
    assert_eq!(text.chapters[2].period_result.as_deref(), Some("skipped"));
    assert_eq!(text.chapters[9].period_result, None);
    assert!(
        text.chapters[0]
            .spend_amounts
            .as_ref()
            .is_some_and(Vec::is_empty)
    );
    assert_eq!(text.chapters[0].over_budget, None);
}

#[tokio::test]
async fn standing_period_in_grace_ignores_next_periods_pass() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE);
        finding(&state, &f.person, pass()).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.standing.unwrap().periods[0].result, "failed");
        assert_eq!(goal.terms.checks[0].state, "passed");
        let history = get_goal_history(&state, &f.person, at("G-1"), GoalHistoryInput::default())
            .await
            .unwrap();
        assert_eq!(history.items[0].heading.period_result, None);
        let ended = &history.items[1];
        assert_eq!(ended.heading.period_result.as_deref(), Some("failed"));
        assert_eq!(ended.heading.ended_at, Some(ended.heading.due_at));
        assert!(ended.events.iter().any(|e| e.kind == "update"));
        assert!(ended.events.iter().any(|e| e.kind == "period_ended"));
        let outline = get_goal_outline(
            &state,
            &f.person,
            at("G-1"),
            GoalOutlineInput::builder().build(),
        )
        .await
        .unwrap();
        assert_eq!(
            outline.chapters[0].heading.period_result.as_deref(),
            Some("failed")
        );
        assert_eq!(outline.chapters[1].heading.period_result, None);
    })
    .await;
}

#[tokio::test]
async fn standing_closed_chapter_checks_ignore_earlier_period_findings() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        finding(&state, &f.person, pass()).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        tick(&state).await;
        let current = read(&state, &f.person, "G-1").await;
        let expected_states: Vec<&str> = current
            .terms
            .checks
            .iter()
            .map(|check| check.state.as_str())
            .collect();
        assert_eq!(expected_states, vec!["not_checked"]);
        let listed = list_goals(&state, &f.person, SPACE, GoalQuery::default(), page())
            .await
            .unwrap();
        let summary = serde_json::to_value(&listed.items[0]).unwrap();
        assert_eq!(summary["deadline"], serde_json::Value::Null);
        assert_eq!(summary["check_states"], serde_json::json!(expected_states));
        clock.advance(DAY);
        let outline = get_goal_outline(
            &state,
            &f.person,
            at("G-1"),
            GoalOutlineInput::builder().build(),
        )
        .await
        .unwrap();
        let first = outline
            .chapters
            .iter()
            .find(|c| c.heading.number == 1)
            .unwrap();
        assert_eq!(first.checks[0].state, "passed");
        assert_eq!(first.heading.period_result.as_deref(), Some("held"));
        let second = outline
            .chapters
            .iter()
            .find(|c| c.heading.number == 2)
            .unwrap();
        assert_eq!(second.heading.state, "closed");
        assert_eq!(second.heading.period_result, None);
        assert_eq!(second.checks[0].state, "not_checked");
        assert!(second.checks[0].findings.is_empty());
    })
    .await;
}

#[tokio::test]
async fn make_goal_standing_resets_checks_without_rewording_and_stales_achievement() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        let mut finite = input();
        finite.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, finite).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        finding(&state, &f.person, pass()).await;
        let mut finite_report = report(GoalHealthValue::OnTrack);
        finite_report.spend = Some(super::spend::report(12.0, "usd"));
        send(&state, &f.agent, finite_report).await.unwrap();
        let waiting = read(&state, &f.person, "G-1").await.waiting;
        assert!(!waiting.is_empty());
        let outsider = super::member(f, "other", lorebay_core::SpaceRole::Contributor).await;
        assert!(convert(&state, &outsider).await.is_err());
        let converted = convert(&state, &f.person).await.unwrap();
        assert_eq!(converted.terms.checks[0].state, "not_checked");
        assert!(converted.waiting.is_empty());
        assert_eq!(converted.terms.checks[0].wording_version, 1);
        finding(&state, &f.person, pass()).await;
        assert_eq!(
            read(&state, &f.person, "G-1").await.terms.checks[0].state,
            "passed"
        );
        let update = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(update.period, 1);
        clock.advance(FIRST_DUE);
        tick(&state).await;
        assert_converted_chapter_results(&state, &f.person).await;
        assert!(matches!(
            convert(&state, &f.person).await,
            Err(GoalError::StateInvalid(_))
        ));
    })
    .await;
}

async fn assert_converted_chapter_results(state: &LibraryState, person: &Caller) {
    let history = get_goal_history(state, person, at("G-1"), GoalHistoryInput::default())
        .await
        .unwrap();
    let finite = history
        .items
        .iter()
        .find(|c| c.heading.number == 1)
        .unwrap();
    assert_eq!(finite.heading.spend[0].amount, 12.0);
    assert_eq!(finite.heading.period_result, None);
    assert_eq!(finite.heading.over_budget, None);
    assert!(finite.events.iter().all(|e| e.kind != "period_ended"));
    let standing_ch = history
        .items
        .iter()
        .find(|c| c.heading.number == 2)
        .unwrap();
    assert_eq!(standing_ch.heading.period_result.as_deref(), Some("held"));
    let text = read_goal_outline_text(state, person, at("G-1"), GoalOutlineTextInput::default())
        .await
        .unwrap();
    assert_eq!(text.chapters[0].period_result, None);
    assert!(text.chapters[0].spend_amounts.is_none());
    assert_eq!(text.chapters[0].over_budget, None);
    assert_eq!(text.chapters[1].period_result.as_deref(), Some("held"));
    assert!(
        text.chapters[1]
            .spend_amounts
            .as_ref()
            .is_some_and(Vec::is_empty)
    );
}

async fn spend(state: &LibraryState, caller: &Caller, period: i64, figure: Figure) {
    spend_unit(state, caller, period, "usd", figure).await;
}

async fn spend_unit(
    state: &LibraryState,
    caller: &Caller,
    period: i64,
    unit: &str,
    figure: Figure,
) {
    let (amount, period_amount, unsplit) = match figure {
        Figure::Split(n) => (n, Some(n), None),
        Figure::Unsplit(n) => (n, None, Some(n)),
    };
    let input = SpendInput::builder()
        .amount(Some(amount))
        .unit(Some(unit.to_owned()))
        .basis(Some("estimated".to_owned()))
        .as_of(Some("2026-12-01T12:00:00Z".to_owned()))
        .period(Some(period))
        .period_amount(period_amount)
        .unsplit(unsplit)
        .build();
    state
        .run_write(async |w| add_spend_report(w, caller, at("G-1"), input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn standing_spend_is_scoped_and_late_reports_change_only_their_period() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(DAY / 2);
        spend(&state, &f.agent, 1, Figure::Split(20.0)).await;
        let p1_standing = read(&state, &f.person, "G-1").await.standing.unwrap();
        assert_eq!(
            p1_standing.burn_rate.as_deref(),
            Some("spend 60% of this day's pace")
        );
        assert_eq!(p1_standing.burn_rate_percent, Some(60));
        clock.advance(FIRST_DUE - DAY / 2);
        tick(&state).await;
        let p2_start = read(&state, &f.person, "G-1").await;
        assert!(p2_start.spend.total.is_none());
        assert_eq!(p2_start.standing.unwrap().burn_rate_percent, None);
        spend(&state, &f.agent, 2, Figure::Split(120.0)).await;
        clock.advance(1);
        spend(&state, &f.agent, 1, Figure::Split(40.0)).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.spend.total.unwrap().amount, 120.0);
        assert_eq!(goal.health.health, Some(GoalHealthValue::OffTrack));
        clock.advance(DAY);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert!(goal.spend.total.is_none());
        assert_ne!(goal.health.health, Some(GoalHealthValue::OffTrack));
        let periods = goal.standing.unwrap().periods;
        let first = periods.iter().find(|p| p.number == 1).unwrap();
        assert_eq!(first.spend, "$40");
        assert_eq!(first.spend_amounts[0].amount, 40.0);
        assert_eq!(first.over_budget, Some(false));
        spend(&state, &f.agent, 3, Figure::Unsplit(15.0)).await;
        clock.advance(DAY);
        tick(&state).await;
        assert_historical_and_unit_spend(&state, f, &clock).await;
    })
    .await;
}

async fn assert_historical_and_unit_spend(state: &LibraryState, f: &Fixture, clock: &StepClock) {
    let other = f.agent_named(&f.person, "Reviewer").await;
    super::tasks::start(state, &other, SPACE, "Check launch", Some("G-1")).await;
    spend_unit(state, &f.agent, 4, "USD", Figure::Split(66.666667)).await;
    spend_unit(state, &other, 4, "usd", Figure::Split(33.333333)).await;
    clock.advance(DAY);
    tick(state).await;
    let version = read(state, &f.person, "G-1").await.terms.version;
    state
        .run_write(async |w| {
            change_goal(
                w,
                &f.person,
                SPACE,
                "G-1",
                GoalChanges {
                    version,
                    budget: Some(Some(NewGoalBudget {
                        amount: 30.0,
                        unit: "usd".into(),
                        words: None,
                    })),
                    ..GoalChanges::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    spend(state, &f.agent, 5, Figure::Split(0.0)).await;
    clock.advance(DAY);
    tick(state).await;
    spend_unit(state, &f.agent, 6, "tokens", Figure::Split(50.0)).await;
    clock.advance(2 * DAY);
    tick(state).await;
    assert_spend_periods_and_chapters(state, &f.person).await;
}

async fn assert_spend_periods_and_chapters(state: &LibraryState, person: &Caller) {
    let standing = read(state, person, "G-1").await.standing.unwrap();
    let by_num: BTreeMap<_, _> = standing.periods.iter().map(|p| (p.number, p)).collect();
    assert_eq!(by_num[&1].over_budget, Some(false));
    assert!(by_num[&2].spend.contains("$120"));
    assert!(by_num[&2].spend.contains("between day 2 and day 3"));
    assert_eq!(by_num[&2].over_budget, Some(true));
    assert!(by_num[&3].spend_amounts.is_empty());
    assert_eq!(by_num[&3].over_budget, None);
    assert_eq!(by_num[&4].spend_amounts.len(), 1);
    assert_eq!(by_num[&4].spend_amounts[0].amount, 100.0);
    assert_eq!(by_num[&4].over_budget, Some(false));
    assert_eq!(by_num[&5].spend_amounts.len(), 1);
    assert_eq!(
        (
            by_num[&5].spend_amounts[0].amount,
            by_num[&5].spend_amounts[0].unit.as_str()
        ),
        (0.0, "usd")
    );
    assert_eq!(by_num[&5].over_budget, Some(false));
    assert_eq!(by_num[&6].spend_amounts[0].unit, "tokens");
    assert_eq!(by_num[&6].over_budget, None);
    let outline = get_goal_outline(
        state,
        person,
        at("G-1"),
        GoalOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    let ch1 = outline
        .chapters
        .iter()
        .find(|c| c.heading.number == 1)
        .unwrap();
    assert_eq!(ch1.heading.over_budget, Some(false));
    let ch4 = outline
        .chapters
        .iter()
        .find(|c| c.heading.number == 4)
        .unwrap();
    assert_eq!(ch4.heading.over_budget, Some(false));
    assert_eq!(ch4.heading.spend[0].amount, 100.0);
    let listed = list_goals(state, person, SPACE, GoalQuery::default(), page())
        .await
        .unwrap();
    let summary_periods = &listed.items[0].standing.as_ref().unwrap().periods;
    assert_eq!(
        summary_periods
            .iter()
            .find(|p| p.number == 1)
            .unwrap()
            .over_budget,
        Some(false)
    );
}

#[tokio::test]
async fn standing_outline_resets_since_after_spend_reports() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE);
        tick(&state).await;
        for (index, (period, figure)) in [(2, Figure::Unsplit(25.0)), (1, Figure::Split(10.0))].into_iter().enumerate() {
            let before = get_goal_outline(&state, &f.person, at("G-1"), GoalOutlineInput::builder().build()).await.unwrap();
            let text_whole = read_goal_outline_text(&state, &f.person, at("G-1"), GoalOutlineTextInput::default()).await.unwrap();
            let text_ch1 = read_goal_outline_text(&state, &f.person, at("G-1"), GoalOutlineTextInput::builder().chapter(Some(PageArgument::Json(json!(1)))).build()).await.unwrap();
            spend(&state, &f.agent, period, figure).await;
            wait_for_events(&f.database, index + 1, |e| e.kind == "spend_report.added").await.unwrap();
            let delta = get_goal_outline(&state, &f.person, at("G-1"), GoalOutlineInput::builder()
                .since(Some(PageArgument::Text(before.revision))).build()).await;
            assert!(matches!(&delta, Err(GoalError::Validation { field, .. }) if field == "since"), "{delta:?}");
            assert_text_revision_invalidated(&state, &f.person, &text_whole.revision, &text_ch1.revision).await;
            let full = get_goal_outline(&state, &f.person, at("G-1"), GoalOutlineInput::builder().build()).await.unwrap();
            if index == 0 {
                assert!([1, 2].into_iter().all(|chapter| full.objects.iter().any(|o| o.chapter == chapter && matches!(&o.content,
                    lorebay_core::GoalOutlineContent::Event(e) if e.kind == "spend_unsplit" && e.words.contains("$25")))));
            } else {
                let closed = full.chapters.iter().find(|c| c.heading.number == 1).unwrap();
                assert_eq!(closed.heading.spend[0].amount, 10.0);
                assert_eq!(closed.heading.over_budget, Some(false));
            }
        }
    }).await;
}

async fn assert_text_revision_invalidated(
    state: &LibraryState,
    person: &Caller,
    whole_rev: &str,
    ch1_rev: &str,
) {
    let whole_err = read_goal_outline_text(
        state,
        person,
        at("G-1"),
        GoalOutlineTextInput::builder()
            .part(Some(PageArgument::Json(json!(1))))
            .revision(Some(PageArgument::Text(whole_rev.to_owned())))
            .build(),
    )
    .await;
    assert!(matches!(whole_err, Err(GoalError::Validation { field, .. }) if field == "revision"));
    let ch1_err = read_goal_outline_text(
        state,
        person,
        at("G-1"),
        GoalOutlineTextInput::builder()
            .chapter(Some(PageArgument::Json(json!(1))))
            .revision(Some(PageArgument::Text(ch1_rev.to_owned())))
            .build(),
    )
    .await;
    assert!(matches!(ch1_err, Err(GoalError::Validation { field, .. }) if field == "revision"));
}

fn object_kind_key(content: &GoalOutlineContent) -> String {
    match content {
        GoalOutlineContent::Event(e) => e.kind.clone(),
        GoalOutlineContent::Finding(_) => "finding".into(),
        GoalOutlineContent::Outcome(_) => "outcome".into(),
        GoalOutlineContent::PlanRevision { .. } => "plan_revision".into(),
        GoalOutlineContent::Request(_) => "request".into(),
        GoalOutlineContent::RequestLink(_) => "request_link".into(),
        GoalOutlineContent::Result { .. } => "result".into(),
        GoalOutlineContent::Round(_) => "round".into(),
        GoalOutlineContent::Task(_) => "task".into(),
        GoalOutlineContent::Update { .. } => "update".into(),
    }
}

fn object_map(objects: &[GoalOutlineObject]) -> BTreeMap<(i64, String, Uuid), String> {
    objects
        .iter()
        .map(|o| {
            (
                (o.chapter, object_kind_key(&o.content), o.id),
                format!("{o:?}"),
            )
        })
        .collect()
}

async fn read_outline(state: &LibraryState, caller: &Caller, since: Option<&str>) -> GoalOutline {
    Box::pin(get_goal_outline(
        state,
        caller,
        at("G-1"),
        GoalOutlineInput::builder()
            .since(since.map(|s| PageArgument::Text(s.to_owned())))
            .build(),
    ))
    .await
    .unwrap()
}

fn assert_applied_outline_matches(
    before: &GoalOutline,
    delta: &GoalOutline,
    full: &GoalOutline,
    ended_chapter: i64,
    expected_result: &str,
) {
    assert!(
        !delta
            .chapters
            .iter()
            .any(|c| c.heading.number < ended_chapter),
        "unexpected earlier chapter in delta: {:?}",
        delta.chapters
    );
    assert!(
        !delta.objects.iter().any(|o| o.chapter < ended_chapter),
        "unexpected earlier object in delta: {:?}",
        delta.objects
    );
    assert!(
        delta.objects.iter().any(|o| {
            o.chapter == ended_chapter
                && matches!(
                    &o.content,
                    GoalOutlineContent::Event(e) if e.kind == "period_ended"
                )
        }),
        "missing period_ended in delta: {:?}",
        delta.objects
    );
    let header_periods = &delta
        .header
        .as_ref()
        .unwrap()
        .goal
        .goal
        .standing
        .as_ref()
        .unwrap()
        .periods;
    assert_eq!(header_periods[0].result, expected_result);
    assert_eq!(format!("{:?}", delta.header), format!("{:?}", full.header));

    let mut chapters: BTreeMap<i64, _> = before
        .chapters
        .iter()
        .map(|c| (c.heading.number, c.clone()))
        .collect();
    for ch in &delta.chapters {
        chapters.insert(ch.heading.number, ch.clone());
    }
    let merged_chapters: Vec<_> = chapters.into_values().collect();
    assert_eq!(
        serde_json::to_value(&merged_chapters).unwrap(),
        serde_json::to_value(&full.chapters).unwrap()
    );

    let mut merged_objects = object_map(&before.objects);
    merged_objects.extend(object_map(&delta.objects));
    assert_eq!(merged_objects, object_map(&full.objects));
}

#[tokio::test]
async fn standing_outline_since_keeps_period_end_across_due_and_grace() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        send_round(&state, &f.agent, "G-1", round_input("Period 1 work"))
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();

        send_round(&state, &f.agent, "G-1", round_input("Period 2 work"))
            .await
            .unwrap();
        finding(&state, &f.person, pass()).await;
        wait_for_events(&f.database, 1, |e| e.kind == "finding.added")
            .await
            .unwrap();
        let before_due = read_outline(&state, &f.person, None).await;
        clock.advance(DAY);
        let after_due = read_outline(&state, &f.person, None).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        wait_for_events(&f.database, 2, |e| e.kind == "goal.period_ended")
            .await
            .unwrap();
        let full = read_outline(&state, &f.person, None).await;
        for prior in [&before_due, &after_due] {
            let delta = read_outline(&state, &f.person, Some(&prior.revision)).await;
            assert_applied_outline_matches(prior, &delta, &full, 2, "held");
        }
    })
    .await;
}

#[tokio::test]
async fn standing_outline_since_keeps_tick_settled_period_end_and_resets_with_spend() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        wait_for_events(&f.database, 1, |e| e.kind == "goal_update.added")
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        let after_due_pre_tick = read_outline(&state, &f.person, None).await;
        tick(&state).await;
        wait_for_events(&f.database, 1, |e| e.kind == "goal.period_ended")
            .await
            .unwrap();
        let full = read_outline(&state, &f.person, None).await;
        let delta = read_outline(&state, &f.person, Some(&after_due_pre_tick.revision)).await;
        assert_applied_outline_matches(&after_due_pre_tick, &delta, &full, 1, "failed");

        let before_missed = read_outline(&state, &f.person, None).await;
        clock.advance(2 * DAY);
        tick(&state).await;
        wait_for_events(&f.database, 2, |e| e.kind == "goal.period_ended")
            .await
            .unwrap();
        let full = read_outline(&state, &f.person, None).await;
        let delta = read_outline(&state, &f.person, Some(&before_missed.revision)).await;
        assert_applied_outline_matches(&before_missed, &delta, &full, 2, "update_missing");
        assert_eq!(
            delta
                .chapters
                .iter()
                .find(|c| c.heading.number == 2)
                .unwrap()
                .heading
                .period_result
                .as_deref(),
            Some("update_missing")
        );

        let before_spend = read_outline(&state, &f.person, None).await;
        clock.advance(2 * DAY);
        tick(&state).await;
        spend(&state, &f.agent, 3, Figure::Split(10.0)).await;
        wait_for_events(&f.database, 1, |e| e.kind == "spend_report.added")
            .await
            .unwrap();
        let reset = Box::pin(get_goal_outline(
            &state,
            &f.person,
            at("G-1"),
            GoalOutlineInput::builder()
                .since(Some(PageArgument::Text(before_spend.revision)))
                .build(),
        ))
        .await;
        assert!(
            matches!(&reset, Err(GoalError::Validation { field, .. }) if field == "since"),
            "{reset:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn converted_standing_outline_since_keeps_period_end_and_omits_finite_chapters() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        // Place the goal timeline ahead of wall clock so period matching cannot compare clock domains.
        clock.advance(30 * 365 * DAY);
        let mut finite = input();
        finite.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, finite).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        send_round(&state, &f.agent, "G-1", round_input("Finite chapter"))
            .await
            .unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        convert(&state, &f.person).await.unwrap();

        send_round(&state, &f.agent, "G-1", round_input("Standing chapter"))
            .await
            .unwrap();
        wait_for_events(&f.database, 2, |e| e.kind == "round.added")
            .await
            .unwrap();
        let before_due = read_outline(&state, &f.person, None).await;
        clock.advance(FIRST_DUE);
        let after_due = read_outline(&state, &f.person, None).await;
        clock.advance(DAY);
        tick(&state).await;
        wait_for_events(&f.database, 1, |e| e.kind == "goal.period_ended")
            .await
            .unwrap();
        let full = read_outline(&state, &f.person, None).await;
        for prior in [&before_due, &after_due] {
            let delta = read_outline(&state, &f.person, Some(&prior.revision)).await;
            assert_applied_outline_matches(prior, &delta, &full, 2, "update_missing");
        }
    })
    .await;
}

#[tokio::test]
async fn unsplit_standing_spend_shows_on_each_period_until_split() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE);
        tick(&state).await;
        spend(&state, &f.agent, 2, Figure::Unsplit(25.0)).await;
        let current = read(&state, &f.person, "G-1").await;
        assert!(
            current
                .spend
                .words
                .contains("not split between day 1 and day 2")
        );
        let current_standing = current.standing.unwrap();
        assert_eq!(
            current_standing.burn_rate.as_deref(),
            Some("spend partly reported")
        );
        assert_eq!(current_standing.burn_rate_percent, None);
        let history = super::history::history(&state, &f.person, None).await;
        for chapter in &history.items {
            assert!(chapter.heading.spend.is_empty());
            assert_eq!(chapter.heading.over_budget, None);
            assert!(chapter.events.iter().any(|e| e.words.contains("$25")
                && e.words.contains("not split between day 1 and day 2")));
        }
        assert!(current.spend.figures.is_empty());
        clock.advance(1);
        spend(&state, &f.agent, 2, Figure::Split(15.0)).await;
        assert!(
            !read(&state, &f.person, "G-1")
                .await
                .spend
                .words
                .contains("not split")
        );
        clock.advance(DAY);
        tick(&state).await;
        let periods = read(&state, &f.person, "G-1")
            .await
            .standing
            .unwrap()
            .periods;
        for period in periods.iter().filter(|p| p.number == 1) {
            assert!(period.spend.contains("not split"));
            assert!(period.spend_amounts.is_empty());
            assert_eq!(period.over_budget, None);
        }
        spend(&state, &f.agent, 1, Figure::Split(10.0)).await;
        assert_period_1_split_ten(&state, &f.person).await;
    })
    .await;
}

async fn assert_period_1_split_ten(state: &LibraryState, person: &Caller) {
    let period = read(state, person, "G-1")
        .await
        .standing
        .unwrap()
        .periods
        .into_iter()
        .find(|p| p.number == 1)
        .unwrap();
    assert_eq!(period.spend, "$10");
    assert_eq!(period.spend_amounts[0].amount, 10.0);
    assert_eq!(period.over_budget, Some(false));
}

#[tokio::test]
async fn list_goals_returns_open_period_bounded_in_the_owners_time_zone() {
    databases(async |f| {
        f.space().await;
        let set = DateTime::parse_from_rfc3339("2027-03-10T03:00:00Z").unwrap();
        let state = f.state_with(Gates {
            clock: Some(Arc::new(StepClock::at(SystemTime::from(set)))),
            person_time_zones: Some(Arc::new(Zone("America/New_York"))),
            ..Gates::default()
        });
        let mut goal = input();
        goal.due.clear();
        goal.period = Some("week".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
            .await
            .unwrap();
        let listed = list_goals(&state, &f.person, SPACE, GoalQuery::default(), page())
            .await
            .unwrap();
        let summary = serde_json::to_value(&listed.items[0]).unwrap();
        // Set on March 9 in New York, and the clocks spring forward before the due day.
        assert_eq!(
            summary["standing"]["current"],
            serde_json::json!({
                "number": 1,
                "starts_at": "2027-03-10T03:00:00.000Z",
                "due_at": "2027-03-17T03:59:59.999Z",
                "zone": "America/New_York",
            })
        );
    })
    .await;
}

#[tokio::test]
async fn dropping_standing_goals_preserves_due_boundaries_and_folds_future_periods() {
    for run_tick in [true, false] {
        databases(async |f| {
            let (state, clock) = setup(f).await;
            pursue(&state, &f.agent, "G-1").await.unwrap();
            clock.advance(FIRST_DUE);
            if run_tick {
                tick(&state).await;
            }
            drop_key(&state, &f.person, "G-1").await;
            let history = super::history::history(&state, &f.person, None).await;
            assert_eq!(history.items.len(), 2);
            assert!(
                history
                    .items
                    .iter()
                    .all(|c| c.heading.period_result.is_none())
            );
            let count = |kind: &str| {
                history
                    .items
                    .iter()
                    .flat_map(|c| &c.events)
                    .filter(|e| e.kind == kind)
                    .count()
            };
            assert_eq!(count("dropped"), 1);
            assert_eq!(count("pursuit_ended"), 1);
            assert_eq!(
                history.items[1].heading.ended_at,
                Some(history.items[1].heading.due_at)
            );
        })
        .await;
    }
}

#[tokio::test]
async fn dropping_an_updated_period_ends_it_early_and_folds_it() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let standing = read(&state, &f.person, "G-1").await.standing.unwrap();
        assert!(
            standing.current.is_some(),
            "an update leaves the period open"
        );
        drop_key(&state, &f.person, "G-1").await;
        let standing = read(&state, &f.person, "G-1").await.standing.unwrap();
        assert!(standing.current.is_none());
        let history = super::history::history(&state, &f.person, None).await;
        assert_eq!(history.items.len(), 1);
        assert!(history.items[0].heading.ended_at.unwrap() < history.items[0].heading.due_at);
        state
            .run_write(async |w| lorebay_core::reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        drop_key(&state, &f.person, "G-1").await;
        let periods = read(&state, &f.person, "G-1")
            .await
            .standing
            .unwrap()
            .periods;
        assert!(periods.iter().all(|p| p.number != 1));
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_uses_the_ended_periods_checks_and_spend() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        finding(&state, &f.person, fail()).await;
        clock.advance(FIRST_DUE);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OffTrack)
        );
        assert!(goal.health.history[0].reason.contains("C-1 failed"));
    })
    .await;
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        spend(&state, &f.agent, 1, Figure::Split(120.0)).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OffTrack)
        );
        assert!(goal.health.history[0].reason.contains("120%"));
    })
    .await;
}

#[tokio::test]
async fn converting_keeps_finite_health_history_and_captures_the_conversion_period() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        let mut finite = input();
        finite.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, finite).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        finding(&state, &f.person, fail()).await;
        send(&state, &f.agent, report(GoalHealthValue::OffTrack))
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        tick(&state).await;
        let before = read(&state, &f.person, "G-1").await.health.history;
        assert_eq!(before.len(), 1);
        send(&state, &f.agent, report(GoalHealthValue::OffTrack))
            .await
            .unwrap();
        let converted = convert(&state, &f.person).await.unwrap();
        assert_eq!(converted.health.history.len(), before.len());
        assert_eq!(converted.health.history[0].reason, before[0].reason);
        clock.advance(DAY);
        tick(&state).await;
        let after = read(&state, &f.person, "G-1").await.health.history;
        assert_eq!(after.len(), 2);
        assert!(
            after
                .iter()
                .all(|p| p.health == Some(GoalHealthValue::OffTrack))
        );
        drop_key(&state, &f.person, "G-1").await;
        let history = super::history::history(&state, &f.person, None).await;
        assert!(
            history
                .items
                .iter()
                .filter(|c| c.heading.number <= 2)
                .flat_map(|c| &c.events)
                .all(|e| e.kind != "period_ended")
        );
    })
    .await;
}

#[tokio::test]
async fn dropping_after_due_settles_a_closed_standing_period() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        finding(&state, &f.person, pass()).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        drop_key(&state, &f.person, "G-1").await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.standing.unwrap().periods[0].result, "held");
        let history = super::history::history(&state, &f.person, None).await;
        assert_eq!(
            history.items[1].heading.period_result.as_deref(),
            Some("held")
        );
        assert!(
            history
                .items
                .iter()
                .flat_map(|c| &c.events)
                .any(|e| e.kind == "period_ended")
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_keeps_the_pursuit_at_the_due_time() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE);
        release(&state, &f.agent, "G-1", "Hand back during grace")
            .await
            .unwrap();
        clock.advance(DAY);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        let period = &goal.health.history[0];
        assert_eq!(period.health, Some(GoalHealthValue::OnTrack));
        assert!(period.reason.starts_with("Update due"), "{}", period.reason);
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_uses_the_due_time_for_blocks() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE);
        let block = GoalBlock {
            on: f.person.person_id().into(),
            needs: "Vendor login".into(),
        };
        state
            .run_write(async |w| block_goal(w, &f.agent, at("G-1"), block.clone()).await)
            .await
            .unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_ne!(
            goal.health.history[0].health,
            Some(GoalHealthValue::BlockedGoal)
        );
    })
    .await;
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        let block = GoalBlock {
            on: f.person.person_id().into(),
            needs: "Vendor login".into(),
        };
        state
            .run_write(async |w| block_goal(w, &f.agent, at("G-1"), block.clone()).await)
            .await
            .unwrap();
        clock.advance(FIRST_DUE);
        let answer = GoalAnswer {
            request: None,
            answer: "Use vault".into(),
            quote: None,
        };
        state
            .run_write(async |w| answer_goal(w, &f.person, at("G-1"), answer.clone()).await)
            .await
            .unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::BlockedGoal)
        );
        assert!(
            goal.health.history[0].reason.contains("Vendor login"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_keeps_acknowledged_blocks_at_the_due_time() {
    for acknowledge_before_due in [true, false] {
        databases(async |f| {
            let (state, clock) = setup(f).await;
            pursue(&state, &f.agent, "G-1").await.unwrap();
            let block = GoalBlock {
                on: f.person.person_id().into(),
                needs: "Vendor login".into(),
            };
            state
                .run_write(async |w| block_goal(w, &f.agent, at("G-1"), block).await)
                .await
                .unwrap();
            if !acknowledge_before_due {
                clock.advance(FIRST_DUE);
            }
            let ack = GoalAcknowledgement {
                request: None,
                by: ApiTime::parse_utc("2026-12-04T12:00:00Z").unwrap(),
                quote: None,
            };
            state
                .run_write(async |w| ack_goal(w, &f.person, at("G-1"), ack).await)
                .await
                .unwrap();
            if acknowledge_before_due {
                clock.advance(FIRST_DUE);
            }
            send(&state, &f.agent, report(GoalHealthValue::OnTrack))
                .await
                .unwrap();
            let goal = read(&state, &f.person, "G-1").await;
            assert_eq!(
                goal.health.history[0].health,
                Some(GoalHealthValue::BlockedGoal)
            );
            assert!(goal.health.history[0].reason.contains("Vendor login"));
        })
        .await;
    }
}

#[tokio::test]
async fn standing_health_history_uses_the_due_time_terms() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        finding(&state, &f.person, fail()).await;
        clock.advance(FIRST_DUE);
        let changes = GoalChanges {
            version: 1,
            checks: vec![GoalCheckChange {
                check: Some("C-1".into()),
                wording: Some("Updated release check".into()),
                ..GoalCheckChange::default()
            }],
            ..GoalChanges::default()
        };
        state
            .run_write(async |w| change_goal(w, &f.person, SPACE, "G-1", changes.clone()).await)
            .await
            .unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OffTrack)
        );
        assert!(
            goal.health.history[0].reason.contains("C-1 failed"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_uses_the_due_time_for_questions() {
    for case in [
        (false, 3600, GoalHealthValue::OnTrack),
        (true, 3600, GoalHealthValue::OnTrack),
        (true, 5 * 3600, GoalHealthValue::AtRisk),
    ] {
        databases(async |f| question_health_at_due(f, case).await).await;
    }
}

async fn question_health_at_due(
    f: &Fixture,
    (goal_question, wait, expected): (bool, u64, GoalHealthValue),
) {
    let (state, clock) = setup(f).await;
    pursue(&state, &f.agent, "G-1").await.unwrap();
    clock.advance(FIRST_DUE - wait);
    if goal_question {
        let bob = super::member(f, "bob", super::SpaceRole::Contributor).await;
        state
            .run_write(async |w| {
                lorebay_core::ask_goal_sponsor(
                    w,
                    &bob,
                    SPACE,
                    "G-1",
                    (f.agent.agent().unwrap(), "Which route?".into()),
                )
                .await
            })
            .await
            .unwrap();
    } else {
        let task = super::tasks::start(&state, &f.agent, SPACE, "Check route", Some("G-1")).await;
        super::tasks::ask(
            &state,
            (&f.agent, &f.person),
            &task,
            ("Which route?", None, true),
        )
        .await;
    }
    clock.advance(wait + 3 * 3600 + 2);
    if goal_question {
        let answer =
            serde_json::from_value(serde_json::json!({"text": "Use the reviewed route"})).unwrap();
        state
            .run_write(async |w| {
                lorebay_core::answer_request(w, &f.person, SPACE, "R-1", answer).await
            })
            .await
            .unwrap();
    }
    send(&state, &f.agent, report(GoalHealthValue::OnTrack))
        .await
        .unwrap();
    let goal = read(&state, &f.person, "G-1").await;
    assert_eq!(goal.health.history[0].health, Some(expected));
}

#[tokio::test]
async fn standing_health_history_uses_the_due_time_for_failed_tasks() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        let plan = NewPlanRevision {
            base: 0,
            reason: "Try three routes".into(),
            items: (1..=3)
                .map(|i| NewPlanItem {
                    title: Some(format!("Route {i}")),
                    brief: Some("Try route".into()),
                    serves: vec!["C-1".into()],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        state
            .run_write(async |w| revise_plan(w, &f.agent, at("G-1"), plan.clone()).await)
            .await
            .unwrap();
        for key in ["T-1", "T-2"] {
            let target = TaskTarget {
                path_space: Some(SPACE),
                task_id: key,
            };
            state
                .run_write(async |w| claim_task(w, &f.agent, target).await)
                .await
                .unwrap();
            super::health::fail_health_task(f, &state, key, None).await;
        }
        clock.advance(FIRST_DUE);
        let t3 = TaskTarget {
            path_space: Some(SPACE),
            task_id: "T-3",
        };
        state
            .run_write(async |w| claim_task(w, &f.agent, t3).await)
            .await
            .unwrap();
        super::health::fail_health_task(f, &state, "T-3", None).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OnTrack),
            "{:?}",
            goal.health.history[0]
        );
    })
    .await;
}

async fn silent_setup(f: &Fixture) -> (LibraryState, Arc<StepClock>) {
    f.space().await;
    let clock = super::health::clock();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        personal_context_erasure: Some(f.personal_context_erasure.clone()),
        task_timers: Some(TaskSettings {
            goal_silent_after: Duration::from_secs(3 * 3600),
            ..Default::default()
        }),
        ..Gates::default()
    });
    let mut goal = input();
    goal.due.clear();
    goal.period = Some("day".into());
    state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    (state, clock)
}

#[tokio::test]
async fn standing_health_history_uses_the_due_time_for_silence() {
    databases(async |f| {
        let (state, clock) = silent_setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE + 3600);
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::AtRisk),
            "{:?}",
            goal.health.history[0]
        );
        assert!(
            goal.health.history[0]
                .reason
                .contains("has written nothing"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_keeps_dated_record_before_due_time_when_task_ends_in_grace() {
    databases(async |f| {
        let (state, clock) = silent_setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 1800);
        let plan = NewPlanRevision {
            base: 0,
            reason: "Start work".into(),
            items: vec![NewPlanItem {
                title: Some("Task work".into()),
                brief: Some("Do work".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        state
            .run_write(async |w| revise_plan(w, &f.agent, at("G-1"), plan.clone()).await)
            .await
            .unwrap();
        let t1 = TaskTarget {
            path_space: Some(SPACE),
            task_id: "T-1",
        };
        state
            .run_write(async |w| claim_task(w, &f.agent, t1).await)
            .await
            .unwrap();
        clock.advance(3600);
        super::health::fail_health_task(f, &state, "T-1", None).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OnTrack),
            "{:?}",
            goal.health.history[0]
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_uses_grace_update_on_its_period() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        let replacement = f.agent_named(&f.person, "Replacement").await;
        f.join_agent(&replacement, SPACE).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 1800);
        super::tasks::start(&state, &f.agent, SPACE, "Task work", Some("G-1")).await;
        clock.advance(3600);
        release(&state, &f.person, "G-1", "Hand off").await.unwrap();
        pursue(&state, &replacement, "G-1").await.unwrap();
        let mut late = report(GoalHealthValue::OffTrack);
        late.headline = Some("Grace update".into());
        send(&state, &replacement, late).await.unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OffTrack),
            "{:?}",
            goal.health.history[0]
        );
        assert!(
            goal.health.history[0].reason.contains("Grace update")
                && goal.health.history[0].reason.contains("Replacement"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_uses_grace_stop_update_on_its_period() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 1800);
        super::tasks::start(&state, &f.agent, SPACE, "Task work", Some("G-1")).await;
        clock.advance(3600);
        let mut late = report(GoalHealthValue::OffTrack);
        late.headline = Some("Export broke".into());
        late.stopped = Some("Budget reached".into());
        send(&state, &f.agent, late).await.unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OffTrack),
            "{:?}",
            goal.health.history[0]
        );
        assert!(
            goal.health.history[0].reason.contains("Export broke"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_keeps_update_missing_on_missed_period() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 1800);
        super::tasks::start(&state, &f.agent, SPACE, "Task work", Some("G-1")).await;
        clock.advance(DAY + 3600);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::UpdateMissing),
            "{:?}",
            goal.health.history[0]
        );
        assert_eq!(goal.health.history[0].reason, "Update missing");
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_ignores_later_missed_period_on_updated_period() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        let mut first = report(GoalHealthValue::OnTrack);
        first.headline = Some("Period 1 update".into());
        send(&state, &f.agent, first).await.unwrap();
        clock.advance(FIRST_DUE + 2 * DAY + 3600);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OnTrack),
            "{:?}",
            goal.health.history[0]
        );
        assert!(
            goal.health.history[0].reason.contains("Period 1 update"),
            "{}",
            goal.health.history[0].reason
        );
        assert_eq!(
            goal.health.history[1].health,
            Some(GoalHealthValue::UpdateMissing),
            "{:?}",
            goal.health.history[1]
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_skips_task_write_after_due_time_for_silence() {
    databases(async |f| {
        let (state, clock) = silent_setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 4 * 3600);
        let task = super::tasks::start(&state, &f.agent, SPACE, "Task work", Some("G-1")).await;
        clock.advance(4 * 3600 + 1800);
        let finish = TaskFinishInput::builder()
            .ending(TaskEnding::Failed(
                TaskFailureInput::builder()
                    .reason(TaskReason::try_from("Done in grace".to_owned()).unwrap())
                    .build(),
            ))
            .build();
        state
            .run_write(async |w| finish_task(w, &f.agent, target(&task), finish.clone()).await)
            .await
            .unwrap();
        clock.advance(1800);
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::AtRisk),
            "{:?}",
            goal.health.history[0]
        );
        assert!(
            goal.health.history[0]
                .reason
                .contains("has written nothing"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_ignores_spend_reported_after_due_time() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 1800);
        super::tasks::start(&state, &f.agent, SPACE, "Task work", Some("G-1")).await;
        spend(&state, &f.agent, 1, Figure::Split(20.0)).await;
        clock.advance(3600);
        spend(&state, &f.agent, 1, Figure::Split(150.0)).await;
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OnTrack),
            "{:?}",
            goal.health.history[0]
        );
        assert_eq!(goal.standing.unwrap().periods[0].spend, "$150");
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_ignores_grace_plan_revision_for_failed_tasks() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE - 1800);
        for title in ["Fail 1", "Fail 2", "Fail 3"] {
            let task = super::tasks::start(&state, &f.agent, SPACE, title, Some("G-1")).await;
            super::health::fail_health_task(f, &state, &task.key, None).await;
        }
        clock.advance(3600);
        let plan = NewPlanRevision {
            base: 0,
            reason: "Link tasks in grace".into(),
            items: ["T-1", "T-2", "T-3"]
                .into_iter()
                .map(|key| NewPlanItem {
                    task: Some(key.into()),
                    brief: Some("Try route".into()),
                    serves: vec!["C-1".into()],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        state
            .run_write(async |w| revise_plan(w, &f.agent, at("G-1"), plan.clone()).await)
            .await
            .unwrap();
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::OnTrack),
            "{:?}",
            goal.health.history[0]
        );
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_keeps_goal_dropped_after_reopen() {
    databases(async |f| {
        let (state, clock) = setup(f).await;
        pursue(&state, &f.agent, "G-1").await.unwrap();
        clock.advance(FIRST_DUE + 1800);
        drop_key(&state, &f.person, "G-1").await;
        state
            .run_write(async |w| lorebay_core::reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(goal.health.history[0].health, None);
        assert_eq!(goal.health.history[0].reason, "Dropped");
    })
    .await;
}

#[tokio::test]
async fn standing_health_history_keeps_waiter_name_when_block_withdrawn_after_due_time() {
    databases(async |f| {
        f.space().await;
        let clock = Arc::new(StepClock::at(
            SystemTime::now() - Duration::from_secs(48 * 3600),
        ));
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            personal_context_erasure: Some(f.personal_context_erasure.clone()),
            ..Gates::default()
        });
        let mut input = input();
        input.due.clear();
        input.period = Some("day".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        let block = GoalBlock {
            on: f.person.person_id().into(),
            needs: "Vendor login".into(),
        };
        let blocked = state
            .run_write(async |w| block_goal(w, &f.agent, at("G-1"), block.clone()).await)
            .await
            .unwrap();
        let id = blocked.waiting[0].expect_full().request.id;
        clock.advance(48 * 3600);
        state
            .run_write(async |w| {
                withdraw_person_request(w, &f.agent, PersonRequestTarget::Id(&id.to_string()), None)
                    .await
            })
            .await
            .unwrap();
        clock.advance(25 * 3600);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        assert_eq!(
            goal.health.history[0].health,
            Some(GoalHealthValue::BlockedGoal),
            "{:?}",
            goal.health.history[0]
        );
        assert!(
            !goal.health.history[0].reason.contains("Waiting on :"),
            "{}",
            goal.health.history[0].reason
        );
        assert!(
            goal.health.history[0].reason.contains("Vendor login"),
            "{}",
            goal.health.history[0].reason
        );
    })
    .await;
}

#[tokio::test]
async fn standing_conversion_keeps_finite_era_update_check_counts() {
    databases(async |f| {
        let (state, clock) = super::updates::setup(f, "daily").await;
        finding(&state, &f.person, pass()).await;
        let first = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(first.period, 1);
        clock.advance(3 * DAY);
        tick(&state).await;
        clock.advance(10);
        let finite_second = send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        assert_eq!(finite_second.period, 2);

        clock.advance(10);
        convert(&state, &f.person).await.unwrap();
        let cached = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        assert_eq!(cached.latest_update.as_ref().unwrap().checks_passed, 1);
        assert_eq!(cached.latest_update.as_ref().unwrap().checks_total, 3);
        let history = get_goal_history(&state, &f.person, at("G-1"), GoalHistoryInput::default())
            .await
            .unwrap();
        let mut events: Vec<_> = history
            .items
            .iter()
            .flat_map(|chapter| chapter.events.iter())
            .filter(|event| event.kind == "update")
            .collect();
        events.sort_by_key(|event| event.at.0);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].checks_passed, Some(1));
        assert_eq!(events[1].checks_passed, Some(1));
        assert_eq!(events[1].checks_total, Some(3));

        clock.advance(10);
        send(&state, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let standing_read = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        assert_eq!(
            standing_read.latest_update.as_ref().unwrap().checks_passed,
            0
        );
    })
    .await;
}
