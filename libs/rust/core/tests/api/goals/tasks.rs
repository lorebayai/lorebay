use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;

use lorebay_core::{
    ActorChannel, AgentDepartureKey, AllowAll, Allowance, AskedRequest, CallContext, CallOperation,
    CallTarget, Caller, CallerPolicy, CreatedTask, GoalChanges, GoalConfirm, GoalDrop, GoalError,
    GoalGateChanges, GoalQuery, GoalVerdict, GoalWrite, LibraryState, NewFinding, NewGoalGate,
    NewSpace, NewTask, PageOptions, PersonDetails, PersonRequestStatus, PursuitTarget,
    REQUEST_WITHDRAWN, Refusal, RefusalKind, SpaceRole, TASK_CANCELED, TargetKind, Task,
    TaskChanges, TaskEnding, TaskError, TaskFailureInput, TaskFinishInput, TaskFlagKind,
    TaskGoalChange, TaskGroup, TaskGroupQuery, TaskGroups, TaskReason, TaskResultDraft,
    TaskResultInput, TaskSettings, TaskState, add_finding, answer_request, ask_question,
    change_goal, change_goal_gates, change_lapsed_claims, change_person, change_task, claim_task,
    confirm_goal, create_space, create_task, deliver_ordinary_arrivals, drop_goal, finish_task,
    get_goal, list_arrivals, list_goals, list_namespace_tasks, list_task_groups, plan_task,
    pursue_goal, read_person_request, read_task, remove_agent,
};
use serde_json::{Value, json};

use super::pursuit::at;
use super::{databases, input, member, set};
use crate::helpers::{
    Fixture, Gates, Pause, SPACE, filters, next_pid, page, target, title,
    wait_for_database_lock_waiters, wait_for_events, with_postgres,
};
use crate::task_claims::StepClock;

struct FailingTaskRead;

impl CallerPolicy for FailingTaskRead {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        Box::pin(async move {
            if matches!(call.target, CallTarget::Object(TargetKind::Task, _)) {
                return Err(io::Error::other("Host task read failed").into());
            }
            Ok(Allowance::Allowed)
        })
    }
}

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

async fn upstream_canceled_count(state: &LibraryState, agent: &Caller) -> usize {
    let arrived = list_arrivals(state, agent, None).await.unwrap();
    arrived
        .items
        .iter()
        .filter(|item| item.kind == "upstream_canceled")
        .count()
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
    state
        .run_write(async |w| {
            drop_goal(
                w,
                caller,
                space,
                goal,
                GoalDrop {
                    reason: reason.into(),
                    confirm,
                },
            )
            .await
        })
        .await
}

async fn ask(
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
        .map(|r| r.key)
        .collect();
    let goal_q_keys: Vec<_> = after.work.questions.into_iter().map(|q| q.key).collect();
    assert_eq!(goal_q_keys, open_keys);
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
        assert!(matches!(preview, GoalError::DropPreview { ref preview, .. } if preview.iter().map(|line| line.english()).collect::<Vec<_>>() == vec!["Cancels 2 planned tasks".to_owned(), format!("Tells {}'s agent", w4.key)]));
        assert_eq!(read_t(&f.state, &f.person, SPACE, &p1.key).await.state, TaskState::Planned);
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
    assert_eq!(
        read_t(&f.state, &f.person, SPACE, &w4.key).await.state,
        TaskState::Working
    );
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
async fn goal_terms_changes_tell_the_agents_of_its_working_tasks() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let unfiled_agent = f.agent_named(&f.agent, "Unfiled worker").await;
        let t1 = start(&f.state, &f.agent, SPACE, "Goal work", Some("G-1")).await;
        let _t2 = start(&f.state, &unfiled_agent, SPACE, "Unfiled work", None).await;
        list_arrivals(&f.state, &f.agent, None).await.unwrap();
        list_arrivals(&f.state, &unfiled_agent, None).await.unwrap();
        let changes = GoalChanges { version: 1, title: Some("Updated launch".into()), ..GoalChanges::default() };
        f.state.run_write(async |w| change_goal(w, &f.person, SPACE, "G-1", changes).await).await.unwrap();
        let gates = GoalGateChanges { add: Some(NewGoalGate { wording: "Ask before shipping".into(), person: f.person.person_id().into() }), ..GoalGateChanges::default() };
        f.state.run_write(async |w| change_goal_gates(w, &f.person, SPACE, "G-1", gates).await).await.unwrap();
        let items = deliver_ordinary_arrivals(&f.state, &f.agent).await.unwrap().items;
        let notices: Vec<_> = items.iter().filter(|i| i.kind == "goal_changed").collect();
        assert_eq!(notices.len(), 2);
        for (notice, version) in notices.iter().zip([2_i64, 3]) {
            assert_eq!(notice.words.as_deref(), Some(format!("G-1 is at terms v{version} now, changed by {}. Read G-1 before you go on with {}.", goal.owner.name, t1.key).as_str()));
        }
        assert!(deliver_ordinary_arrivals(&f.state, &unfiled_agent).await.unwrap().items.is_empty());
    }).await;
}

