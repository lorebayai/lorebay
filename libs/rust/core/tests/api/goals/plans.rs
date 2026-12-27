use std::sync::Arc;

use lorebay_core::{
    AcceptTaskInput, ActorChannel, Caller, CancelTaskInput, CreatedTask, GoalError, GoalPlan,
    GoalPlanTaskRef, GoalVerdict, LibraryState, NewFinding, NewPlanItem, NewPlanMilestone,
    NewPlanRevision, NewRound, NewRoundUsed, NewTask, RecordedPlanRevision, RelaySignIn,
    RelayVendor, ReturnTaskInput, ReviewerRef, SpaceRole, TaskCancelCode, TaskCancelReason,
    TaskEnding, TaskFinishInput, TaskFlagKind, TaskReason, TaskResultDraft, TaskResultInput,
    TaskState, TaskTarget, accept_task, add_round, cancel_task, change_lapsed_claims, claim_task,
    create_task, finish_task, list_arrivals, plan_task, read_plan_revision, read_task,
    remove_agent, return_task, revise_plan,
};
use uuid::Uuid;

use super::findings::{Team, pass_fail, start, team};
use super::pursuit::{assert_refused, at, pursue_full, release};
use super::{databases, member};
use crate::declined_duplicates::RefuseReadTarget;
use crate::helpers::{Fixture, Gates, SPACE, TestCallerResolver, target, title};
use crate::isolation::other_tenant;
use crate::task_claims::seed_expired_pick_wait;

const EVIDENCE: &str = "https://ci.example.com/runs/4821";
const REVISES: &str = "Quill is working on G-1; only Quill revises its plan.";
const REVISES_TO_ANOTHER: &str =
    "sam's Quill is working on G-1; only sam's Quill revises its plan.";

fn task_at(key: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: Some(SPACE),
        task_id: key,
    }
}

fn new_item(
    title_text: &str,
    brief: &str,
    milestone: Option<&str>,
    blocked_by: Vec<&str>,
) -> NewPlanItem {
    NewPlanItem {
        title: Some(title_text.into()),
        brief: Some(brief.into()),
        milestone: milestone.map(str::to_owned),
        blocked_by: blocked_by.into_iter().map(str::to_owned).collect(),
        ..NewPlanItem::default()
    }
}

fn existing_item(task: &str, milestone: Option<&str>) -> NewPlanItem {
    NewPlanItem {
        task: Some(task.to_owned()),
        milestone: milestone.map(str::to_owned),
        ..NewPlanItem::default()
    }
}

async fn revise(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    input: NewPlanRevision,
) -> Result<RecordedPlanRevision, GoalError> {
    let (goal_id, id) = state
        .run_write(async |write| revise_plan(write, caller, at(goal), input.clone()).await)
        .await?;
    read_plan_revision(state, caller, &goal_id.to_string(), id).await
}

fn done_input(headline: &str, reviewer: Option<&str>) -> TaskFinishInput {
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some(headline.to_owned()))
            .build(),
    )
    .unwrap();
    TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(result))
        .review(reviewer.map(|_| true))
        .reviewer(reviewer.map(|id| ReviewerRef::Id(id.to_owned())))
        .build()
}

async fn claim(state: &LibraryState, agent: &Caller, key: &str) {
    state
        .run_write(async |w| claim_task(w, agent, task_at(key)).await)
        .await
        .unwrap();
}

async fn finish_done(
    state: &LibraryState,
    agent: &Caller,
    key: &str,
    headline: &str,
    reviewer: Option<&str>,
) {
    state
        .run_write(async |w| {
            finish_task(w, agent, task_at(key), done_input(headline, reviewer)).await
        })
        .await
        .unwrap();
}

pub(super) async fn work_done(state: &LibraryState, agent: &Caller, key: &str, headline: &str) {
    claim(state, agent, key).await;
    finish_done(state, agent, key, headline, None).await;
}

async fn plan_child(
    state: &LibraryState,
    agent: &Caller,
    parent_id: &str,
    name: &str,
) -> CreatedTask {
    state
        .run_write(async |w| {
            plan_task(
                w,
                agent,
                SPACE,
                parent_id,
                NewTask::builder().title(title(name)).build(),
            )
            .await
        })
        .await
        .unwrap()
}

async fn read_plan(state: &LibraryState, caller: &Caller, goal: &str) -> Option<GoalPlan> {
    pursue_full(state, caller, goal)
        .await
        .ok()
        .and_then(|p| p.plan)
}

#[tokio::test]
async fn first_plan_creates_milestones_tasks_and_blockers() {
    databases(async |f| {
        let t = team(f).await;
        start(
            f,
            &t,
            vec![pass_fail("Launch email sent"), pass_fail("Partner signed")],
        )
        .await;
        let rev = revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 0,
                reason: "Initial rollout".into(),
                round_cap: None,
                milestones: vec![NewPlanMilestone {
                    key: None,
                    name: "Launch".into(),
                    serves: vec!["C-1".into()],
                }],
                items: vec![
                    NewPlanItem {
                        for_person: Some("sam".into()),
                        serves: vec!["C-1".into()],
                        ..new_item(
                            "Draft email",
                            "Write launch announcement.",
                            Some("#1"),
                            vec![],
                        )
                    },
                    NewPlanItem {
                        verifies: vec!["C-1".into()],
                        ..new_item(
                            "Send email",
                            "Send approved announcement.",
                            None,
                            vec!["#1"],
                        )
                    },
                ],
            },
        )
        .await
        .unwrap();
        assert_first_plan_shape(&t, &rev).await;
    })
    .await;
}

