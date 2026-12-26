use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    BoundGoal, Caller, DecisionInput, GoalCheckKind, GoalError, LibraryState, NewRound, add_round,
    bind_goal, get_goal_bearings, get_goal_dead_ends, get_goal_done_condition,
};
use lorebay_core::{CallerResolver, RequestAudience};
use sea_orm::DatabaseTransaction;
use std::sync::Arc;

use super::findings::{Team, pass, pass_fail, reading, record, start, team};
use super::pursuit::{assert_refused, at, drop_key, pursue, read, release};
use super::{databases, input, set, target_check};
use crate::helpers::{Gates, RefuseRead, SPACE};

struct SharedAnswers;

impl CallerResolver for SharedAnswers {
    fn resolve<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
    fn request_audience_in_transaction<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<RequestAudience>> {
        Box::pin(async { Ok(RequestAudience::SharedChannel) })
    }
}

async fn round(t: &Team, decisions: Vec<DecisionInput>) {
    let input = NewRound {
        headline: "Batch the launch".into(),
        decisions,
        ..NewRound::default()
    };
    t.state
        .run_write(async |w| add_round(w, &t.quill, at("G-1"), input).await)
        .await
        .unwrap();
}

fn decision(choice: &str, dead_ends: &str) -> DecisionInput {
    DecisionInput::builder()
        .choice(choice)
        .dead_ends((!dead_ends.is_empty()).then(|| dead_ends.into()))
        .build()
}

async fn bind(state: &LibraryState, caller: &Caller, mode: &str) -> Result<BoundGoal, GoalError> {
    state
        .run_write(async |w| {
            bind_goal(w, caller, at("G-1"), mode)
                .await
                .map(|(bound, _)| bound)
        })
        .await
}

#[tokio::test]
async fn bearings_give_checks_decisions_and_dead_ends() {
    databases(async |f| {
        let t = team(f).await;
        let judgment = lorebay_core::NewGoalCheck {
            kind: Some(GoalCheckKind::Judgment),
            decider: Some(t.ana.person_id().into()),
            ..pass_fail("Approve launch email")
        };
        start(
            f,
            &t,
            vec![target_check(None), judgment, pass_fail("Legal signs off")],
        )
        .await;
        record(&t, &t.quill, "C-1", reading(118.0)).await;
        record(&t, &t.dana, "C-3", pass()).await;
        round(
            &t,
            vec![decision(
                "Batch partners by region",
                "Email everyone · bounces past 500 a day",
            )],
        )
        .await;
        let value = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap();
        assert!(
            value
                .text
                .starts_with("G-1 · terms v1 · The team can use the release")
        );
        for line in [
            "C-1",
            "118 ms",
            "ana decides · not decided yet",
            "dana checked this",
            "D-1 Batch partners by region",
            "Ruled out: Email everyone · bounces past 500 a day · D-1",
        ] {
            assert!(value.text.contains(line), "{}", value.text);
        }
        let again = super::pursuit::pursue_full(&t.state, &t.quill, "G-1")
            .await
            .unwrap();
        assert_eq!(again.bearings.text, value.text);
        let done = get_goal_done_condition(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap();
        assert!(
            done.text
                .contains("at most 120 ms · baseline 200 ms · a reading in ms")
        );
        assert!(done.text.contains("C-2 Approve launch email · ana decides"));
        assert!(done.text.contains("C-3 Legal signs off · evidence: a link"));
        assert!(done.text.ends_with(&done.short_link));
    })
    .await;
}

#[tokio::test]
async fn bearings_name_requests_only_for_the_waiting_person_and_their_agent() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        record(&t, &t.dana, "C-1", pass()).await;
        let waiting = read(&t.state, &f.person, "G-1").await.waiting[0]
            .request
            .key
            .clone();
        let owners_agent = f.agent_named(&f.person, "Owner agent").await;
        for caller in [&f.person, &owners_agent] {
            let text = get_goal_bearings(&t.state, caller, at("G-1"))
                .await
                .unwrap()
                .text;
            assert!(text.contains("1 requests on G-1 wait on people"));
            assert!(text.contains(&waiting), "{text}");
        }
        let text = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap()
            .text;
        assert!(text.contains("1 requests on G-1 wait on people"));
        assert!(!text.contains(&waiting));
        let shared = f.state_with(Gates {
            caller: Some(Arc::new(SharedAnswers)),
            clock: Some(t.clock.clone()),
            ..Gates::default()
        });
        let text = get_goal_bearings(&shared, &owners_agent, at("G-1"))
            .await
            .unwrap()
            .text;
        assert!(text.contains("1 requests on G-1 wait on people"));
        assert!(!text.contains(&waiting));
        assert!(!text.contains("waits on"));
        let denied = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_request",
                space_id: None,
            })),
            clock: Some(t.clock.clone()),
            ..Gates::default()
        });
        let text = get_goal_bearings(&denied, &owners_agent, at("G-1"))
            .await
            .unwrap()
            .text;
        assert!(!text.contains("requests on G-1"));
    })
    .await;
}