#[tokio::test]
async fn lapsed_planned_task_under_a_dropped_goal_is_canceled() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let _active = set(f, &f.person, SPACE, input()).await.unwrap();
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let timers = TaskSettings {
            claim_lease: Duration::from_secs(1800),
            ..Default::default()
        };
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: Some(timers),
            ..Default::default()
        });
        let (t_drop, t_keep) = seed_lapsed_goals(f, &state).await;
        list_arrivals(&state, &f.agent, None).await.unwrap();
        clock.advance(1_801);
        drop_g(&state, &f.person, (SPACE, "G-1"), ("Stopped", true))
            .await
            .unwrap();
        assert_eq!(
            read_t(&state, &f.person, SPACE, &t_drop.key).await.state,
            TaskState::Working
        );
        assert!(
            deliver_ordinary_arrivals(&state, &f.agent)
                .await
                .unwrap()
                .items
                .iter()
                .any(|i| i.kind == "goal_dropped")
        );
        let ended = format!("not needed: G-1 was dropped by {}", goal.owner.name);
        assert_lapse_effects(f, &state, &clock, &ended, (&t_drop, &t_keep)).await;
    })
    .await;
}

#[tokio::test]
async fn lapsed_planned_task_under_an_achieved_goal_is_canceled() {
    databases(async |f| {
        f.space().await;
        let mut terms = input();
        terms.checks[0].evidence_needed = None;
        set(f, &f.person, SPACE, terms).await.unwrap();
        let _active = set(f, &f.person, SPACE, input()).await.unwrap();
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let timers = TaskSettings {
            claim_lease: Duration::from_secs(1800),
            ..Default::default()
        };
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: Some(timers),
            ..Default::default()
        });
        let (t_done, t_keep) = seed_lapsed_goals(f, &state).await;
        clock.advance(1_801);
        achieve_g1(&state, &f.person).await;
        let ended = "not needed: G-1 was achieved";
        assert_lapse_effects(f, &state, &clock, ended, (&t_done, &t_keep)).await;
    })
    .await;
}

/// The owner's own pass makes G-1 wait, and they confirm it.
async fn achieve_g1(state: &LibraryState, owner: &Caller) {
    let pass = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some("https://ci.example.com/runs/4821".into()),
        wording_version: Some(1),
        ..NewFinding::default()
    };
    state
        .run_write(async |w| add_finding(w, owner, at("G-1"), "C-1", pass.clone()).await)
        .await
        .unwrap();
    let preview = state
        .run_write(async |w| confirm_goal(w, owner, at("G-1"), GoalConfirm::default()).await)
        .await;
    let shown = match preview {
        Err(GoalError::ConfirmPreview { preview, .. }) => Some(preview),
        _ => None,
    };
    let confirmed = GoalConfirm {
        revision: shown.unwrap()["revision"].as_i64(),
        confirm: true,
        ..GoalConfirm::default()
    };
    state
        .run_write(async |w| confirm_goal(w, owner, at("G-1"), confirmed.clone()).await)
        .await
        .unwrap();
}

