use crate::catch_up::shared_channel_state;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;

use lorebay_core::{
    ActorChannel, AllowAll, Allowance, AskedRequest, CallContext, CallOperation, CallTarget,
    Caller, CallerPolicy, CreatedTask, GoalDecline, GoalDrop, GoalError, GoalState, GoalWrite,
    LibraryState, NewSpace, NewTask, PageOptions, PersonRequestStatus, REQUEST_WITHDRAWN, Refusal,
    RefusalKind, RemovalConfirmation, SpaceRole, TASK_CANCELED, TargetKind, Task, TaskChanges,
    TaskEnding, TaskError, TaskFailureInput, TaskFinishInput, TaskFlagKind, TaskGoalChange,
    TaskGroup, TaskGroupQuery, TaskGroups, TaskOffering, TaskReason, TaskResultDraft,
    TaskResultInput, TaskSettings, TaskState, answer_request, ask_question, change_lapsed_claims,
    change_task, claim_task, create_space, create_task, decline_goal, deliver_ordinary_arrivals,
    drop_goal, finish_task, get_goal, list_arrivals, list_namespace_tasks, list_task_groups,
    plan_task, read_person_request, read_task,
};
use lorebay_messages::Message;
use serde_json::{Value, json};

use crate::request_reads::RequestReadExt;

use super::{databases, input, member, set};
use crate::helpers::{
    Fixture, Gates, SPACE, confirm_drop_goal, filters, page, target, title, wait_for_events,
};
use crate::task_claims::StepClock;

fn new_task(name: &str, goal: Option<&str>) -> NewTask {
    NewTask::builder()
        .title(title(name))
        .goal(goal.map(str::to_owned))
        .build()
}

async fn try_start(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    name: &str,
    goal: Option<&str>,
) -> Result<CreatedTask, TaskError> {
    state
        .run_write(async |w| create_task(w, caller, space, new_task(name, goal)).await)
        .await
}

pub(super) async fn start(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    name: &str,
    goal: Option<&str>,
) -> CreatedTask {
    try_start(state, caller, space, name, goal).await.unwrap()
}

pub(super) async fn try_plan(
    state: &LibraryState,
    (caller, space): (&Caller, &str),
    parent: &str,
    name: &str,
    goal: Option<&str>,
) -> Result<CreatedTask, TaskError> {
    state
        .run_write(async |w| plan_task(w, caller, space, parent, new_task(name, goal)).await)
        .await
}

/// Plans a child that its parent also blocks.
async fn plan_blocked_child(
    state: &LibraryState,
    planner: &Caller,
    parent: &CreatedTask,
) -> CreatedTask {
    let child = NewTask::builder()
        .title(title("Blocked child"))
        .blocked_by(vec![parent.key.clone()])
        .build();
    state
        .run_write(async |w| {
            plan_task(w, planner, SPACE, parent.task_id.expose(), child.clone()).await
        })
        .await
        .unwrap()
}

async fn read_t(state: &LibraryState, caller: &Caller, space: &str, key: &str) -> Task {
    read_task(state, caller, space, key, None)
        .await
        .unwrap()
        .task
}

async fn fail_task(state: &LibraryState, caller: &Caller, task: &CreatedTask) {
    let fail = TaskFailureInput::builder()
        .reason(TaskReason::try_from("Done planning".to_owned()).unwrap())
        .build();
    let input = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(fail))
        .build();
    state
        .run_write(async |w| finish_task(w, caller, target(task), input).await)
        .await
        .unwrap();
}

async fn drop_g(
    state: &LibraryState,
    caller: &Caller,
    (space, goal): (&str, &str),
    (reason, confirm): (&str, bool),
) -> Result<GoalWrite, GoalError> {
    let input = GoalDrop {
        reason: reason.into(),
        confirm: RemovalConfirmation::Preview,
        revision: None,
    };
    if confirm {
        confirm_drop_goal(state, caller, space, goal, input).await
    } else {
        state
            .run_write(async |w| drop_goal(w, caller, space, goal, input).await)
            .await
    }
}