#[tokio::test]
async fn bearings_cut_old_decisions_before_dead_ends_and_checks() {
    databases(async |f| {
        let t = team(f).await;
        start(
            f,
            &t,
            (0..30)
                .map(|i| pass_fail(&format!("Check {i} {}", "word ".repeat(30))))
                .collect(),
        )
        .await;
        for i in 1..=6 {
            round(
                &t,
                vec![decision(
                    &format!("Batch {i} {}", "choice ".repeat(60)),
                    &format!("Path {i} · {}", "reason ".repeat(100)),
                )],
            )
            .await;
        }
        let text = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap()
            .text;
        assert!(text.chars().count() <= 4_000);
        assert!(text.starts_with("G-1 · terms v1"));
        assert!(text.contains("D-6 Batch 6"));
        assert!(!text.contains("D-2 Batch 2"));
        assert!(text.contains("4 earlier decisions"));
        assert!(text.contains("more dead ends"));
        assert!(text.contains("more checks at"));
        let done = get_goal_done_condition(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap();
        assert!(done.text.chars().count() <= 4_000);
        assert!(done.text.contains("more checks at"));
    })
    .await;
}

#[tokio::test]
async fn bearings_shorten_one_oversized_decision_without_losing_its_key_or_date() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        round(&t, vec![decision(&"\u{5927} choice ".repeat(1500), "")]).await;
        let text = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap()
            .text;
        assert!(text.chars().count() <= 4_000);
        assert!(text.starts_with("G-1 · terms v1"));
        assert!(text.contains("D-1 \u{5927} choice"));
        assert!(text.contains("… · Dec 1"));
        assert!(text.contains("Decision text cut · ask for G-1's outline for the whole decision"));
    })
    .await;
}

#[tokio::test]
async fn dead_ends_page_every_line_and_refuse_parts_outside_the_range() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let old = (0..100)
            .map(|i| format!("Old path {i} · {}", "reason ".repeat(10)))
            .collect::<Vec<_>>()
            .join("\n");
        round(&t, vec![decision("First", &old)]).await;
        round(&t, vec![decision("Next", &"\u{754c} ".repeat(6000))]).await;
        let first = get_goal_dead_ends(&t.state, &t.quill, at("G-1"), None)
            .await
            .unwrap();
        assert!(first.parts > 1);
        assert!(first.text.starts_with("Ruled out: \u{754c} "));
        let mut all = String::new();
        for part in 1..=first.parts {
            let page = get_goal_dead_ends(&t.state, &t.quill, at("G-1"), Some(part))
                .await
                .unwrap();
            assert!(page.text.chars().count() <= 8_000);
            all.push_str(page.text.split("\nask for ").next().unwrap());
        }
        assert_eq!(all.matches('\u{754c}').count(), 6000);
        assert!(all.contains(" · D-2"));
        for i in 0..100 {
            assert_eq!(
                all.matches(&format!("Ruled out: Old path {i} ·")).count(),
                1
            );
        }
        for part in [0, first.parts + 1] {
            let error = get_goal_dead_ends(&t.state, &t.quill, at("G-1"), Some(part))
                .await
                .unwrap_err();
            assert!(matches!(error, GoalError::Validation { field, .. } if field == "part"));
        }
    })
    .await;
}

