use std::sync::Arc;

use lorebay_core::{
    AcceptTaskInput, Caller, CreatedTask, GoalError, GoalPlan, LibraryState, NewPlanItem,
    NewPlanMilestone, NewPlanRevision, NewTask, RecordedPlanRevision, ReturnTaskInput, ReviewerRef,
    SpaceRole, TaskEnding, TaskFinishInput, TaskReason, TaskResultDraft, TaskResultInput,
    TaskState, TaskTarget, accept_task, change_lapsed_claims, claim_task, finish_task,
    list_arrivals, plan_task, read_plan_revision, read_task, return_task, revise_plan,
};

use super::findings::{Team, pass_fail, start, team};
use super::pursuit::{assert_refused, at, pursue_full};
use super::{databases, member};
use crate::declined_duplicates::RefuseReadTarget;
use crate::helpers::{Fixture, Gates, SPACE, title};
use crate::isolation::other_tenant;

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

pub(super) async fn revise(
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
                addresses: None,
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

fn reorder_rev2(k1: &str, k2: &str) -> NewPlanRevision {
    NewPlanRevision {
        base: 1,
        reason: "Reorder and trim".into(),
        round_cap: Some(4),
        addresses: None,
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
            addresses: None,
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

fn rev_with_items(items: Vec<NewPlanItem>) -> NewPlanRevision {
    NewPlanRevision {
        base: 0,
        reason: "R".into(),
        items,
        ..Default::default()
    }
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