async fn assert_first_plan_shape(t: &Team, rev: &RecordedPlanRevision) {
    assert_eq!(rev.plan.number, 1);
    assert_eq!(rev.say, "Plan rev 1 recorded · no round cap stated.");
    assert_eq!(rev.created.len(), 2);
    assert_eq!(rev.plan.milestones.len(), 1);
    assert_eq!(rev.plan.milestones[0].key, "M1");
    assert_eq!(rev.plan.items.len(), 2);
    assert_eq!(rev.plan.items[0].milestone.as_deref(), Some("M1"));
    assert_eq!(rev.plan.items[0].planned_by_words, "Planned by Quill");
    assert_eq!(rev.plan.items[1].verifies[0].key, "C-1");
    let first = read_task(&t.state, &t.sam, SPACE, &rev.created[0].key, None)
        .await
        .unwrap();
    let second = read_task(&t.state, &t.sam, SPACE, &rev.created[1].key, None)
        .await
        .unwrap();
    assert_eq!(first.task.state, TaskState::Planned);
    assert_eq!(second.task.blocked_by[0].key, first.task.key);
}

#[tokio::test]
async fn later_revision_diffs_moves_and_cancels_dropped_planned_children() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev1 = seed_three_item_plan(&t).await;
        let [t1, t2, t3] = [&rev1.created[0], &rev1.created[1], &rev1.created[2]];
        claim(&t.state, &harbor, &t3.key).await;
        let child = plan_child(&t.state, &harbor, &t3.task_id, "Sub").await;
        lapse_all(&t).await;
        let rev2 = revise(&t.state, &t.quill, "G-1", reorder_rev2(&t1.key, &t2.key))
            .await
            .unwrap();
        assert_eq!(rev2.diff.words, "+1 · 1 moved · 1 dropped");
        assert_eq!(rev2.say, "Plan rev 2 recorded · round cap 4.");
        assert_eq!(
            rev2.canceled
                .iter()
                .map(|r| r.key.as_str())
                .collect::<Vec<_>>(),
            vec![t3.key.as_str()]
        );
        for dropped in [t3.key.as_str(), child.key.as_str()] {
            let read = read_task(&t.state, &t.sam, SPACE, dropped, None)
                .await
                .unwrap();
            assert_eq!(read.task.state, TaskState::Canceled);
        }
    })
    .await;
}

#[tokio::test]
async fn revise_plan_keeps_drop_reason_when_dropped_child_precedes_its_parent() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev1 = seed_single_item_plan(&t, "Parent", "Do the parent.").await;
        let parent = &rev1.created[0];
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        claim(&t.state, &harbor, &parent.key).await;
        let child = plan_child(&t.state, &harbor, &parent.task_id, "Sub").await;
        lapse_all(&t).await;
        let child_item = NewPlanItem {
            brief: Some("Do the sub-task.".into()),
            ..existing_item(&child.key, None)
        };
        let mut rev = rev_with_items(vec![child_item, existing_item(&parent.key, None)]);
        rev.base = 1;
        revise(&t.state, &t.quill, "G-1", rev).await.unwrap();
        let mut rev = rev_with_items(vec![new_item("Other", "Other work.", None, vec![])]);
        rev.base = 2;
        let dropped = revise(&t.state, &t.quill, "G-1", rev).await.unwrap();
        assert_eq!(dropped.canceled.len(), 2);
        for key in [&child.key, &parent.key] {
            let read = read_task(&t.state, &t.sam, SPACE, key, None).await.unwrap();
            let reason = read.task.state_reason.as_deref();
            assert_eq!(reason, Some("dropped from sam's Quill's plan"), "{key}");
        }
    })
    .await;
}

fn reorder_rev2(k1: &str, k2: &str) -> NewPlanRevision {
    NewPlanRevision {
        base: 1,
        reason: "Reorder and trim".into(),
        round_cap: Some(4),
        milestones: vec![
            NewPlanMilestone {
                key: Some("M1".into()),
                name: "Phase 1".into(),
                serves: vec![],
            },
            NewPlanMilestone {
                key: Some("M2".into()),
                name: "Phase 2".into(),
                serves: vec![],
            },
        ],
        items: vec![
            existing_item(k1, Some("M1")),
            existing_item(k2, Some("M2")),
            new_item("Verify", "Verify rollout.", Some("M2"), vec![]),
        ],
    }
}

async fn seed_three_item_plan(t: &Team) -> RecordedPlanRevision {
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 0,
            reason: "Initial".into(),
            round_cap: None,
            milestones: vec![
                NewPlanMilestone {
                    key: None,
                    name: "Phase 1".into(),
                    serves: vec![],
                },
                NewPlanMilestone {
                    key: None,
                    name: "Phase 2".into(),
                    serves: vec![],
                },
            ],
            items: vec![
                new_item("Step A", "Do A.", Some("#1"), vec![]),
                new_item("Step B", "Do B.", Some("#1"), vec![]),
                new_item("Step C", "Do C.", Some("#2"), vec![]),
            ],
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn repair_item_follows_up_persists_across_revisions() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let orig = t
            .state
            .run_write(async |w| {
                create_task(
                    w,
                    &t.quill,
                    SPACE,
                    NewTask::builder().title(title("Old")).build(),
                )
                .await
            })
            .await
            .unwrap();
        let rev1 = revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 0,
                reason: "Fix old".into(),
                items: vec![NewPlanItem {
                    follows_up: Some(orig.key.clone()),
                    ..new_item("Repair", "Fix issue.", None, vec![])
                }],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let expected = format!("from {}", orig.key);
        assert_eq!(
            rev1.plan.items[0].follows_up_words.as_deref(),
            Some(expected.as_str())
        );
        let rev2 = revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 1,
                reason: "Keep repair".into(),
                items: vec![existing_item(&rev1.created[0].key, None)],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(
            rev2.plan.items[0].follows_up_words.as_deref(),
            Some(expected.as_str())
        );
    })
    .await;
}