async fn assert_lapse_effects(
    f: &Fixture,
    state: &LibraryState,
    clock: &StepClock,
    ended: &str,
    (t_drop, t_keep): (&CreatedTask, &CreatedTask),
) {
    clock.advance(86_402);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    let dropped = read_t(state, &f.person, SPACE, &t_drop.key).await;
    assert_eq!(
        (dropped.state, dropped.state_reason.as_deref()),
        (TaskState::Canceled, Some(ended))
    );
    let kept = read_t(state, &f.person, SPACE, &t_keep.key).await;
    assert_eq!(kept.state, TaskState::Planned);
    assert!(
        kept.state_reason
            .as_deref()
            .is_some_and(|r| r.ends_with(" recorded nothing for 24 h"))
    );
    let planned_keys = goal_keys(state, &f.person, SPACE, None, Some(TaskState::Planned)).await;
    assert!(!planned_keys.contains(&t_drop.key) && planned_keys.contains(&t_keep.key));
    let read = get_goal(state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    assert_eq!(
        (read.work.counts.canceled, read.work.counts.planned),
        (1, 0)
    );
    assert!(read.work.questions.is_empty());
}

async fn seed_lapsed_goals(f: &Fixture, state: &LibraryState) -> (CreatedTask, CreatedTask) {
    let mut leaves = Vec::new();
    for goal in ["G-1", "G-2"] {
        let root = start(state, &f.agent, SPACE, "Planner root", Some(goal)).await;
        let leaf = try_plan(
            state,
            (&f.agent, SPACE),
            root.task_id.expose(),
            "Planned leaf",
            None,
        )
        .await
        .unwrap();
        fail_task(state, &f.agent, &root).await;
        state
            .run_write(async |w| claim_task(w, &f.agent, target(&leaf)).await)
            .await
            .unwrap();
        leaves.push(leaf);
    }
    ask(
        state,
        (&f.agent, &f.person),
        &leaves[0],
        ("Still needed?", None, false),
    )
    .await;
    (leaves.remove(0), leaves.remove(0))
}

#[tokio::test]
async fn start_task_waits_for_a_goal_lock_until_it_ends() {
    with_postgres(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let pause = Pause::default();
        let dropper = f.state_with(Gates {
            before_commit: Some(pause.gate()),
            ..Default::default()
        });
        let person = f.person.clone();
        let dropping = tokio::spawn(async move {
            drop_g(&dropper, &person, (SPACE, "G-1"), ("Stopped", true)).await
        });
        pause.reached().await;
        let (starter, mut pid) = f.state_reporting_pid();
        let agent = f.agent.clone();
        let starting = tokio::spawn(async move {
            try_start(&starter, &agent, SPACE, "Late task", Some("G-1")).await
        });
        f.wait_for_lock(next_pid(&mut pid).await).await;
        wait_for_database_lock_waiters(&f.database, 1, |q| {
            q.iter()
                .any(|q| q.contains("\"space_goal\"") && q.contains("FOR SHARE"))
        })
        .await
        .unwrap();
        pause.release();
        dropping.await.unwrap().unwrap();
        let err = starting.await.unwrap().unwrap_err();
        assert_eq!(err.code(), "task.goal_not_in_force");
        assert!(err.to_string().contains(&goal.owner.name));
    })
    .await;
}