pub(super) async fn ask(
    state: &LibraryState,
    (caller, to): (&Caller, &Caller),
    task: &CreatedTask,
    (question, options, wait): (&str, Option<Value>, bool),
) -> AskedRequest {
    let mut body =
        json!({"to": to.person_id(), "task_id": task.task_id, "question": question, "wait": wait});
    if let Some(options) = options {
        body["options"] = options;
    }
    state
        .run_write(async |w| {
            ask_question(
                w,
                caller,
                SPACE,
                serde_json::from_value(body).map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await
        .unwrap()
}

async fn list_g(
    state: &LibraryState,
    (caller, space): (&Caller, &str),
    (goal, task_state): (Option<&str>, Option<TaskState>),
    (page_size, cursor): (u64, Option<String>),
) -> Result<TaskGroups, TaskError> {
    let mut filter = filters(None);
    (filter.state, filter.goal) = (task_state, goal.map(str::to_owned));
    list_task_groups(
        state,
        caller,
        space,
        PageOptions { page_size, cursor },
        TaskGroupQuery {
            filters: filter,
            group: None,
            without_prompt: false,
        },
    )
    .await
}

async fn goal_keys(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    goal: Option<&str>,
    task_state: Option<TaskState>,
) -> Vec<String> {
    list_g(state, (caller, space), (goal, task_state), (100, None))
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.key)
        .collect()
}

#[tokio::test]
async fn start_task_files_under_a_goal_and_lists_by_goal() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let t1 = start(&f.state, &f.agent, SPACE, "Filed work", Some("G-1")).await;
        let t2 = start(&f.state, &f.agent, SPACE, "Unfiled work", None).await;
        let expected_goal = json!({"id": goal.id, "key": "G-1", "title": goal.title});
        assert_eq!(serde_json::to_value(&t1.goal).unwrap(), expected_goal);
        assert!(t2.goal.is_none());
        let t3 = try_plan(
            &f.state,
            (&f.agent, SPACE),
            t1.task_id.expose(),
            "Planned child",
            None,
        )
        .await
        .unwrap();
        assert_eq!(serde_json::to_value(&t3.goal).unwrap(), expected_goal);
        assert_filed_task_reads(f, &goal.id.to_string(), &expected_goal, (&t1, &t2, &t3)).await;
        assert_goal_pagination(f).await;
    })
    .await;
}

async fn assert_filed_task_reads(
    f: &Fixture,
    goal_id: &str,
    expected_goal: &Value,
    (t1, t2, t3): (&CreatedTask, &CreatedTask, &CreatedTask),
) {
    for (task, has_goal) in [(t1, true), (t2, false), (t3, true)] {
        let got = serde_json::to_value(&read_t(&f.state, &f.person, SPACE, &task.key).await.goal)
            .unwrap();
        assert_eq!(
            got,
            if has_goal {
                expected_goal.clone()
            } else {
                Value::Null
            }
        );
    }
    let g1: BTreeSet<_> = goal_keys(&f.state, &f.person, SPACE, Some("G-1"), None)
        .await
        .into_iter()
        .collect();
    assert_eq!(g1, ["T-1", "T-3"].into_iter().map(str::to_owned).collect());
    assert_eq!(
        goal_keys(&f.state, &f.person, SPACE, Some(goal_id), None)
            .await
            .into_iter()
            .collect::<BTreeSet<_>>(),
        g1
    );
    assert_eq!(
        goal_keys(&f.state, &f.person, SPACE, Some("unfiled"), None).await,
        vec!["T-2"]
    );
    assert!(
        goal_keys(&f.state, &f.person, SPACE, Some("G-9"), None)
            .await
            .is_empty()
    );
    let ns = list_namespace_tasks(&f.state, &f.person, page())
        .await
        .unwrap();
    let ns_goal = |key: &str| {
        ns.items
            .iter()
            .find(|i| i.summary.key == key)
            .unwrap()
            .summary
            .goal
            .as_ref()
            .map(|g| serde_json::to_value(g).unwrap())
    };
    assert_eq!(ns_goal("T-1").as_ref(), Some(expected_goal));
    assert!(ns_goal("T-2").is_none());
}