async fn lapse_all(t: &Team) {
    t.clock.advance(25 * 3600);
    let mut after = None;
    while let Some(next) = t
        .state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
}

#[tokio::test]
async fn dropped_working_task_keeps_working_with_flag_until_restored_or_ended() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let mut seen = None;
        assert!(arrivals_on(&t.state, &harbor, &mut seen).await.is_empty());
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev1 = seed_single_item_plan(&t, "Draft", "Draft copy.").await;
        let key = &rev1.created[0].key;
        claim(&t.state, &harbor, key).await;
        let rev2 = revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 1,
                reason: "Trim".into(),
                items: vec![new_item("Other", "Other work.", None, vec![])],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_left_out_flag(&t, &harbor, &mut seen, key, &rev2.created[0].key).await;
        assert_flag_clears_on_restore_and_end(&t, &harbor, key, &rev2.created[0].key).await;
    })
    .await;
}

async fn assert_left_out_flag(
    t: &Team,
    harbor: &Caller,
    seen: &mut Option<String>,
    key: &str,
    other_key: &str,
) {
    let task = read_task(&t.state, harbor, SPACE, key, None).await.unwrap();
    assert_eq!(task.task.state, TaskState::Working);
    // Another person's agent is named with its person.
    assert!(
        task.task
            .flags
            .iter()
            .any(|fl| fl.kind == TaskFlagKind::NotInPlan
                && fl.words == "left out of sam's Quill's plan"),
        "{:?}",
        task.task.flags
    );
    let notes = arrivals_on(&t.state, harbor, seen).await;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].0, "not_in_plan");
    assert!(
        notes[0]
            .1
            .contains("left out of sam's Quill's plan for G-1"),
        "{notes:?}"
    );
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 2,
            reason: "Still omitted".into(),
            items: vec![existing_item(other_key, None)],
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(arrivals_on(&t.state, harbor, seen).await.is_empty());
}

async fn assert_flag_clears_on_restore_and_end(
    t: &Team,
    harbor: &Caller,
    key: &str,
    other_key: &str,
) {
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 3,
            reason: "Restore".into(),
            items: vec![existing_item(key, None)],
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let restored = read_task(&t.state, &t.sam, SPACE, key, None).await.unwrap();
    assert!(
        !restored
            .task
            .flags
            .iter()
            .any(|fl| fl.kind == TaskFlagKind::NotInPlan)
    );
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 4,
            reason: "Drop again".into(),
            items: vec![existing_item(other_key, None)],
            ..Default::default()
        },
    )
    .await
    .unwrap();
    finish_done(&t.state, harbor, key, "Done anyway", None).await;
    let ended = read_task(&t.state, &t.sam, SPACE, key, None).await.unwrap();
    assert!(
        !ended
            .task
            .flags
            .iter()
            .any(|fl| fl.kind == TaskFlagKind::NotInPlan)
    );
}

#[tokio::test]
async fn dropped_task_lapse_cancels_while_worker_child_returns_to_planned() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev1 = revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 0,
                reason: "Initial".into(),
                items: vec![
                    new_item("Draft", "Draft copy.", None, vec![]),
                    new_item("Keep", "Keep step.", None, vec![]),
                ],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        claim(&t.state, &harbor, &rev1.created[0].key).await;
        claim(&t.state, &harbor, &rev1.created[1].key).await;
        let child = plan_child(&t.state, &harbor, &rev1.created[1].task_id, "Worker child").await;
        claim(&t.state, &harbor, &child.key).await;
        revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 1,
                reason: "Drop draft".into(),
                items: vec![existing_item(&rev1.created[1].key, None)],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        lapse_all(&t).await;
        let dropped = read_task(&t.state, &t.sam, SPACE, &rev1.created[0].key, None)
            .await
            .unwrap();
        let retained = read_task(&t.state, &t.sam, SPACE, &child.key, None)
            .await
            .unwrap();
        assert_eq!(dropped.task.state, TaskState::Canceled);
        assert_eq!(
            dropped.task.state_reason.as_deref(),
            Some("dropped from sam's Quill's plan")
        );
        assert_eq!(retained.task.state, TaskState::Planned);
    })
    .await;
}

#[tokio::test]
async fn revise_plan_refuses_stale_base_and_unauthorized_callers() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 0,
                reason: "Initial".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let other_agent = f.agent_named(&t.dana, "Scout").await;
        let viewer = member(f, "pat", SpaceRole::Viewer).await;
        let outsider = other_tenant(f).await;
        for (caller, base, code, detail) in [
            (
                &t.quill,
                0_i64,
                "goal.plan_changed",
                "G-1's plan is rev 1 now",
            ),
            (&other_agent, 1, "goal.not_pursuer", REVISES_TO_ANOTHER),
            (&t.sam, 1, "goal.not_pursuer", REVISES),
            (&viewer, 1, "access.role_not_allowed", ""),
            (&outsider, 1, "not_found.generic", ""),
        ] {
            let err = revise(
                &t.state,
                caller,
                "G-1",
                NewPlanRevision {
                    base,
                    reason: "Attempt".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
            assert_refused::<()>(Err(err), code, detail);
        }
    })
    .await;
}

/// The fixture's state under a Host that refuses to let anyone read `task_id`.
fn hiding(f: &Fixture, task_id: &str) -> LibraryState {
    f.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_task",
            target: task_id.to_owned(),
            agent_only: false,
        })),
        ..Gates::default()
    })
}

