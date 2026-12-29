use lorebay_core::{
    Caller, GoalChanges, GoalCheckChange, GoalHealthValue, GoalHistory, GoalHistoryInput,
    LibraryState, NewPlanItem, NewPlanRevision, NewTask, PageArgument, TaskEnding,
    TaskFailureInput, TaskFinishInput, TaskReason, change_goal, create_task, decode_task_id,
    finish_task, get_goal_history, reopen_goal, set_goal,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait};
use serde_json::json;

use super::findings::{fail, pass, pass_fail, record, start, team};
use super::health::{clock, tick};
use super::plans::revise;
use super::pursuit::{at, drop_key, read, release};
use super::rounds::{round_input, send_round};
use super::updates::{report, send};
use super::{databases, input};
use crate::helpers::{Gates, SPACE};

pub(super) async fn history(
    state: &LibraryState,
    caller: &Caller,
    chapter: Option<i64>,
) -> GoalHistory {
    get_goal_history(
        state,
        caller,
        at("G-1"),
        GoalHistoryInput {
            chapter: chapter.map(|n| PageArgument::Json(json!(n))),
            ..GoalHistoryInput::default()
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn history_groups_events_in_newest_first_chapters() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        send_round(&t.state, &t.quill, "G-1", round_input("Drafting email"))
            .await
            .unwrap();
        plan(
            &t.state,
            &t.quill,
            vec![NewPlanItem {
                title: Some("Draft email".into()),
                brief: Some("Draft the launch email".into()),
                ..NewPlanItem::default()
            }],
        )
        .await;
        record(&t, &t.dana, "C-1", fail()).await;
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let first = history(&t.state, &t.sam, Some(1)).await;
        let kinds: Vec<_> = first.items[0]
            .events
            .iter()
            .map(|e| e.kind.as_str())
            .collect();
        for kind in ["round", "plan_revision", "check_changed", "update"] {
            assert!(kinds.contains(&kind), "{kind}: {kinds:?}");
        }
        assert!(first.items[0].heading.plan_change.contains("+1"));
        assert!(first.items[0].heading.has_failure);
        t.clock.advance(16 * 24 * 3600);
        tick(&t.state).await;
        // Agent pass claim after a failure keeps finding.state == "failed" with sets_state == false.
        record(&t, &t.quill, "C-1", pass()).await;
        let page = get_goal_history(
            &t.state,
            &t.sam,
            at("G-1"),
            GoalHistoryInput::builder()
                .limit(Some(PageArgument::Json(json!(1))))
                .build(),
        )
        .await
        .unwrap();
        assert_eq!(page.items[0].heading.number, 3);
        assert!(!page.items[0].heading.has_failure);
        let older = get_goal_history(
            &t.state,
            &t.sam,
            at("G-1"),
            GoalHistoryInput::builder()
                .cursor(page.next_cursor.map(PageArgument::Text))
                .build(),
        )
        .await
        .unwrap();
        assert_eq!(older.items[0].heading.number, 2);
        assert_eq!(older.items[1].heading.number, 1);
        assert_eq!(older.items[0].heading.name, "Update missing");
        assert!(!older.items[0].heading.has_failure);
        assert!(older.items[1].heading.has_failure);
        let erased_task = t
            .state
            .run_write(async |w| {
                create_task(
                    w,
                    &t.quill,
                    SPACE,
                    NewTask::builder()
                        .title(crate::helpers::title("Failed task"))
                        .goal(Some("G-1".into()))
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        let failed = TaskFinishInput::builder()
            .ending(TaskEnding::Failed(
                TaskFailureInput::builder()
                    .reason(TaskReason::try_from("Stopped".to_owned()).unwrap())
                    .build(),
            ))
            .build();
        t.state
            .run_write(async |w| {
                finish_task(w, &t.quill, crate::helpers::target(&erased_task), failed).await
            })
            .await
            .unwrap();
        let with_task = history(&t.state, &t.sam, Some(3)).await;
        assert!(with_task.items[0].heading.has_failure);
        let random_id = decode_task_id(erased_task.task_id.expose()).unwrap();
        let task_id: uuid::Uuid = f
            .database
            .query_one(
                &Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("space_task"))
                    .and_where(Expr::col(Alias::new("random_id")).eq(random_id))
                    .to_owned(),
            )
            .await
            .unwrap()
            .unwrap()
            .try_get("", "id")
            .unwrap();
        let space = crate::pins::space_id(f).await;
        crate::pins::mark_content(
            f,
            space,
            Scope {
                kind: ScopeKind::Record,
                id: task_id,
            },
            ErasureCause::Deletion,
        )
        .await;
        let after_erase = history(&t.state, &t.sam, Some(3)).await;
        assert!(!after_erase.items[0].heading.has_failure);
    })
    .await;
}

#[tokio::test]
async fn history_keeps_closed_chapter_after_writes_with_frozen_clock() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        record(&t, &t.dana, "C-1", pass()).await;
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let before = serde_json::to_value(history(&t.state, &t.sam, Some(1)).await).unwrap();
        send_round(&t.state, &t.quill, "G-1", round_input("Revise the release"))
            .await
            .unwrap();
        record(&t, &t.quill, "C-1", pass()).await;
        let changes = GoalChanges {
            version: 1,
            checks: vec![GoalCheckChange {
                check: Some("C-1".into()),
                wording: Some("The release is usable offline".into()),
                ..GoalCheckChange::default()
            }],
            ..GoalChanges::default()
        };
        t.state
            .run_write(async |w| change_goal(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        plan(&t.state, &t.quill, Vec::new()).await;
        drop_key(&t.state, &f.person, "G-1").await;
        assert_eq!(
            serde_json::to_value(history(&t.state, &t.sam, Some(1)).await).unwrap(),
            before
        );
    })
    .await;
}

#[tokio::test]
async fn history_keeps_ahead_round_when_behind_server_drops_and_reopens() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let ahead_clock = clock();
        ahead_clock.advance(10);
        let ahead = f.state_with(Gates {
            clock: Some(ahead_clock),
            ..Gates::default()
        });
        send_round(&ahead, &t.quill, "G-1", round_input("The last round"))
            .await
            .unwrap();
        drop_key(&t.state, &f.person, "G-1").await;
        let closed = history(&t.state, &t.sam, Some(1)).await;
        let events = &closed.items[0].events;
        assert!(events.iter().any(|e| e.kind == "round"));
        assert!(events.iter().any(|e| e.kind == "dropped"));
        t.state
            .run_write(async |w| reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        let reopened = history(&t.state, &t.sam, None).await;
        assert_eq!(reopened.items[0].heading.number, 2);
        assert!(
            reopened.items[0]
                .events
                .iter()
                .any(|e| e.kind == "reopened")
        );
        assert_eq!(
            serde_json::to_value(&reopened.items[1]).unwrap(),
            serde_json::to_value(&closed.items[0]).unwrap()
        );
    })
    .await;
}