#[tokio::test]
async fn change_goal_locks_open_tasks_before_queuing_notices() {
    with_postgres(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let root = start(&f.state, &f.agent, SPACE, "Root", Some("G-1")).await;
        let planned = try_plan(
            &f.state,
            (&f.agent, SPACE),
            root.task_id.expose(),
            "Leaf",
            None,
        )
        .await
        .unwrap();
        fail_task(&f.state, &f.agent, &root).await;
        list_arrivals(&f.state, &f.agent, None).await.unwrap();
        let pause = Pause::default();
        let claimer = f.state_with(Gates {
            before_commit: Some(pause.gate()),
            ..Default::default()
        });
        let agent = f.agent.clone();
        let claiming = tokio::spawn(async move {
            claimer
                .run_write(async |w| claim_task(w, &agent, target(&planned)).await)
                .await
        });
        pause.reached().await;
        let (changer, mut pid) = f.state_reporting_pid();
        let person = f.person.clone();
        let changing = tokio::spawn(async move {
            let changes = GoalChanges {
                version: 1,
                title: Some("Updated".into()),
                ..GoalChanges::default()
            };
            changer
                .run_write(async |w| change_goal(w, &person, SPACE, "G-1", changes).await)
                .await
        });
        f.wait_for_lock(next_pid(&mut pid).await).await;
        wait_for_database_lock_waiters(&f.database, 1, |q| {
            q.iter().any(|q| q.contains("\"space_task\""))
        })
        .await
        .unwrap();
        pause.release();
        claiming.await.unwrap().unwrap();
        changing.await.unwrap().unwrap();
        let items = deliver_ordinary_arrivals(&f.state, &f.agent)
            .await
            .unwrap()
            .items;
        assert!(items.iter().any(|i| {
            i.kind == "goal_changed"
                && i.words
                    .as_deref()
                    .is_some_and(|w| w.contains("terms v2 now") && w.contains(&goal.owner.name))
        }));
    })
    .await;
}

async fn claimed_goal_leaf(f: &Fixture, goal: &str) -> CreatedTask {
    let root = start(&f.state, &f.agent, SPACE, "Planner root", Some(goal)).await;
    let leaf = try_plan(
        &f.state,
        (&f.agent, SPACE),
        root.task_id.expose(),
        "Planned leaf",
        None,
    )
    .await
    .unwrap();
    fail_task(&f.state, &f.agent, &root).await;
    f.state
        .run_write(async |w| claim_task(w, &f.agent, target(&leaf)).await)
        .await
        .unwrap();
    leaf
}

#[tokio::test]
async fn departed_agent_task_under_a_dropped_goal_is_canceled() {
    databases(async |f| {
        f.space().await;
        let goal_one = set(f, &f.person, SPACE, input()).await.unwrap();
        let pat = member(f, "pat", SpaceRole::Contributor).await;
        let goal_two = set(f, &pat, SPACE, input()).await.unwrap();
        let leaf_one = claimed_goal_leaf(f, "G-1").await;
        let leaf_two = claimed_goal_leaf(f, "G-2").await;
        drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Stopped", true))
            .await
            .unwrap();
        drop_g(&f.state, &pat, (SPACE, "G-2"), ("Stopped", true))
            .await
            .unwrap();
        assert_departed_dropped_goals(
            f,
            (&leaf_one, "G-1", &goal_one.owner.name),
            (&leaf_two, "G-2", &goal_two.owner.name),
        )
        .await;
    })
    .await;
}