async fn assert_goal_pagination(f: &Fixture) {
    let _t4 = start(&f.state, &f.agent, SPACE, "Second working", Some("G-1")).await;
    let first = list_g(&f.state, (&f.person, SPACE), (Some("G-1"), None), (1, None))
        .await
        .unwrap();
    let cursor = first
        .groups
        .unwrap()
        .into_iter()
        .find(|g| g.group == TaskGroup::Working)
        .unwrap()
        .next_cursor
        .unwrap();
    let second = list_g(
        &f.state,
        (&f.person, SPACE),
        (Some("G-1"), None),
        (1, Some(cursor.clone())),
    )
    .await
    .unwrap();
    let paged: BTreeSet<_> = first
        .items
        .into_iter()
        .chain(second.items)
        .filter(|i| i.group == Some(TaskGroup::Working))
        .map(|i| i.key)
        .collect();
    assert_eq!(
        paged,
        ["T-1", "T-4"].into_iter().map(str::to_owned).collect()
    );
    for mismatched in [Some("unfiled"), None] {
        let err = list_g(
            &f.state,
            (&f.person, SPACE),
            (mismatched, None),
            (1, Some(cursor.clone())),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, TaskError::InvalidCursor));
    }
}

#[tokio::test]
async fn start_task_refuses_a_goal_it_cannot_file_under() {
    databases(async |f| {
        for name in ["Annual plans", "Other space"] {
            f.state
                .run_write(async |w| {
                    create_space(w, &f.person, NewSpace::new(name.to_owned(), None).unwrap()).await
                })
                .await
                .unwrap();
        }
        f.join_agent(&f.agent, "annual-plans").await;
        let other_goal = set(f, &f.person, "other-space", input()).await.unwrap();
        let goal = set(f, &f.person, "annual-plans", input()).await.unwrap();
        let parent = start(&f.state, &f.agent, "annual-plans", "Parent", Some("G-1")).await;
        assert_bad_starts(f, &other_goal.id.to_string(), &goal.owner.name, &parent).await;
    })
    .await;
}

async fn assert_bad_starts(f: &Fixture, other_goal_id: &str, owner: &str, parent: &CreatedTask) {
    let s = "annual-plans";
    let g1 = || goal_keys(&f.state, &f.person, s, Some("G-1"), None);
    let before = g1().await;
    for bad in ["G-9", other_goal_id] {
        let err = try_start(&f.state, &f.agent, s, "Bad", Some(bad))
            .await
            .unwrap_err();
        assert_eq!(err.code(), "validation.failed");
        assert!(
            matches!(err, TaskError::Validation { field: "goal", ref detail, .. } if detail == &format!("Annual plans has no {bad}."))
        );
        assert_eq!(g1().await, before);
    }
    let child_goal = try_plan(
        &f.state,
        (&f.agent, s),
        parent.task_id.expose(),
        "Bad child",
        Some("G-1"),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(child_goal, TaskError::Validation { field: "goal", ref detail, .. } if detail == "A planned task takes its parent's goal.")
    );
    drop_g(
        &f.state,
        &f.person,
        (s, "G-1"),
        ("Partner pulled out", true),
    )
    .await
    .unwrap();
    let start_err = try_start(&f.state, &f.agent, s, "Late", Some("G-1"))
        .await
        .unwrap_err();
    let plan_err = try_plan(
        &f.state,
        (&f.agent, s),
        parent.task_id.expose(),
        "Late child",
        None,
    )
    .await
    .unwrap_err();
    for (err, verb) in [(start_err, "started"), (plan_err, "planned")] {
        assert_eq!(err.code(), "task.goal_not_in_force");
        assert_eq!(
            err.to_string(),
            format!(
                "No task was {verb}. G-1 was dropped by {owner}: 'Partner pulled out'. Start it unfiled, or ask {owner} to reopen G-1."
            )
        );
    }
    assert_eq!(g1().await, before);
}

#[tokio::test]
async fn get_goal_counts_its_work_by_state() {
    databases(async |f| {
        f.space().await;
        let _goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let (waiting, done, req) = seed_work_mix(f).await;
        let read = get_goal(&f.state, &f.person, SPACE, "G-1", None).await.unwrap();
        assert_eq!(serde_json::to_value(&read.work.counts).unwrap(), json!({"planned": 1, "working": 1, "waiting": 1, "done": 1, "failed": 1, "canceled": 0}));
        let req_key = req.request.details.key.as_deref().unwrap();
        let link = serde_json::to_value(&req.request.details).unwrap()["short_link"].clone();
        assert!(link.is_string());
        assert_eq!(serde_json::to_value(&read.work.questions).unwrap(), json!([{"id": req.request.details.id, "key": req_key, "title": "Which host?", "short_link": link}]));
        let g1_list = list_g(&f.state, (&f.person, SPACE), (Some("G-1"), None), (100, None)).await.unwrap();
        let done_summary = g1_list.items.iter().find(|i| i.key == done.key).unwrap();
        assert_eq!(serde_json::to_value(&read.work.results).unwrap(), json!([{"task_id": done.task_id.expose(), "key": done.key, "short_link": done.short_link, "title": "Done task", "review": done_summary.review_words.clone().unwrap_or_default()}]));
        assert_shared_work_links(f, &req.request).await;
        assert_undoable_parity(f, &waiting, &req).await;
    }).await;
}

