use std::collections::BTreeSet;

use lorebay_core::{
    Caller, CreatedTask, GoalDrop, NewSpace, NewTask, TaskError, TaskGroupQuery, create_space,
    create_task, drop_goal, list_namespace_tasks, list_task_groups, plan_task, read_task,
};
use serde_json::json;

use super::{databases, input, set};
use crate::helpers::{Fixture, SPACE, filters, page, title};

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
    caller: &Caller,
    space: &str,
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
        let r1 = read_task(&f.state, &f.person, SPACE, &t1.key, None)
            .await
            .unwrap();
        let r2 = read_task(&f.state, &f.person, SPACE, &t2.key, None)
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(&r1.task.goal).unwrap(), expected_goal);
        assert!(r2.task.goal.is_none());
        let t3 = plan_under(
            f,
            &f.agent,
            SPACE,
            t1.task_id.expose(),
            "Planned child",
            None,
        )
        .await
        .unwrap();
        assert_eq!(serde_json::to_value(&t3.goal).unwrap(), expected_goal);
        let r3 = read_task(&f.state, &f.person, SPACE, &t3.key, None)
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(&r3.task.goal).unwrap(), expected_goal);
        let g1_keys: BTreeSet<_> = list_keys(f, SPACE, Some("G-1")).await.into_iter().collect();
        assert_eq!(
            g1_keys,
            ["T-1", "T-3"].into_iter().map(str::to_owned).collect()
        );
        assert_eq!(
            list_keys(f, SPACE, Some(&goal.id.to_string())).await,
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
            expected_goal
        );
        assert!(t2_ns.summary.goal.is_none());
    })
    .await;
}

#[tokio::test]
async fn start_task_refuses_a_goal_it_cannot_file_under() {
    databases(async |f| {
        f.state
            .run_write(async |write| {
                create_space(
                    write,
                    &f.person,
                    NewSpace::new("Annual plans".to_owned(), None).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        f.join_agent(&f.agent, "annual-plans").await;
        f.state
            .run_write(async |write| {
                create_space(
                    write,
                    &f.person,
                    NewSpace::new("Other space".to_owned(), None).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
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
        &f.agent,
        "annual-plans",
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
        &f.agent,
        "annual-plans",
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