#[tokio::test]
async fn bind_goal_requires_the_active_pursuer_and_preserves_goal_terms() {
    databases(async |f| {
        let t = team(f).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        assert_refused(bind(&t.state, &t.quill, "Goal mode").await, "goal.not_pursuer", "Only G-1's pursuer can run a goal mode toward G-1. Take up G-1's pursuit first.");
        pursue(&t.state, &t.quill, "G-1").await.unwrap();
        for caller in [&t.sam, &f.person] { assert_refused(bind(&t.state, caller, "Goal mode").await, "goal.not_pursuer", "Only G-1's pursuer can run a goal mode toward G-1."); }
        let other = f.agent_named(&t.sam, "Other agent").await;
        assert_refused(bind(&t.state, &other, "Goal mode").await, "goal.not_pursuer", "Only G-1's pursuer can run a goal mode toward G-1.");
        assert!(matches!(bind(&t.state, &t.quill, " ").await, Err(GoalError::Validation { field, .. }) if field == "goal_mode"));
        let before = read(&t.state, &t.quill, "G-1").await;
        let bound = bind(&t.state, &t.quill, "Codex goal mode").await.unwrap();
        let after = read(&t.state, &t.quill, "G-1").await;
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.terms.version, before.terms.version);
        assert_eq!(bound.bearings.id, after.id);
        assert_eq!(bound.goal_mode.words, after.pursuer.unwrap().goal_mode.unwrap().words);
        t.clock.advance(60);
        let replaced = bind(&t.state, &t.quill, "Another mode").await.unwrap();
        assert_ne!(bound.goal_mode.at, replaced.goal_mode.at);
        release(&t.state, &t.quill, "G-1", "Done").await.unwrap();
        drop_key(&t.state, &f.person, "G-1").await;
        assert!(bind(&t.state, &t.quill, "Goal mode").await.is_err());
    }).await;
}

#[tokio::test]
async fn bearings_and_dead_ends_exclude_the_goals_task_results() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let parent = super::rounds::goal_parent(&t.state, &t.quill, "Launch parent").await;
        super::rounds::finish_planned_task(&t.state, &t.quill, &parent, "Check launch").await;
        round(&t, vec![decision("Goal choice", "Goal-only dead end")]).await;
        let bearings = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap();
        let dead_ends = get_goal_dead_ends(&t.state, &t.quill, at("G-1"), None)
            .await
            .unwrap();
        for text in [bearings.text, dead_ends.text] {
            assert!(text.contains("Goal-only dead end"));
            assert!(!text.contains("Task-only dead end"));
            assert!(!text.contains("Task choice"));
        }
    })
    .await;
}

#[tokio::test]
async fn decision_keys_count_up_across_goals_in_one_space() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        round(&t, vec![decision("First", "First path")]).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        pursue(&t.state, &t.quill, "G-2").await.unwrap();
        let second = NewRound {
            headline: "Another goal".into(),
            decisions: vec![decision("Second", "Second path")],
            ..NewRound::default()
        };
        t.state
            .run_write(async |w| add_round(w, &t.quill, at("G-2"), second).await)
            .await
            .unwrap();
        round(&t, vec![decision("Third", "Third path")]).await;
        let first = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap();
        let second = get_goal_bearings(&t.state, &t.quill, at("G-2"))
            .await
            .unwrap();
        assert!(first.text.contains("D-3 Third"));
        assert!(first.text.contains("D-1 First"));
        assert!(second.text.contains("D-2 Second"));
    })
    .await;
}