async fn seed_work_mix(f: &Fixture) -> (CreatedTask, CreatedTask, AskedRequest) {
    let working = start(&f.state, &f.agent, SPACE, "Working task", Some("G-1")).await;
    let _planned = try_plan(
        &f.state,
        (&f.agent, SPACE),
        working.task_id.expose(),
        "Planned task",
        None,
    )
    .await
    .unwrap();
    let waiting = start(&f.state, &f.agent, SPACE, "Waiting task", Some("G-1")).await;
    let req = ask(
        &f.state,
        (&f.agent, &f.person),
        &waiting,
        ("Which host?", Some(json!([{"label": "Primary"}])), true),
    )
    .await;
    let done = start(&f.state, &f.agent, SPACE, "Done task", Some("G-1")).await;
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Shipped".to_owned()))
            .build(),
    )
    .unwrap();
    f.state
        .run_write(async |w| {
            finish_task(
                w,
                &f.agent,
                target(&done),
                TaskFinishInput::builder()
                    .result(Some(result))
                    .ending(TaskEnding::Done)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let failed = start(&f.state, &f.agent, SPACE, "Failed task", Some("G-1")).await;
    fail_task(&f.state, &f.agent, &failed).await;
    let _unfiled = start(&f.state, &f.agent, SPACE, "Unfiled task", None).await;
    (waiting, done, req)
}

async fn assert_undoable_parity(f: &Fixture, waiting: &CreatedTask, req: &AskedRequest) {
    let words = serde_json::to_value(req.request.details.words.as_ref().unwrap()).unwrap();
    let option = words["options"][0]["id"].as_str().unwrap().to_owned();
    let web_caller = Caller {
        channel: Some(ActorChannel::Web),
        ..f.person.clone()
    };
    let answer = serde_json::from_value(json!({"option": option, "hold": true})).unwrap();
    f.state
        .run_write(async |w| {
            answer_request(w, &web_caller, SPACE, &req.request.details.id, answer).await
        })
        .await
        .unwrap();
    let after = get_goal(&f.state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    let c = &after.work.counts;
    assert_eq!((c.waiting, after.work.questions.len()), (1, 1));
    let listed = list_g(
        &f.state,
        (&f.person, SPACE),
        (Some("G-1"), None),
        (100, None),
    )
    .await
    .unwrap();
    let mut counts = [0_u64; 6];
    for item in listed.items {
        let slot = match item.state {
            TaskState::Planned => 0,
            TaskState::Working => 1,
            TaskState::Waiting => 2,
            TaskState::Done => 3,
            TaskState::Failed => 4,
            TaskState::Canceled => 5,
        };
        counts[slot] += 1;
    }
    assert_eq!(
        [
            c.planned, c.working, c.waiting, c.done, c.failed, c.canceled
        ],
        counts
    );
    let waiting_task = read_task(&f.state, &f.person, SPACE, &waiting.key, None)
        .await
        .unwrap();
    let open_keys: Vec<_> = waiting_task
        .waiting_requests
        .into_iter()
        .map(|r| r.expect_full().key.clone())
        .collect();
    assert_eq!(after.work.questions.len(), open_keys.len());
    for (question, key) in after.work.questions.iter().zip(open_keys) {
        assert_eq!(question.expect_full().key, key);
    }
}

#[tokio::test]
async fn drop_goal_cancels_planned_tasks_and_tells_working_agents() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let pat = member(f, "pat", SpaceRole::Contributor).await;
        let pat_agent = f.agent_named(&pat, "Pat agent").await;
        let pat_parent = start(&f.state, &pat_agent, SPACE, "Pat parent", Some("G-1")).await;
        let p2 = try_plan(&f.state, (&pat_agent, SPACE), pat_parent.task_id.expose(), "Plan 2", None).await.unwrap();
        fail_task(&f.state, &pat_agent, &pat_parent).await;
        let w4 = start(&f.state, &f.agent, SPACE, "Holder", Some("G-1")).await;
        let p1 = try_plan(&f.state, (&f.agent, SPACE), w4.task_id.expose(), "Plan 1", None).await.unwrap();
        let unfiled_parent = start(&f.state, &f.agent, SPACE, "Unfiled parent", None).await;
        let unfiled = try_plan(&f.state, (&f.agent, SPACE), unfiled_parent.task_id.expose(), "Unfiled plan", None).await.unwrap();
        let preview = drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Partner pulled out", false)).await.unwrap_err();
        assert!(matches!(
            preview,
            GoalError::DropPreview { ref preview, ref effects, .. }
            if preview.iter().map(|line| line.english()).collect::<Vec<_>>() == vec!["Cancels 2 planned tasks".to_owned(), format!("Tells {}'s agent", w4.key)]
                && effects.canceled_tasks == 2
                && effects.told_tasks == 1
                && effects.withdrawn_requests == 0
                && effects.released_agent.is_none()
        ));
        assert_eq!(read_t(&f.state, &f.person, SPACE, &p1.key).await.state, TaskState::Planned);
        assert_eq!(read_task(&f.state, &f.person, SPACE, &w4.key, None).await.unwrap().offering, Some(TaskOffering::ByAgent));
        list_arrivals(&f.state, &f.agent, None).await.unwrap();
        drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Partner pulled out", true)).await.unwrap();
        assert_drop_effects(f, &goal.owner.name, (&p1, &p2, &w4, &unfiled)).await;
    }).await;
}