async fn assert_departed_dropped_goals(
    f: &Fixture,
    one: (&CreatedTask, &str, &str),
    two: (&CreatedTask, &str, &str),
) {
    let expected_keys = BTreeSet::from([one.0.key.clone(), two.0.key.clone()]);
    let canceled = |keys: &[AgentDepartureKey]| {
        keys.iter()
            .map(|entry| entry.key.clone())
            .collect::<BTreeSet<_>>()
    };
    let preview = remove_agent(&f.state, &f.person, SPACE, f.agent.agent().unwrap(), false)
        .await
        .unwrap();
    assert_eq!(
        (
            preview.effects.working_tasks,
            preview.effects.planned_assignments
        ),
        (2, 0)
    );
    assert_eq!(canceled(&preview.effects.canceled_task_keys), expected_keys);
    let removed = remove_agent(&f.state, &f.person, SPACE, f.agent.agent().unwrap(), true)
        .await
        .unwrap();
    assert_eq!(canceled(&removed.effects.canceled_task_keys), expected_keys);
    assert!(removed.effects.returned_task_keys.is_empty());
    for (leaf, goal, owner) in [one, two] {
        let task = read_t(&f.state, &f.person, SPACE, &leaf.key).await;
        assert_eq!(
            (task.state, task.state_reason.as_deref()),
            (
                TaskState::Canceled,
                Some(format!("not needed: {goal} was dropped by {owner}").as_str())
            )
        );
        assert!(
            !goal_keys(&f.state, &f.person, SPACE, None, Some(TaskState::Planned))
                .await
                .contains(&leaf.key)
        );
    }
    let other = f.agent_named(&f.person, "Replacement").await;
    assert!(
        f.state
            .run_write(async |w| claim_task(w, &other, target(one.0)).await)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn remove_agent_tells_pursuer_when_canceled_parent_blocks_held_child() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let pursuer = f.agent_named(&f.person, "Pursuer").await;
        let goal = PursuitTarget {
            path_space: Some(SPACE),
            goal_id: "G-1",
        };
        f.state
            .run_write(async |w| pursue_goal(w, &pursuer, goal).await)
            .await
            .unwrap();
        let parent = start(&f.state, &f.agent, SPACE, "Parent", Some("G-1")).await;
        let child = plan_blocked_child(&f.state, &f.agent, &parent).await;
        let keeper = f.agent_named(&f.person, "Keeper").await;
        f.state
            .run_write(async |w| claim_task(w, &keeper, target(&child)).await)
            .await
            .unwrap();
        list_arrivals(&f.state, &pursuer, None).await.unwrap();
        remove_agent(&f.state, &f.person, SPACE, f.agent.agent().unwrap(), true)
            .await
            .unwrap();
        assert_eq!(upstream_canceled_count(&f.state, &pursuer).await, 1);
    })
    .await;
}

#[tokio::test]
async fn drop_goal_normalizes_multiline_dropper_name_in_task_reason() {
    databases(async |f| {
        f.space().await;
        let details =
            PersonDetails::new("alice".into(), format!("€\r\n{}", "é".repeat(1997))).unwrap();
        f.state
            .run_write(async |w| {
                change_person(w, &f.person.tenant_id, f.person.person_id(), details).await
            })
            .await
            .unwrap();
        set(f, &f.person, SPACE, input()).await.unwrap();
        let root = start(&f.state, &f.agent, SPACE, "Root", Some("G-1")).await;
        let planned = try_plan(
            &f.state,
            (&f.agent, SPACE),
            root.task_id.expose(),
            "Planned leaf",
            None,
        )
        .await
        .unwrap();
        drop_g(&f.state, &f.person, (SPACE, "G-1"), ("Stopped", true))
            .await
            .unwrap();
        let task = read_t(&f.state, &f.person, SPACE, &planned.key).await;
        let reason = task.state_reason.unwrap();
        assert_eq!(task.state, TaskState::Canceled);
        assert_eq!(reason.chars().count(), 2000);
        assert!(reason.starts_with("not needed: G-1 was dropped by €  é"));
        assert!(reason.ends_with('…'));
        assert!(!reason.contains(['\r', '\n', '\0']));
    })
    .await;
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

#[tokio::test]
async fn get_goal_keeps_task_read_failure_source() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let parent = start(&f.state, &f.agent, SPACE, "Parent", Some(&goal.key)).await;
        let parent_id = parent.task_id.expose();
        let child = try_plan(&f.state, (&f.agent, SPACE), parent_id, "Child", None)
            .await
            .unwrap();
        super::plans::work_done(&f.state, &f.agent, child.task_id.expose(), "Done").await;
        let state = f.state_with(Gates {
            caller_policy: Some(Arc::new(FailingTaskRead)),
            ..Gates::default()
        });
        let error = get_goal(&state, &f.person, SPACE, &goal.key, None)
            .await
            .unwrap_err();
        let GoalError::Internal(error) = error else {
            panic!("expected internal error")
        };
        let task_error = error.downcast_ref::<TaskError>();
        assert!(matches!(task_error, Some(TaskError::Internal(cause)) if cause.is::<io::Error>()));
    })
    .await;
}