#[tokio::test]
async fn revise_plan_refuses_blocker_its_caller_cannot_read() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev1 = seed_single_item_plan(&t, "Draft", "Draft copy.").await;
        let hidden = f.task("Hidden").await;
        let state = hiding(f, hidden.task_id.expose());
        let items = vec![
            existing_item(&rev1.created[0].key, None),
            new_item("Next", "Next work.", None, vec![&hidden.key]),
        ];
        let mut rev = rev_with_items(items);
        rev.base = 1;
        assert_refused(
            revise(&state, &t.quill, "G-1", rev).await,
            "validation.failed",
            "Name another task in this space.",
        );
    })
    .await;
}

#[tokio::test]
async fn pursue_goal_leaves_tasks_its_caller_cannot_read_out_of_plan() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let hidden = f.task("Hidden").await;
        let repair = NewPlanItem {
            follows_up: Some(hidden.key.clone()),
            ..new_item("Repair", "Fix issue.", None, vec![])
        };
        let other = new_item("Other", "Other work.", None, vec![]);
        let rev = revise(
            &t.state,
            &t.quill,
            "G-1",
            rev_with_items(vec![repair, other]),
        )
        .await
        .unwrap();
        let plan = read_plan(&hiding(f, hidden.task_id.expose()), &t.quill, "G-1").await;
        assert_eq!(plan.unwrap().items[0].follows_up_words, None);
        let plan = read_plan(&hiding(f, &rev.created[0].task_id), &t.quill, "G-1").await;
        let keys: Vec<_> = plan.unwrap().items.into_iter().map(|i| i.key).collect();
        assert_eq!(keys, vec![rev.created[1].key.clone()]);
    })
    .await;
}

#[tokio::test]
async fn list_arrivals_hides_plan_result_of_task_its_caller_cannot_read() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let mut seen = None;
        arrivals_on(&t.state, &t.quill, &mut seen).await;
        let rev = seed_single_item_plan(&t, "Draft", "Draft copy.").await;
        work_done(&t.state, &harbor, &rev.created[0].key, "Drafted").await;
        let state = hiding(f, &rev.created[0].task_id);
        let kinds = arrivals_on(&state, &t.quill, &mut seen.clone()).await;
        assert!(
            kinds.iter().all(|(kind, _)| kind != "plan_result"),
            "{kinds:?}"
        );
        let kinds = arrivals_on(&t.state, &t.quill, &mut seen).await;
        assert!(
            kinds.iter().any(|(kind, _)| kind == "plan_result"),
            "{kinds:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn list_arrivals_hides_left_out_task_its_reader_cannot_read() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let mut seen = None;
        arrivals_on(&t.state, &harbor, &mut seen).await;
        let rev = seed_single_item_plan(&t, "Draft", "Draft copy.").await;
        claim(&t.state, &harbor, &rev.created[0].key).await;
        let mut drop_all = rev_with_items(Vec::new());
        drop_all.base = 1;
        revise(&t.state, &t.quill, "G-1", drop_all).await.unwrap();
        let state = hiding(f, &rev.created[0].task_id);
        let heard = arrivals_on(&state, &harbor, &mut seen.clone()).await;
        assert!(heard.iter().all(|(k, _)| k != "not_in_plan"), "{heard:?}");
        let heard = arrivals_on(&t.state, &harbor, &mut seen).await;
        assert!(heard.iter().any(|(k, _)| k == "not_in_plan"), "{heard:?}");
    })
    .await;
}

#[tokio::test]
async fn list_arrivals_hides_pursuer_verdicts_of_task_its_reader_cannot_read() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let items = vec![
            new_item("Part A", "B.", None, vec![]),
            new_item("Part B", "B.", None, vec![]),
        ];
        let rev = revise(&t.state, &t.quill, "G-1", rev_with_items(items))
            .await
            .unwrap();
        for task in &rev.created {
            claim(&t.state, &harbor, &task.key).await;
            let reviewer = Some(t.ana.person_id());
            finish_done(&t.state, &harbor, &task.key, "Done", reviewer).await;
        }
        let mut seen = None;
        arrivals_on(&t.state, &t.quill, &mut seen).await;
        let keys = (rev.created[0].key.as_str(), rev.created[1].key.as_str());
        accept_and_relay_return(&t, &t.state, &t.ana, keys).await;
        for (task, kind) in rev.created.iter().zip(["acceptance", "return"]) {
            let state = hiding(f, &task.task_id);
            let heard = arrivals_on(&state, &t.quill, &mut seen.clone()).await;
            assert!(heard.iter().all(|(k, _)| k != kind), "{heard:?}");
            let heard = arrivals_on(&t.state, &t.quill, &mut seen.clone()).await;
            assert!(heard.iter().any(|(k, _)| k == kind), "{heard:?}");
        }
    })
    .await;
}

#[tokio::test]
async fn pursuer_hears_direct_cancel_of_plan_task_once() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let (mut quill_seen, mut harbor_seen) = (None, None);
        arrivals_on(&t.state, &t.quill, &mut quill_seen).await;
        arrivals_on(&t.state, &harbor, &mut harbor_seen).await;
        let names = ["Unclaimed", "Quill's", "Harbor's", "Dropped by Harbor"];
        let items = names
            .map(|name| new_item(name, "B.", None, vec![]))
            .to_vec();
        let rev = revise(&t.state, &t.quill, "G-1", rev_with_items(items))
            .await
            .unwrap();
        let [unclaimed, own, held, by_agent] = [0, 1, 2, 3].map(|i| rev.created[i].key.as_str());
        claim(&t.state, &harbor, by_agent).await;
        cancel(&t.state, &harbor, by_agent).await;
        // A person cancels only what looks abandoned: a day unstarted, or a lapsed claim.
        t.clock.advance(25 * 3600);
        claim(&t.state, &t.quill, own).await;
        claim(&t.state, &harbor, held).await;
        t.clock.advance(3600);
        for key in [unclaimed, own, held] {
            cancel(&t.state, &f.person, key).await;
        }
        let hidden = hiding(f, &rev.created[0].task_id);
        let heard = arrivals_on(&hidden, &t.quill, &mut quill_seen.clone()).await;
        assert_eq!(notes_of(&heard, unclaimed), 0, "{heard:?}");
        let heard = arrivals_on(&t.state, &t.quill, &mut quill_seen).await;
        let counts = [unclaimed, own, held, by_agent].map(|key| notes_of(&heard, key));
        assert_eq!(counts, [1, 1, 1, 1], "{heard:?}");
        let heard = arrivals_on(&t.state, &harbor, &mut harbor_seen).await;
        assert_eq!(notes_of(&heard, held), 1, "{heard:?}");
    })
    .await;
}

