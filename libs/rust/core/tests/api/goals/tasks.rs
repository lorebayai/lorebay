use std::collections::BTreeSet;

use lorebay_core::{
    Caller, CreatedTask, GoalDrop, NewSpace, NewTask, TaskEnding, TaskError, TaskFailureInput,
    TaskFinishInput, TaskGroupQuery, TaskReason, TaskResultDraft, TaskResultInput, TaskState,
    answer_request, ask_question, create_space, create_task, drop_goal, finish_task, get_goal,
    list_namespace_tasks, list_task_groups, plan_task, read_task,
};
use serde_json::{Value, json};

use super::{databases, input, set};
use crate::helpers::{Fixture, SPACE, filters, page, target, title};

async fn start_under(
    f: &Fixture,
    caller: &Caller,
    space: &str,
    name: &str,
    goal: Option<&str>,
) -> Result<CreatedTask, TaskError> {
    let task = NewTask::builder()
        .title(title(name))
        .goal(goal.map(str::to_owned))
        .build();
    f.state
        .run_write(async |write| create_task(write, caller, space, task).await)
        .await
}

async fn plan_under(
    f: &Fixture,
    (caller, space): (&Caller, &str),
    parent: &str,
    name: &str,
    goal: Option<&str>,
) -> Result<CreatedTask, TaskError> {
    let task = NewTask::builder()
        .title(title(name))
        .goal(goal.map(str::to_owned))
        .build();
    f.state
        .run_write(async |write| plan_task(write, caller, space, parent, task).await)
        .await
}