async fn assert_drop_effects(
    f: &Fixture,
    owner: &str,
    (p1, p2, w4, unfiled): (&CreatedTask, &CreatedTask, &CreatedTask, &CreatedTask),
) {
    let expected_reason = format!("not needed: G-1 was dropped by {owner}");
    for planned in [p1, p2] {
        let task = read_t(&f.state, &f.person, SPACE, &planned.key).await;
        assert_eq!(
            (task.state, task.state_reason.as_deref()),
            (TaskState::Canceled, Some(expected_reason.as_str()))
        );
    }
    let working = read_task(&f.state, &f.person, SPACE, &w4.key, None)
        .await
        .unwrap();
    assert_eq!(working.task.state, TaskState::Working);
    assert_eq!(working.offering, None);
    assert_eq!(
        read_t(&f.state, &f.person, SPACE, &unfiled.key).await.state,
        TaskState::Planned
    );
    let counts = get_goal(&f.state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap()
        .work
        .counts;
    assert_eq!((counts.canceled, counts.working), (2, 1));
    let arrivals = deliver_ordinary_arrivals(&f.state, &f.agent).await.unwrap();
    let dropped_item = arrivals
        .items
        .iter()
        .find(|i| i.kind == "goal_dropped")
        .unwrap();
    assert_eq!(dropped_item.words.as_deref(), Some(format!("{owner} dropped G-1: 'Partner pulled out'. Finish or cancel {}; nothing new is filed under G-1.", w4.key).as_str()));
    let events = wait_for_events(&f.database, 2, |e| e.kind == TASK_CANCELED.name)
        .await
        .unwrap();
    let p2_canceled = events
        .iter()
        .find(|e| {
            e.refs
                .record
                .as_ref()
                .is_some_and(|r| r.key.as_deref() == Some(&p2.key))
        })
        .unwrap();
    assert!(p2_canceled.recipients.is_empty());
}

#[tokio::test]
async fn drop_goal_withdraws_planned_task_requests_and_takes_back_holds() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let timers = Some(TaskSettings {
            claim_lease: Duration::from_secs(1800),
            ..Default::default()
        });
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: timers,
            ..Default::default()
        });
        let (tasks, q1, q2) = seed_lapsed_planned_requests(f, &state, &clock).await;
        let keeper = f.agent_named(&f.person, "Keeper").await;
        state
            .run_write(async |w| claim_task(w, &keeper, target(&tasks[3])).await)
            .await
            .unwrap();
        list_arrivals(&state, &f.agent, None).await.unwrap();
        drop_g(&state, &f.person, (SPACE, "G-1"), ("Stopped", true))
            .await
            .unwrap();
        let [never, q_t, h_t, _] = tasks;
        assert_dropped_planned_requests(f, &state, &[never, q_t, h_t], [(&q1, false), (&q2, true)])
            .await;
        let arrived = list_arrivals(&state, &f.agent, None).await.unwrap();
        let notices: Vec<_> = arrived
            .items
            .iter()
            .filter(|item| item.kind == "upstream_canceled")
            .collect();
        assert_eq!(notices.len(), 1);
        let words = notices[0].words.as_deref().unwrap();
        assert!(words.contains("needs a new plan"), "{words}");
        assert!(!words.contains("Finish or cancel"), "{words}");
    })
    .await;
}