async fn cancel(state: &LibraryState, caller: &Caller, key: &str) {
    let reason = TaskReason::try_from("Superseded".to_owned()).unwrap();
    let reason = if caller.is_agent() {
        TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: reason,
            of: None,
        }
    } else {
        TaskCancelReason::Person(reason)
    };
    let input = CancelTaskInput::builder()
        .reason(reason)
        .confirm(true)
        .build();
    state
        .run_write(async |w| cancel_task(w, caller, task_at(key), input.clone()).await)
        .await
        .unwrap();
}

fn notes_of(heard: &[(String, String)], key: &str) -> usize {
    heard
        .iter()
        .filter(|(kind, words)| kind == "cancellation" && words.starts_with(&format!("{key} ")))
        .count()
}

#[tokio::test]
async fn revise_plan_refuses_invalid_inputs_by_field() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let g2_task = seed_second_goal_task(&t).await;
        for (label, input, field) in invalid_plan_cases(&g2_task.key) {
            let err = revise(&t.state, &t.quill, "G-1", input).await.unwrap_err();
            let problem = err.problem().unwrap();
            assert_eq!(problem.code.code, "validation.failed", "{label}: {err:?}");
            assert_eq!(problem.errors[0].field, field, "{label}");
        }
    })
    .await;
}

fn rev_with_items(items: Vec<NewPlanItem>) -> NewPlanRevision {
    NewPlanRevision {
        base: 0,
        reason: "R".into(),
        items,
        ..Default::default()
    }
}

fn invalid_plan_cases(g2_key: &str) -> Vec<(&'static str, NewPlanRevision, &'static str)> {
    let too_many_items = (0..201)
        .map(|i| new_item(&format!("T {i}"), "Brief.", None, vec![]))
        .collect();
    let too_many_ms = (0..51)
        .map(|i| NewPlanMilestone {
            key: None,
            name: format!("M {i}"),
            serves: vec![],
        })
        .collect();
    let mut cases = invalid_item_cases(g2_key);
    let negative_base = NewPlanRevision {
        base: -1,
        reason: "R".into(),
        ..Default::default()
    };
    cases.push(("negative base", negative_base, "base"));
    cases.push(("201 items", rev_with_items(too_many_items), "items"));
    cases.push((
        "51 milestones",
        NewPlanRevision {
            base: 0,
            reason: "R".into(),
            milestones: too_many_ms,
            ..Default::default()
        },
        "milestones",
    ));
    cases
}

fn invalid_item_cases(g2_key: &str) -> Vec<(&'static str, NewPlanRevision, &'static str)> {
    let no_reason = NewPlanRevision {
        base: 0,
        reason: "   ".into(),
        ..Default::default()
    };
    let no_brief = rev_with_items(vec![NewPlanItem {
        title: Some("T".into()),
        ..Default::default()
    }]);
    let bad_blocker = rev_with_items(vec![
        new_item("A", "B.", None, vec!["#2"]),
        new_item("B", "B.", None, vec![]),
    ]);
    let bad_check = rev_with_items(vec![NewPlanItem {
        serves: vec!["C-99".into()],
        ..new_item("T", "B.", None, vec![])
    }]);
    vec![
        ("empty reason", no_reason, "reason"),
        ("no brief", no_brief, "items.0.brief"),
        (
            "long brief",
            rev_with_items(vec![new_item("T", &"x".repeat(4001), None, vec![])]),
            "items.0.brief",
        ),
        (
            "other goal task",
            rev_with_items(vec![existing_item(g2_key, None)]),
            "items.0.task",
        ),
        (
            "self blocker",
            rev_with_items(vec![new_item("T", "B.", None, vec!["#1"])]),
            "items.0.blocked_by",
        ),
        ("later blocker", bad_blocker, "items.0.blocked_by"),
        (
            "missing milestone",
            rev_with_items(vec![new_item("T", "B.", Some("M99"), vec![])]),
            "items.0.milestone",
        ),
        ("missing check", bad_check, "items.0.serves"),
    ]
}

#[tokio::test]
async fn pursue_goal_shows_plan_task_working_after_its_wait_expired() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev = seed_single_item_plan(&t, "Draft", "Draft copy.").await;
        claim(&t.state, &t.quill, &rev.created[0].key).await;
        seed_expired_pick_wait(&t.state, f, &t.quill, &rev.created[0].task_id).await;
        let plan = read_plan(&t.state, &t.quill, "G-1").await;
        assert_eq!(plan.unwrap().items[0].state, TaskState::Working);
    })
    .await;
}

#[tokio::test]
async fn revise_plan_counts_moves_and_drops_after_empty_first_revision() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let empty = rev_with_items(Vec::new());
        revise(&t.state, &t.quill, "G-1", empty).await.unwrap();
        let mut rev = rev_with_items(vec![new_item("Draft", "Draft copy.", None, vec![])]);
        rev.base = 1;
        let recorded = revise(&t.state, &t.quill, "G-1", rev).await.unwrap();
        assert_eq!(recorded.diff.words, "+1 · 0 moved · 0 dropped");
    })
    .await;
}