async fn list_keys(f: &Fixture, space: &str, goal: Option<&str>) -> Vec<String> {
    let mut filter = filters(None);
    filter.goal = goal.map(str::to_owned);
    list_task_groups(
        &f.state,
        &f.person,
        space,
        page(),
        TaskGroupQuery {
            filters: filter,
            group: None,
        },
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .map(|item| item.key)
    .collect()
}

#[tokio::test]
async fn start_task_files_under_a_goal_and_lists_by_goal() {
    databases(async |f| {
        f.space().await;
        let goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let t1 = start_under(f, &f.agent, SPACE, "Filed work", Some("G-1"))
            .await
            .unwrap();
        let t2 = start_under(f, &f.agent, SPACE, "Unfiled work", None)
            .await
            .unwrap();
        let expected_goal = json!({"id": goal.id, "key": "G-1", "title": goal.title});
        assert_eq!(serde_json::to_value(&t1.goal).unwrap(), expected_goal);
        assert!(t2.goal.is_none());
        let t3 = plan_under(
            f,
            (&f.agent, SPACE),
            t1.task_id.expose(),
            "Planned child",
            None,
        )
        .await
        .unwrap();
        assert_eq!(serde_json::to_value(&t3.goal).unwrap(), expected_goal);
        assert_filed_task_reads(f, &goal.id.to_string(), &expected_goal, (&t1, &t2, &t3)).await;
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
        let read = read_task(&f.state, &f.person, SPACE, &task.key, None)
            .await
            .unwrap();
        if has_goal {
            assert_eq!(
                serde_json::to_value(&read.task.goal).unwrap(),
                *expected_goal
            );
        } else {
            assert!(read.task.goal.is_none());
        }
    }
    let g1_keys: BTreeSet<_> = list_keys(f, SPACE, Some("G-1")).await.into_iter().collect();
    assert_eq!(
        g1_keys,
        ["T-1", "T-3"].into_iter().map(str::to_owned).collect()
    );
    assert_eq!(
        list_keys(f, SPACE, Some(goal_id)).await,
        list_keys(f, SPACE, Some("G-1")).await
    );
    assert_eq!(list_keys(f, SPACE, Some("unfiled")).await, vec!["T-2"]);
    assert!(list_keys(f, SPACE, Some("G-9")).await.is_empty());
    let ns = list_namespace_tasks(&f.state, &f.person, page())
        .await
        .unwrap();
    let t1_ns = ns
        .items
        .iter()
        .find(|item| item.summary.key == "T-1")
        .unwrap();
    let t2_ns = ns
        .items
        .iter()
        .find(|item| item.summary.key == "T-2")
        .unwrap();
    assert_eq!(
        serde_json::to_value(&t1_ns.summary.goal).unwrap(),
        *expected_goal
    );
    assert!(t2_ns.summary.goal.is_none());
}

#[tokio::test]
async fn start_task_refuses_a_goal_it_cannot_file_under() {
    databases(async |f| {
        for name in ["Annual plans", "Other space"] {
            f.state
                .run_write(async |write| {
                    create_space(
                        write,
                        &f.person,
                        NewSpace::new(name.to_owned(), None).unwrap(),
                    )
                    .await
                })
                .await
                .unwrap();
        }
        f.join_agent(&f.agent, "annual-plans").await;
        let other_goal = set(f, &f.person, "other-space", input()).await.unwrap();
        let goal = set(f, &f.person, "annual-plans", input()).await.unwrap();
        let parent = start_under(f, &f.agent, "annual-plans", "Parent", Some("G-1"))
            .await
            .unwrap();
        assert_bad_starts(f, &other_goal.id.to_string(), &goal.owner.name, &parent).await;
    })
    .await;
}

async fn assert_bad_starts(
    f: &Fixture,
    other_goal_id: &str,
    owner_name: &str,
    parent: &CreatedTask,
) {
    let before = list_keys(f, "annual-plans", Some("G-1")).await;
    for bad in ["G-9", other_goal_id] {
        let error = start_under(f, &f.agent, "annual-plans", "Bad", Some(bad))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        assert!(matches!(
            error,
            TaskError::Validation { field: "goal", ref detail, .. }
                if detail == &format!("Annual plans has no {bad}.")
        ));
        assert_eq!(list_keys(f, "annual-plans", Some("G-1")).await, before);
    }
    let child_goal = plan_under(
        f,
        (&f.agent, "annual-plans"),
        parent.task_id.expose(),
        "Bad child",
        Some("G-1"),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        child_goal,
        TaskError::Validation { field: "goal", ref detail, .. }
            if detail == "A planned task takes its parent's goal."
    ));
    assert_eq!(list_keys(f, "annual-plans", Some("G-1")).await, before);
    f.state
        .run_write(async |write| {
            drop_goal(
                write,
                &f.person,
                "annual-plans",
                "G-1",
                GoalDrop {
                    reason: "Partner pulled out".into(),
                    confirm: true,
                },
            )
            .await
        })
        .await
        .unwrap();
    assert_dropped_refusals(f, owner_name, parent, &before).await;
}

async fn assert_dropped_refusals(
    f: &Fixture,
    owner_name: &str,
    parent: &CreatedTask,
    before: &[String],
) {
    let start_err = start_under(f, &f.agent, "annual-plans", "Late", Some("G-1"))
        .await
        .unwrap_err();
    assert_eq!(start_err.code(), "task.goal_not_in_force");
    assert_eq!(
        start_err.to_string(),
        format!(
            "No task was started. G-1 was dropped by {owner_name}: 'Partner pulled out'. Start it unfiled, or ask {owner_name} to reopen G-1."
        )
    );
    let plan_err = plan_under(
        f,
        (&f.agent, "annual-plans"),
        parent.task_id.expose(),
        "Late child",
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(plan_err.code(), "task.goal_not_in_force");
    assert_eq!(
        plan_err.to_string(),
        format!(
            "No task was planned. G-1 was dropped by {owner_name}: 'Partner pulled out'. Start it unfiled, or ask {owner_name} to reopen G-1."
        )
    );
    assert_eq!(list_keys(f, "annual-plans", Some("G-1")).await, before);
}

async fn seed_work_mix(f: &Fixture) -> (CreatedTask, CreatedTask, String, String) {
    let working = start_under(f, &f.agent, SPACE, "Working task", Some("G-1"))
        .await
        .unwrap();
    let _planned = plan_under(
        f,
        (&f.agent, SPACE),
        working.task_id.expose(),
        "Planned task",
        None,
    )
    .await
    .unwrap();
    let waiting = start_under(f, &f.agent, SPACE, "Waiting task", Some("G-1"))
        .await
        .unwrap();
    let asked = f
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &f.agent,
                SPACE,
                serde_json::from_value(json!({
                    "to": f.person.person_id(),
                    "task_id": waiting.task_id,
                    "question": "Which host?",
                    "wait": true
                }))
                .map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await
        .unwrap();
    let done = finish_done_and_failed(f).await;
    let _unfiled = start_under(f, &f.agent, SPACE, "Unfiled task", None)
        .await
        .unwrap();
    (
        waiting,
        done,
        asked.request.details.id,
        asked.request.details.key.unwrap(),
    )
}

async fn finish_done_and_failed(f: &Fixture) -> CreatedTask {
    let done = start_under(f, &f.agent, SPACE, "Done task", Some("G-1"))
        .await
        .unwrap();
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Shipped".to_owned()))
            .build(),
    )
    .unwrap();
    f.state
        .run_write(async |write| {
            finish_task(
                write,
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
    let failed = start_under(f, &f.agent, SPACE, "Failed task", Some("G-1"))
        .await
        .unwrap();
    let fail = TaskFailureInput::builder()
        .reason(TaskReason::try_from("Blocked".to_owned()).unwrap())
        .build();
    f.state
        .run_write(async |write| {
            finish_task(
                write,
                &f.agent,
                target(&failed),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Failed(fail))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    done
}

async fn list_state_counts(f: &Fixture) -> [u64; 6] {
    let mut filter = filters(None);
    filter.goal = Some("G-1".to_owned());
    let listed = list_task_groups(
        &f.state,
        &f.person,
        SPACE,
        page(),
        TaskGroupQuery {
            filters: filter,
            group: None,
        },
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
    counts
}

#[tokio::test]
async fn get_goal_counts_its_work_by_state() {
    databases(async |f| {
        f.space().await;
        let _goal = set(f, &f.person, SPACE, input()).await.unwrap();
        let (waiting, done, req_id, req_key) = seed_work_mix(f).await;
        let read = get_goal(&f.state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&read.work.counts).unwrap(),
            json!({"planned": 1, "working": 1, "waiting": 1, "done": 1, "failed": 1, "canceled": 0})
        );
        assert_eq!(
            serde_json::to_value(&read.work.questions).unwrap(),
            json!([{"id": req_id, "key": req_key, "title": "Which host?"}])
        );
        let mut g1_filter = filters(None);
        g1_filter.goal = Some("G-1".to_owned());
        let g1_list = list_task_groups(&f.state, &f.person, SPACE, page(), TaskGroupQuery { filters: g1_filter, group: None })
            .await
            .unwrap();
        let done_summary = g1_list.items.iter().find(|item| item.key == done.key).unwrap();
        assert_eq!(
            serde_json::to_value(&read.work.results).unwrap(),
            json!([{"task_id": done.task_id.expose(), "key": done.key, "title": "Done task", "review": done_summary.review_words.clone().unwrap_or_default()}])
        );
        assert_undoable_parity(f, &waiting, &req_id).await;
    })
    .await;
}

async fn assert_undoable_parity(f: &Fixture, waiting: &CreatedTask, req_id: &str) {
    f.state
        .run_write(async |write| {
            answer_request(
                write,
                &f.person,
                SPACE,
                req_id,
                serde_json::from_value(json!({"text": "Use primary"}))
                    .map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await
        .unwrap();
    let after = get_goal(&f.state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    let c = &after.work.counts;
    assert_eq!(
        [
            c.planned, c.working, c.waiting, c.done, c.failed, c.canceled
        ],
        list_state_counts(f).await
    );
    let waiting_task = read_task(&f.state, &f.person, SPACE, &waiting.key, None)
        .await
        .unwrap();
    let open_keys: Vec<_> = waiting_task
        .waiting_requests
        .into_iter()
        .map(|req| req.key)
        .collect();
    let goal_q_keys: Vec<_> = after.work.questions.into_iter().map(|q| q.key).collect();
    assert_eq!(goal_q_keys, open_keys);
}