async fn seed_lapsed_planned_requests(
    f: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
) -> ([CreatedTask; 4], AskedRequest, AskedRequest) {
    let root = start(state, &f.agent, SPACE, "Planner root", Some("G-1")).await;
    let pid = root.task_id.expose();
    let never = try_plan(state, (&f.agent, SPACE), pid, "Never", None)
        .await
        .unwrap();
    let q_t = try_plan(state, (&f.agent, SPACE), pid, "Asked", None)
        .await
        .unwrap();
    let h_t = try_plan(state, (&f.agent, SPACE), pid, "Held", None)
        .await
        .unwrap();
    fail_task(state, &f.agent, &root).await;
    for t in [&q_t, &h_t] {
        state
            .run_write(async |w| claim_task(w, &f.agent, target(t)).await)
            .await
            .unwrap();
    }
    let to = (&f.agent, &f.person);
    let q1 = ask(state, to, &q_t, ("Need?", None, false)).await;
    let opts = Some(json!([{"label": "East"}]));
    let q2 = ask(state, to, &h_t, ("Route?", opts, false)).await;
    let child = plan_blocked_child(state, &f.agent, &q_t).await;
    clock.advance(88_203);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    let words = serde_json::to_value(q2.request.details.words.as_ref().unwrap()).unwrap();
    let ans =
        serde_json::from_value(json!({"option": words["options"][0]["id"], "hold": true})).unwrap();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..f.person.clone()
    };
    let id2 = &q2.request.details.id;
    state
        .run_write(async |w| answer_request(w, &web, SPACE, id2, ans).await)
        .await
        .unwrap();
    ([never, q_t, h_t, child], q1, q2)
}

async fn assert_dropped_planned_requests(
    f: &Fixture,
    state: &LibraryState,
    tasks: &[CreatedTask; 3],
    requests: [(&AskedRequest, bool); 2],
) {
    for t in tasks {
        let task = read_t(state, &f.person, SPACE, &t.key).await;
        assert_eq!(task.state, TaskState::Canceled);
        assert!(!task.claim.as_ref().is_some_and(|c| c.lapsed));
        assert!(
            !task
                .flags
                .iter()
                .any(|flag| flag.kind == TaskFlagKind::ClaimLapsed)
        );
    }
    for (req, held) in requests {
        let id = &req.request.details.id;
        let read = read_person_request(state, &f.person, SPACE, id)
            .await
            .unwrap();
        assert_eq!(
            (read.details.status, read.details.cause.as_deref()),
            (PersonRequestStatus::Withdrawn, Some("task_ended"))
        );
        assert!(read.details.waits_on.is_none());
        assert_eq!(
            read.details.hold.as_ref().map(|h| h.state.as_str()),
            held.then_some("taken_back")
        );
        let events = wait_for_events(&f.database, 1, |e| {
            e.kind == REQUEST_WITHDRAWN.name
                && e.refs
                    .record
                    .as_ref()
                    .is_some_and(|r| r.id.to_string() == *id)
        })
        .await
        .unwrap();
        assert!(!events.is_empty());
    }
    assert!(
        get_goal(state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .work
            .questions
            .is_empty()
    );
}

struct HideGoalReads(String);

impl CallerPolicy for HideGoalReads {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        let hidden_id = self.0.clone();
        Box::pin(async move {
            if matches!(call.operation, CallOperation::Read("get_goal"))
                && matches!(call.target, CallTarget::Object(TargetKind::Goal, id) if id == hidden_id)
            {
                return Ok(Allowance::Refused(Refusal {
                    kind: RefusalKind::Rule,
                    code: "access.role_not_allowed",
                    sentence: Message::verbatim("Hidden goal"),
                    members: Default::default(),
                }));
            }
            Ok(Allowance::Allowed)
        })
    }
}