struct HideGoalReads;

impl CallerPolicy for HideGoalReads {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        Box::pin(async move {
            if matches!(call.operation, CallOperation::Read("get_goal")) {
                return Ok(Allowance::Refused(Refusal {
                    kind: RefusalKind::Rule,
                    code: "access.role_not_allowed",
                    sentence: "Hidden goal".into(),
                    members: Default::default(),
                }));
            }
            Ok(Allowance::Allowed)
        })
    }
}

async fn seed_hidden_goal_task(f: &Fixture) -> (LibraryState, lorebay_core::Goal, CreatedTask) {
    f.space().await;
    let goal = set(f, &f.person, SPACE, input()).await.unwrap();
    let task = start(&f.state, &f.agent, SPACE, "Filed work", Some(&goal.key)).await;
    let hidden = f.state_with(Gates {
        caller_policy: Some(Arc::new(HideGoalReads)),
        ..Gates::default()
    });
    (hidden, goal, task)
}

#[tokio::test]
async fn hidden_goal_is_marked_hidden_on_task_reads() {
    databases(async |f| {
        let (hidden, _goal, active_task) = seed_hidden_goal_task(f).await;
        let read = read_task(&hidden, &f.person, SPACE, &active_task.key, None)
            .await
            .unwrap();
        assert!(read.task.goal.is_none());
        assert!(read.task.goal_hidden);
        let listed = list_task_groups(
            &hidden,
            &f.person,
            SPACE,
            page(),
            TaskGroupQuery {
                filters: filters(None),
                group: None,
                without_prompt: false,
            },
        )
        .await
        .unwrap();
        let row = listed
            .items
            .iter()
            .find(|item| item.key == active_task.key)
            .unwrap();
        assert!(row.goal.is_none());
        assert!(row.goal_hidden);
    })
    .await;
}

#[tokio::test]
async fn hidden_goal_filter_matches_no_tasks() {
    databases(async |f| {
        let (hidden, goal, _active_task) = seed_hidden_goal_task(f).await;
        let mut by_goal = filters(None);
        by_goal.goal = Some(goal.key.clone());
        let listed = list_task_groups(
            &hidden,
            &f.person,
            SPACE,
            page(),
            TaskGroupQuery {
                filters: by_goal,
                group: None,
                without_prompt: false,
            },
        )
        .await
        .unwrap();
        assert!(listed.items.is_empty());
        assert!(listed.groups.unwrap().iter().all(|group| group.count == 0));
    })
    .await;
}

#[tokio::test]
async fn change_task_on_hidden_goal_omits_goal_id() {
    databases(async |f| {
        let (hidden, goal, active_task) = seed_hidden_goal_task(f).await;
        let err = hidden
            .run_write(async |w| {
                change_task(
                    w,
                    &f.agent,
                    target(&active_task),
                    TaskChanges::builder().goal(TaskGoalChange::Unfiled).build(),
                )
                .await
            })
            .await
            .unwrap_err();
        assert!(
            matches!(err, TaskError::Validation { field: "goal", .. }),
            "{err:?}"
        );
        let detail = err.to_string();
        assert!(!detail.contains(&goal.id.to_string()), "{detail}");
        assert!(!detail.contains(&goal.key), "{detail}");
    })
    .await;
}

#[tokio::test]
async fn hidden_goal_is_refused_on_plan() {
    databases(async |f| {
        let (hidden, goal, active_task) = seed_hidden_goal_task(f).await;
        let err = try_plan(
            &hidden,
            (&f.agent, SPACE),
            active_task.task_id.expose(),
            "Child under hidden active goal",
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(err, TaskError::Validation { field: "goal", .. }),
            "{err:?}"
        );
        let detail = err.to_string();
        assert!(!detail.contains(&goal.key), "{detail}");
        assert!(!detail.contains(&goal.id.to_string()), "{detail}");

        drop_g(
            &f.state,
            &f.person,
            (SPACE, &goal.key),
            ("Secret reason", true),
        )
        .await
        .unwrap();
        let plan_err = try_plan(
            &hidden,
            (&f.agent, SPACE),
            active_task.task_id.expose(),
            "Child under hidden dropped goal",
            None,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(plan_err, TaskError::Validation { field: "goal", .. }),
            "{plan_err:?}"
        );
        let plan_detail = plan_err.to_string();
        assert!(!plan_detail.contains("Secret reason"), "{plan_detail}");
        assert!(!plan_detail.contains(&goal.key), "{plan_detail}");
        assert!(!plan_detail.contains(&goal.id.to_string()), "{plan_detail}");
    })
    .await;
}