async fn seed_second_goal_task(t: &Team) -> CreatedTask {
    t.state
        .run_write(async |w| lorebay_core::set_goal(w, &t.sam, SPACE, super::input()).await)
        .await
        .unwrap();
    let item = NewTask::builder()
        .title(title("Other goal task"))
        .goal(Some("G-2".to_owned()))
        .build();
    t.state
        .run_write(async |w| create_task(w, &t.quill, SPACE, item).await)
        .await
        .unwrap()
}

#[tokio::test]
async fn progress_counts_accepted_and_used_including_existing_started_task_until_restarted() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let started_existing = t
            .state
            .run_write(async |w| {
                create_task(
                    w,
                    &harbor,
                    SPACE,
                    NewTask::builder()
                        .title(title("Existing started"))
                        .goal(Some("G-1".to_owned()))
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        claim(&t.state, &harbor, &started_existing.key).await;
        let rev1 = revise(
            &t.state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 0,
                reason: "Initial".into(),
                items: vec![
                    new_item("Unreviewed", "B.", None, vec![]),
                    new_item("Accepted", "B.", None, vec![]),
                    new_item("Used", "B.", None, vec![]),
                    NewPlanItem {
                        brief: Some("Finish existing task.".into()),
                        ..existing_item(&started_existing.key, None)
                    },
                ],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        finish_progress_tasks(&t, &harbor, &rev1, &started_existing).await;
        assert_progress_round_and_restart(&t, &harbor, &rev1.created[2].key, &started_existing)
            .await;
    })
    .await;
}

async fn finish_progress_tasks(
    t: &Team,
    harbor: &Caller,
    rev1: &RecordedPlanRevision,
    started_existing: &CreatedTask,
) {
    let [u_key, acc_key, used_key] = [
        &rev1.created[0].key,
        &rev1.created[1].key,
        &rev1.created[2].key,
    ];
    work_done(&t.state, harbor, u_key, "Unreviewed v1").await;
    claim(&t.state, harbor, acc_key).await;
    finish_done(
        &t.state,
        harbor,
        acc_key,
        "Accepted v1",
        Some(t.ana.person_id()),
    )
    .await;
    let acc = AcceptTaskInput::builder().version(1).build();
    t.state
        .run_write(async |w| accept_task(w, &t.ana, task_at(acc_key), acc.clone()).await)
        .await
        .unwrap();
    work_done(&t.state, harbor, used_key, "Used v1").await;
    finish_done(
        &t.state,
        harbor,
        &started_existing.key,
        "Existing v1",
        Some(t.ana.person_id()),
    )
    .await;
    let rev2_items = vec![
        existing_item(u_key, None),
        existing_item(acc_key, None),
        existing_item(used_key, None),
        existing_item(&started_existing.key, None),
        new_item("Extra", "B.", None, vec![]),
    ];
    let rev2 = revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 1,
            reason: "Add discovered".into(),
            items: rev2_items,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            rev2.plan.done_count,
            rev2.plan.total_count,
            rev2.plan.discovered_count
        ),
        (1, 5, 1)
    );
}

async fn assert_progress_round_and_restart(
    t: &Team,
    harbor: &Caller,
    used_key: &str,
    started_existing: &CreatedTask,
) {
    let round = NewRound {
        spend: None,
        headline: "Use finished tasks".into(),
        used: vec![
            NewRoundUsed {
                task: used_key.to_owned(),
                version: 1,
            },
            NewRoundUsed {
                task: started_existing.key.clone(),
                version: 1,
            },
        ],
        ..Default::default()
    };
    t.state
        .run_write(async |w| add_round(w, &t.quill, at("G-1"), round.clone()).await)
        .await
        .unwrap();
    let ret = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Needs recheck".to_owned()).unwrap())
        .build();
    t.state
        .run_write(async |w| return_task(w, &t.ana, target(started_existing), ret).await)
        .await
        .unwrap();
    release(&t.state, &t.quill, "G-1", "Check progress")
        .await
        .unwrap();
    let pursued = pursue_full(&t.state, &t.quill, "G-1").await.unwrap();
    assert_eq!(pursued.plan.as_ref().unwrap().done_count, 3);
    claim(&t.state, harbor, &started_existing.key).await;
    assert_eq!(
        read_plan(&t.state, &t.quill, "G-1")
            .await
            .map(|p| p.done_count),
        Some(2)
    );
}

#[tokio::test]
async fn serving_rule_makes_verifier_who_worked_serving_task_a_claim() {
    databases(async |f| {
        let t = team(f).await;
        let scout = f.agent_named(&t.dana, "Scout").await;
        start(
            f,
            &t,
            vec![pass_fail("Launch email sent"), pass_fail("Partner signed")],
        )
        .await;
        let items = vec![
            NewPlanItem {
                serves: vec!["C-1".into()],
                ..new_item("Build C1", "Build it.", None, vec![])
            },
            NewPlanItem {
                verifies: vec!["C-2".into()],
                ..new_item("Check C2", "Check it.", None, vec![])
            },
        ];
        let rev1 = revise(&t.state, &t.quill, "G-1", rev_with_items(items))
            .await
            .unwrap();
        work_done(&t.state, &scout, &rev1.created[0].key, "Built C1").await;
        work_done(&t.state, &scout, &rev1.created[1].key, "Checked C2").await;
        assert_serving_claim_vs_independent(&t, &scout, &rev1.created[0].key).await;
        assert_serving_claim_hides_task(f, &scout, &rev1.created[0]).await;
    })
    .await;
}