#[tokio::test]
async fn change_task_refuses_unreadable_destination_goal() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let task = start(&f.state, &f.agent, SPACE, "Unfiled work", None).await;
        let hidden = f.state_with(Gates {
            caller_policy: Some(Arc::new(HideGoalReads(goal.id.to_string()))),
            ..Gates::default()
        });
        let err = hidden
            .run_write(async |w| {
                change_task(
                    w,
                    &f.agent,
                    target(&task),
                    TaskChanges::builder()
                        .goal(TaskGoalChange::Under(goal.key.clone()))
                        .build(),
                )
                .await
            })
            .await
            .unwrap_err();
        let missing = hidden
            .run_write(async |w| {
                change_task(
                    w,
                    &f.agent,
                    target(&task),
                    TaskChanges::builder()
                        .goal(TaskGoalChange::Under("G-99".into()))
                        .build(),
                )
                .await
            })
            .await
            .unwrap_err();
        assert!(
            matches!(err, TaskError::Validation { field: "goal", .. }),
            "{err:?}"
        );
        assert_eq!(err.code(), missing.code());
        assert_eq!(
            err.to_string().replace(&goal.key, "G-99"),
            missing.to_string()
        );
    })
    .await;
}

async fn assert_shared_work_links(f: &Fixture, request: &lorebay_core::PersonRequest) {
    let state = shared_channel_state(f);
    let read = get_goal(&state, &f.agent, SPACE, "G-1", None)
        .await
        .unwrap();
    let notice = serde_json::to_value(&read.work.questions[0]).unwrap();
    assert!(
        notice["address"]
            .as_str()
            .unwrap()
            .ends_with(&request.details.id)
    );
    let link = lorebay_core::read_request_link(&state, &f.agent, &request.details.id)
        .await
        .unwrap();
    assert!(link.key.is_none());
    let link = lorebay_core::request_link_value(&state.settings().web_base, None, link);
    assert_eq!(link["address"], notice["address"]);
}

async fn assert_drop_preview_changed(state: &LibraryState, caller: &Caller, confirmation: String) {
    let refused = state
        .run_write(async |w| {
            drop_goal(
                w,
                caller,
                SPACE,
                "G-1",
                GoalDrop {
                    reason: "Changed mind".into(),
                    confirm: RemovalConfirmation::Confirmed(confirmation),
                    revision: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(refused, GoalError::DropPreviewChanged { .. }));
    assert_eq!(
        refused.problem().unwrap().code.code,
        "request.preview_changed"
    );
    assert_eq!(
        get_goal(state, caller, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal
            .state,
        GoalState::Active
    );
}

#[tokio::test]
async fn drop_goal_refuses_when_planned_tasks_change_after_preview() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let parent = start(&f.state, &f.agent, SPACE, "Lead task", Some("G-1")).await;
        try_plan(
            &f.state,
            (&f.agent, SPACE),
            parent.task_id.expose(),
            "First planned",
            None,
        )
        .await
        .unwrap();
        let Err(GoalError::DropPreview { confirmation, .. }) =
            drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Changed mind", false)).await
        else {
            panic!("expected drop preview");
        };
        try_plan(
            &f.state,
            (&f.agent, SPACE),
            parent.task_id.expose(),
            "Second planned",
            None,
        )
        .await
        .unwrap();
        assert_drop_preview_changed(&f.state, &f.person, confirmation).await;
    })
    .await;
}

async fn seed_lapsed_root_with_child(
    f: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
) -> CreatedTask {
    let root = start(state, &f.agent, SPACE, "Planner root", Some("G-1")).await;
    let planned_root = try_plan(
        state,
        (&f.agent, SPACE),
        root.task_id.expose(),
        "Planned root",
        None,
    )
    .await
    .unwrap();
    fail_task(state, &f.agent, &root).await;
    state
        .run_write(async |w| claim_task(w, &f.agent, target(&planned_root)).await)
        .await
        .unwrap();
    let child = try_plan(
        state,
        (&f.agent, SPACE),
        planned_root.task_id.expose(),
        "Held child",
        None,
    )
    .await
    .unwrap();
    clock.advance(88_203);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    child
}

async fn seed_unreachable_grandchild(
    f: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
) -> (CreatedTask, CreatedTask, Caller) {
    let child = seed_lapsed_root_with_child(f, state, clock).await;
    let keeper = f.agent_named(&f.person, "Keeper").await;
    state
        .run_write(async |w| claim_task(w, &keeper, target(&child)).await)
        .await
        .unwrap();
    state
        .run_write(async |w| {
            change_task(
                w,
                &keeper,
                target(&child),
                TaskChanges::builder().goal(TaskGoalChange::Unfiled).build(),
            )
            .await
        })
        .await
        .unwrap();
    let grandchild = try_plan(
        state,
        (&keeper, SPACE),
        child.task_id.expose(),
        "Unreachable grandchild",
        None,
    )
    .await
    .unwrap();
    let extra_parent = start(state, &f.agent, SPACE, "Extra parent", Some("G-1")).await;
    (grandchild, extra_parent, keeper)
}

#[tokio::test]
async fn drop_goal_excludes_unreachable_descendants_from_preview_and_confirmation() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: Some(TaskSettings {
                claim_lease: Duration::from_secs(1800),
                ..Default::default()
            }),
            ..Default::default()
        });
        let (grandchild, extra_parent, keeper) =
            seed_unreachable_grandchild(f, &state, &clock).await;
        let Err(GoalError::DropPreview {
            preview,
            confirmation,
            ..
        }) = drop_g(&state, &f.person, (SPACE, "G-1"), ("Changed mind", false)).await
        else {
            panic!("expected drop preview");
        };
        assert_eq!(
            preview.iter().map(Message::english).collect::<Vec<_>>(),
            vec![
                "Cancels 1 planned task".to_owned(),
                "Tells 2 working tasks' agents".to_owned(),
            ]
        );
        state
            .run_write(async |w| claim_task(w, &keeper, target(&grandchild)).await)
            .await
            .unwrap();
        fail_task(&state, &keeper, &grandchild).await;
        try_plan(
            &state,
            (&f.agent, SPACE),
            extra_parent.task_id.expose(),
            "Added direct planned",
            None,
        )
        .await
        .unwrap();
        assert_drop_preview_changed(&state, &f.person, confirmation).await;
    })
    .await;
}