#[tokio::test]
async fn hidden_goal_is_refused_on_start() {
    databases(async |f| {
        let (hidden, goal, _active_task) = seed_hidden_goal_task(f).await;
        drop_g(
            &f.state,
            &f.person,
            (SPACE, &goal.key),
            ("Secret reason", true),
        )
        .await
        .unwrap();
        let start_err = hidden
            .run_write(async |w| {
                create_task(
                    w,
                    &f.agent,
                    SPACE,
                    NewTask::builder()
                        .title(title("Start under hidden dropped goal"))
                        .goal(goal.key.clone())
                        .build(),
                )
                .await
            })
            .await
            .unwrap_err();
        assert!(
            matches!(start_err, TaskError::Validation { field: "goal", .. }),
            "{start_err:?}"
        );
        assert!(
            !start_err.to_string().contains("Secret reason"),
            "{start_err:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn hidden_goal_hides_goal_ending_cancel_reason_on_read_and_refusal() {
    databases(async |f| {
        let (hidden, goal, parent) = seed_hidden_goal_task(f).await;
        let child = try_plan(
            &f.state,
            (&f.agent, SPACE),
            parent.task_id.expose(),
            "Child",
            None,
        )
        .await
        .unwrap();
        drop_g(
            &f.state,
            &f.person,
            (SPACE, &goal.key),
            ("Secret reason", true),
        )
        .await
        .unwrap();
        let read = read_task(&hidden, &f.person, SPACE, &child.key, None)
            .await
            .unwrap();
        assert!(read.task.goal.is_none());
        assert!(read.task.goal_hidden);
        assert!(
            read.task.state_reason.is_none(),
            "{:?}",
            read.task.state_reason
        );
        let err = hidden
            .run_write(async |w| {
                change_task(
                    w,
                    &f.agent,
                    target(&child),
                    TaskChanges::builder().goal(TaskGoalChange::Unfiled).build(),
                )
                .await
            })
            .await
            .unwrap_err();
        let detail = err.to_string();
        assert_eq!(err.code(), "task.canceled", "{err:?}");
        assert!(!detail.contains(&goal.key), "{detail}");
        assert!(!detail.contains(&goal.id.to_string()), "{detail}");
        assert!(!detail.contains("dropped by"), "{detail}");
        assert!(!detail.contains("Secret reason"), "{detail}");
    })
    .await;
}

struct HideOneGoal(String);

impl CallerPolicy for HideOneGoal {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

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
                    sentence: "Hidden goal".into(),
                    members: Default::default(),
                }));
            }
            Ok(Allowance::Allowed)
        })
    }
}

#[tokio::test]
async fn hidden_goal_is_excluded_from_list_goals() {
    databases(async |f| {
        f.space().await;
        let first = set(f, &f.person, SPACE, input()).await.unwrap();
        let second = set(f, &f.person, SPACE, input()).await.unwrap();
        let hidden = f.state_with(Gates {
            caller_policy: Some(Arc::new(HideOneGoal(first.id.to_string()))),
            ..Gates::default()
        });
        let listed = list_goals(
            &hidden,
            &f.person,
            SPACE,
            GoalQuery::default(),
            PageOptions {
                page_size: 1,
                cursor: None,
            },
        )
        .await
        .unwrap();
        let keys: Vec<_> = listed.items.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(keys, vec![second.key.as_str()]);
        assert!(listed.next_cursor.is_none());
    })
    .await;
}