async fn assert_serving_claim_vs_independent(t: &Team, scout: &Caller, serving_key: &str) {
    t.state
        .run_write(async |w| lorebay_core::join_goal(w, scout, at("G-1")).await)
        .await
        .unwrap();
    let pass = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some(EVIDENCE.into()),
        wording_version: Some(1),
        ..Default::default()
    };
    let f1 = t
        .state
        .run_write(async |w| {
            lorebay_core::add_finding(w, scout, at("G-1"), "C-1", pass.clone()).await
        })
        .await
        .unwrap();
    assert!(!f1.finding.independent);
    assert!(
        f1.say
            .contains(&format!("Scout worked {serving_key}, which serves C-1")),
        "{}",
        f1.say
    );
    let f2 = t
        .state
        .run_write(async |w| lorebay_core::add_finding(w, scout, at("G-1"), "C-2", pass).await)
        .await
        .unwrap();
    assert!(f2.finding.independent);
}

async fn assert_serving_claim_hides_task(f: &Fixture, scout: &Caller, serving: &GoalPlanTaskRef) {
    let pass = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some(EVIDENCE.into()),
        wording_version: Some(1),
        ..Default::default()
    };
    let finding = hiding(f, &serving.task_id)
        .run_write(async |w| lorebay_core::add_finding(w, scout, at("G-1"), "C-1", pass).await)
        .await
        .unwrap();
    assert!(!finding.finding.independent);
    assert!(!finding.say.contains(&serving.key), "{}", finding.say);
}

async fn seed_single_item_plan(t: &Team, name: &str, brief: &str) -> RecordedPlanRevision {
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 0,
            reason: "Initial".into(),
            items: vec![new_item(name, brief, None, vec![])],
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn takeover_pursuer_receives_handover_until_first_round_and_inherited_result() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let ledger = f.agent_named(&t.ana, "Ledger").await;
        let mut seen = None;
        assert!(arrivals_on(&t.state, &ledger, &mut seen).await.is_empty());
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev1 = seed_single_item_plan(&t, "Draft", "Draft email.").await;
        claim(&t.state, &harbor, &rev1.created[0].key).await;
        release(&t.state, &t.quill, "G-1", "Hand off")
            .await
            .unwrap();
        let taken = pursue_full(&t.state, &ledger, "G-1").await.unwrap();
        assert_takeover_planner_attribution(&t, &taken, rev1.plan.id).await;
        finish_done(&t.state, &harbor, &rev1.created[0].key, "Draft v1", None).await;
        let got = arrivals_on(&t.state, &ledger, &mut seen).await;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "plan_result");
        assert!(got[0].1.contains("is done: 'Draft v1'"), "{got:?}");
        let round = NewRound {
            spend: None,
            headline: "Read back plan".into(),
            plan_read_back: Some("Taking over G-1 to complete draft.".into()),
            ..Default::default()
        };
        t.state
            .run_write(async |w| add_round(w, &ledger, at("G-1"), round.clone()).await)
            .await
            .unwrap();
        assert!(
            pursue_full(&t.state, &ledger, "G-1")
                .await
                .unwrap()
                .say
                .is_none()
        );
    })
    .await;
}

async fn assert_takeover_planner_attribution(
    t: &Team,
    taken: &lorebay_core::PursuedGoal,
    plan_id: Uuid,
) {
    assert_eq!(
        taken.say.as_deref(),
        Some(
            "You took over G-1 from sam's Quill. Read back its plan in one line in your next round."
        )
    );
    let item = &taken.plan.as_ref().unwrap().items[0];
    assert_eq!(item.planned_by_words, "Planned by sam's Quill");
    assert_eq!(item.planned_by_sponsor.name, "sam");
    let person_read = read_plan_revision(&t.state, &t.ana, &taken.goal.id.to_string(), plan_id)
        .await
        .unwrap();
    let person_item = &person_read.plan.items[0];
    assert_eq!(person_item.planned_by.name, "Quill");
    assert_eq!(person_item.planned_by_sponsor.name, "sam");
    assert_eq!(person_item.planned_by_words, "Planned by sam's Quill");
}

fn relay_caller(f: &Fixture) -> (LibraryState, Caller) {
    let resolver = Arc::new(TestCallerResolver::default());
    let sign_in_id = Uuid::now_v7().to_string();
    resolver.set_relay_sign_in(
        &sign_in_id,
        RelaySignIn {
            posts: false,
            unattended: false,
            tool_name: "Juno".into(),
            tool_version: None,
            vendor: RelayVendor {
                code: None,
                name: "Juno".into(),
                strength: "self_described".into(),
            },
        },
    );
    let state = f.state_with(Gates {
        caller: Some(resolver),
        ..Gates::default()
    });
    let relayer = Caller {
        agent_sign_in_id: Some(sign_in_id),
        channel: Some(ActorChannel::Mcp),
        ..f.agent.clone()
    };
    (state, relayer)
}

#[tokio::test]
async fn pursuer_hears_accepted_and_returned_under_plan_including_own_relayed_return() {
    databases(async |f| {
        let t = team(f).await;
        let (relay_state, relayer) = relay_caller(f);
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let mut seen = None;
        assert!(arrivals_on(&t.state, &t.quill, &mut seen).await.is_empty());
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let items = vec![
            new_item("Part A", "B.", None, vec![]),
            new_item("Part B", "B.", None, vec![]),
        ];
        let rev1 = revise(&t.state, &t.quill, "G-1", rev_with_items(items))
            .await
            .unwrap();
        claim(&t.state, &harbor, &rev1.created[0].key).await;
        finish_done(
            &t.state,
            &harbor,
            &rev1.created[0].key,
            "Part 0",
            Some(t.ana.person_id()),
        )
        .await;
        claim(&relay_state, &relayer, &rev1.created[1].key).await;
        finish_done(
            &relay_state,
            &relayer,
            &rev1.created[1].key,
            "Part 1",
            Some(f.person.person_id()),
        )
        .await;
        accept_and_relay_return(
            &t,
            &relay_state,
            &relayer,
            (&rev1.created[0].key, &rev1.created[1].key),
        )
        .await;
        let heard = arrivals_on(&t.state, &t.quill, &mut seen).await;
        let kinds: Vec<_> = heard.iter().map(|(k, _)| k.as_str()).collect();
        assert!(
            kinds.contains(&"acceptance") && kinds.contains(&"return"),
            "{heard:?}"
        );
    })
    .await;
}