#[tokio::test]
async fn history_restores_early_closed_goal_and_pursuit_after_not_me() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![pass_fail("The release is usable")],
            (true, true),
        )
        .await;
        send(&r.state, &r.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let ahead_clock = clock();
        ahead_clock.advance(10);
        let ahead = f.state_with(Gates {
            clock: Some(ahead_clock),
            ..Gates::default()
        });
        send_round(
            &ahead,
            &r.quill,
            "G-1",
            round_input("After the early update"),
        )
        .await
        .unwrap();
        let (_, request, decision) =
            super::confirming::relay_confirm(&r, &r.juno, "Confirm G-1.").await;
        let ended = history(&r.state, &r.sam, Some(2)).await;
        assert_eq!(ended.items[0].heading.state, "closed");
        assert!(ended.items[0].events.iter().any(|e| e.kind == "round"));
        assert!(ended.items[0].events.iter().any(|e| e.kind == "achieved"));
        super::confirming::confirm_not_me(&r, &request, decision).await;
        let restored = history(&r.state, &r.sam, Some(2)).await;
        assert_eq!(restored.items[0].heading.state, "live");
        assert!(restored.items[0].events.iter().any(|e| e.kind == "round"));
        assert!(
            !restored.items[0]
                .events
                .iter()
                .any(|e| e.kind == "achieved")
        );
        assert_eq!(
            read(&r.state, &r.sam, "G-1")
                .await
                .pursuer
                .unwrap()
                .agent
                .name,
            "Quill"
        );
    })
    .await;
}

#[tokio::test]
async fn history_refuses_unknown_chapter_and_chapter_with_cursor() {
    databases(async |f| {
        f.space().await;
        f.state
            .run_write(async |w| set_goal(w, &f.person, SPACE, input()).await)
            .await
            .unwrap();
        for (chapter, cursor) in [(2, None), (1, Some(PageArgument::Text("cursor".into())))] {
            let error = get_goal_history(
                &f.state,
                &f.person,
                at("G-1"),
                GoalHistoryInput {
                    chapter: Some(PageArgument::Json(json!(chapter))),
                    cursor,
                    ..GoalHistoryInput::default()
                },
            )
            .await
            .unwrap_err();
            let problem = error.problem().unwrap();
            assert_eq!(problem.code.code, "validation.failed");
            assert!(error.to_string().contains("chapter"));
        }
    })
    .await;
}

#[tokio::test]
async fn history_keeps_unpursued_periods_inside_one_chapter() {
    databases(async |f| {
        let (state, clock) = super::updates::setup(f, "daily").await;
        release(&state, &f.agent, "G-1", "Waiting on budget")
            .await
            .unwrap();
        clock.advance(4 * 24 * 3600);
        tick(&state).await;
        let read = history(&state, &f.person, None).await;
        assert_eq!(read.items.len(), 1);
        assert_eq!(read.items[0].heading.state, "live");
    })
    .await;
}

async fn plan(state: &LibraryState, caller: &Caller, items: Vec<NewPlanItem>) {
    let input = NewPlanRevision::builder()
        .base(0)
        .reason("Adjust delivery")
        .items(items)
        .build();
    revise(state, caller, "G-1", input).await.unwrap();
}