#[tokio::test]
async fn drop_goal_preview_allows_empty_reason_and_counts_open_requests() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let timers = Some(TaskSettings {
            claim_lease: Duration::from_secs(1800),
            ..Default::default()
        });
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: timers,
            ..Default::default()
        });
        let (_, _q1, _q2) = seed_lapsed_planned_requests(f, &state, &clock).await;
        let preview = drop_g(&state, &f.person, (SPACE, "G-1"), ("", false))
            .await
            .unwrap_err();
        let problem = preview.problem().unwrap();
        assert_eq!(
            problem.members.as_map().get("effects"),
            Some(&json!({
                "canceled_tasks": 4,
                "told_tasks": 0,
                "withdrawn_requests": 1,
                "released_agent": null,
            }))
        );
        assert!(matches!(
            preview,
            GoalError::DropPreview { ref preview, ref effects, .. }
            if preview
                .iter()
                .any(|line| line.english() == "Withdraws 1 open request")
                && effects.withdrawn_requests == 1
                && effects.released_agent.is_none()
        ));
    })
    .await;
}

#[tokio::test]
async fn drop_goal_binds_confirmation_to_withdrawn_requests() {
    databases(async |f| {
        f.space().await;
        let ana = member(f, "Ana", SpaceRole::Contributor).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let Err(GoalError::DropPreview {
            confirmation: zero_requests,
            ..
        }) = drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Changed mind", false)).await
        else {
            panic!("expected drop preview");
        };

        super::offers::offer(&f.state, &f.person, &ana, None)
            .await
            .unwrap();
        assert_drop_preview_changed(&f.state, &f.person, zero_requests).await;

        let Err(GoalError::DropPreview {
            effects,
            confirmation: one_request,
            ..
        }) = drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Changed mind", false)).await
        else {
            panic!("expected updated drop preview");
        };
        assert_eq!(effects.withdrawn_requests, 1);

        let decline = GoalDecline {
            from_step_up_page: false,
            request: None,
            version: None,
            reason: "Capacity this week".into(),
            quote: None,
        };
        f.state
            .run_write(async |w| decline_goal(w, &ana, super::pursuit::at("G-1"), decline).await)
            .await
            .unwrap();

        let dropped = f
            .state
            .run_write(async |w| {
                drop_goal(
                    w,
                    &f.person,
                    SPACE,
                    "G-1",
                    GoalDrop {
                        reason: "Changed mind".into(),
                        confirm: RemovalConfirmation::Confirmed(one_request),
                        revision: None,
                    },
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(dropped.state, GoalState::Dropped);
    })
    .await;
}