async fn accept_and_relay_return(
    t: &Team,
    relay_state: &LibraryState,
    relayer: &Caller,
    (acc_key, ret_key): (&str, &str),
) {
    let acc = AcceptTaskInput::builder().version(1).build();
    t.state
        .run_write(async |w| accept_task(w, &t.ana, task_at(acc_key), acc.clone()).await)
        .await
        .unwrap();
    let ret = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Add figures".to_owned()).unwrap())
        .review_revision(0)
        .quote(
            relayer
                .is_agent()
                .then(|| "Add the missing figures before shipping.".to_owned()),
        )
        .build();
    relay_state
        .run_write(async |w| return_task(w, relayer, task_at(ret_key), ret.clone()).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn pursuer_hears_planned_task_canceled_by_cascade_and_departure() {
    databases(async |f| {
        let t = team(f).await;
        let harbor = f.agent_named(&t.dana, "Harbor").await;
        let mut seen = None;
        assert!(arrivals_on(&t.state, &t.quill, &mut seen).await.is_empty());
        start(f, &t, vec![pass_fail("Launch email sent")]).await;
        let rev0 = seed_single_item_plan(&t, "Parent", "B.").await;
        let parent_key = &rev0.created[0].key;
        claim(&t.state, &harbor, parent_key).await;
        let child = plan_child(&t.state, &harbor, &rev0.created[0].task_id, "Child").await;
        lapse_all(&t).await;
        t.clock.advance(25 * 3600);
        let dep_started = t
            .state
            .run_write(async |w| {
                create_task(
                    w,
                    &harbor,
                    SPACE,
                    NewTask::builder()
                        .title(title("Harbor started"))
                        .goal(Some("G-1".to_owned()))
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        revise_and_trigger_cancellations(
            f,
            &t,
            &harbor,
            &mut seen,
            (parent_key, &child.key, &dep_started.key),
        )
        .await;
    })
    .await;
}

async fn revise_and_trigger_cancellations(
    f: &Fixture,
    t: &Team,
    harbor: &Caller,
    seen: &mut Option<String>,
    (parent_key, child_key, dep_key): (&str, &str, &str),
) {
    let items = vec![
        existing_item(parent_key, None),
        NewPlanItem {
            brief: Some("Child brief.".into()),
            ..existing_item(child_key, None)
        },
        NewPlanItem {
            brief: Some("Dep task brief.".into()),
            ..existing_item(dep_key, None)
        },
    ];
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision {
            base: 1,
            reason: "Cascade and departure".into(),
            items,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let cancel = CancelTaskInput::builder()
        .reason(TaskCancelReason::Person(
            TaskReason::try_from("Superseded".to_owned()).unwrap(),
        ))
        .confirm(true)
        .build();
    t.state
        .run_write(async |w| cancel_task(w, &f.person, task_at(parent_key), cancel.clone()).await)
        .await
        .unwrap();
    remove_agent(&t.state, &t.dana, SPACE, harbor.agent().unwrap(), true)
        .await
        .unwrap();
    let heard = arrivals_on(&t.state, &t.quill, seen).await;
    let canceled_notes: Vec<_> = heard.iter().filter(|(k, _)| k == "cancellation").collect();
    assert!(
        canceled_notes.iter().any(|(_, w)| w.contains(child_key)),
        "{heard:?}"
    );
    assert!(
        canceled_notes.iter().any(|(_, w)| w.contains(dep_key)),
        "{heard:?}"
    );
}

async fn arrivals_on(
    state: &LibraryState,
    agent: &Caller,
    seen: &mut Option<String>,
) -> Vec<(String, String)> {
    let page = list_arrivals(state, agent, seen.as_deref()).await.unwrap();
    if let Some(last) = page.items.last() {
        *seen = Some(last.id.clone());
    }
    page.items
        .into_iter()
        .map(|item| (item.kind, item.words.unwrap_or_default()))
        .collect()
}

#[tokio::test]
async fn revise_plan_keeps_unchanged_milestone_after_title_limit_drops() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Done")]).await;
        let names = ["a".repeat(150), "b".repeat(150)];
        let plan = NewPlanRevision {
            reason: "First plan".into(),
            milestones: names
                .iter()
                .map(|name| NewPlanMilestone {
                    name: name.clone(),
                    serves: vec!["C-1".into()],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        revise(&t.state, &t.quill, "G-1", plan).await.unwrap();
        let state = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            texts: Some(lorebay_core::TextSettings {
                title: 20,
                reason: 200,
                ..Default::default()
            }),
            ..Default::default()
        });
        let changed = revise(
            &state,
            &t.quill,
            "G-1",
            NewPlanRevision {
                base: 1,
                reason: "Rename first milestone".into(),
                milestones: vec![
                    NewPlanMilestone {
                        key: Some("M1".into()),
                        name: "Changed".into(),
                        serves: vec!["C-1".into()],
                    },
                    NewPlanMilestone {
                        key: Some("M2".into()),
                        name: names[1].clone(),
                        serves: vec!["C-1".into()],
                    },
                ],
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(changed.plan.milestones[0].name, "Changed");
        assert_eq!(changed.plan.milestones[1].name, names[1]);
    })
    .await;
}
