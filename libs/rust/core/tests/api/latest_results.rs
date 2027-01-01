use super::declined_duplicates::RefuseReadTarget;
use crate::helpers;
use lorebay_core::NamedSpace;
use lorebay_core::TaskOutcomeKind;
use std::sync::Arc;

use chrono::{Duration, Utc};
use lorebay_core::{
    AcceptTaskInput, Caller, CancelTaskInput, DoneLatelyGoals, DoneLatelySeries, LinkAddress,
    NewAgentFileLink, NewSpace, NewTask, ResultDeliverable, ReturnTaskInput, ReviewerRef,
    TaskCancelCode, TaskCancelReason, TaskEnding, TaskFailureInput, TaskFinishInput, TaskReason,
    TaskResultDraft, TaskResultInput, TaskTarget, TaskTitle, accept_task, cancel_task,
    create_space, create_task, finish_task, inbox_records, inbox_task_record, link_agent_file,
    list_latest_results, list_task_outcomes, read_done_lately, read_own_returned_failed,
    read_returned_failed, read_space, return_task, set_goal,
};
use lorebay_storage::{Scope, ScopeKind};
use uuid::Uuid;

use super::goals::input as goal_input;
use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, finish_registration, org_member, page,
    register, target, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;
use super::pins::{space_id, tombstone};

const MINE: (DoneLatelyGoals, Option<&str>) = (DoneLatelyGoals::Mine, None);

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

#[tokio::test]
async fn list_latest_results_returns_latest_results_from_readable_spaces() {
    databases(async |fixture| {
        fixture.space().await;
        add_space(fixture, "Ops").await;
        add_space(fixture, "Old").await;
        asked_to_review(fixture, "Vendor refunds").await;
        finished(fixture, "ops", "Payroll").await;
        finished(fixture, "old", "Offsite").await;
        fixture.task("Still working").await;
        helpers::archive_space_confirmed(&fixture.state, &fixture.person, "old")
            .await
            .unwrap();
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &["team"]).await;

        let owned = list_latest_results(&fixture.state, &fixture.person, named(None, None), page())
            .await
            .unwrap();
        let joined = list_latest_results(&fixture.state, &bob, named(None, None), page())
            .await
            .unwrap();
        let ops = named(Some("ops"), None);
        let ops = list_latest_results(&fixture.state, &fixture.person, ops, page())
            .await
            .unwrap();

        let titles: Vec<_> = owned.items.iter().map(|item| &item.task.title).collect();
        assert_eq!(titles, ["Payroll", "Vendor refunds"]);
        assert_eq!(joined.items.len(), 1);
        assert_eq!(joined.items[0].task.title, "Vendor refunds");
        assert_eq!(joined.items[0].space.slug, "team");
        assert_eq!(joined.items[0].files.len(), 1);
        let waiting: Vec<_> = owned.items.iter().map(|item| item.waits_on_you).collect();
        assert_eq!(waiting, [false, true]);
        assert!(joined.items[0].to_review && !joined.items[0].waits_on_you);
        assert_eq!(ops.items.len(), 1);
        assert_eq!(ops.items[0].task.title, "Payroll");
    })
    .await;
}

#[tokio::test]
async fn list_latest_results_returns_not_found_for_space_of_another_organization() {
    databases(async |fixture| {
        fixture.space().await;
        let other = other_tenant(fixture).await;
        let theirs = read_space(&fixture.state, &other, SPACE).await.unwrap().id;

        let results = list_latest_results(
            &fixture.state,
            &fixture.person,
            named(None, Some(&theirs)),
            page(),
        )
        .await;

        assert_eq!(results.unwrap_err().code(), "space.not_found");
    })
    .await;
}

#[tokio::test]
async fn returned_failed_refuses_a_space_in_another_organization() {
    databases(async |fixture| {
        fixture.space().await;
        let outsider = other_tenant(fixture).await;
        let theirs = read_space(&fixture.state, &outsider, SPACE)
            .await
            .unwrap()
            .id;
        let figure = read_returned_failed(
            &fixture.state,
            &fixture.person,
            named(None, Some(&theirs)),
            (None, page()),
        )
        .await;
        assert_eq!(figure.err().unwrap().code(), "space.not_found");
    })
    .await;
}

#[tokio::test]
async fn returned_failed_excludes_outcomes_on_a_goal_the_reader_cannot_open() {
    databases(async |fixture| {
        fixture.space().await;
        returned_on_goal(fixture).await;
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_goal",
                space_id: None,
            })),
            ..Gates::default()
        });
        let figure = read_returned_failed(
            &state,
            &fixture.person,
            named(Some(SPACE), None),
            (None, page()),
        )
        .await
        .unwrap();
        assert!(figure.page.items.is_empty());
        let outcomes =
            list_task_outcomes(&state, &fixture.person, named(Some(SPACE), None), page())
                .await
                .unwrap();
        assert!(outcomes.page.items.is_empty());
        assert!(outcomes.page.next_cursor.is_none());
    })
    .await;
}

#[tokio::test]
async fn returned_failed_counts_an_agent_failure_under_unfiled() {
    databases(async |fixture| {
        fixture.space().await;
        failed_unfiled(fixture).await;
        let figure = read_returned_failed(
            &fixture.state,
            &fixture.person,
            named(Some(SPACE), None),
            (None, page()),
        )
        .await
        .unwrap();
        let [unfiled] = figure.page.items.as_slice() else {
            panic!("expected Unfiled")
        };
        assert!(unfiled.goal.is_none());
        assert_eq!(unfiled.periods[1].tasks_failed, 1);
        assert_eq!(unfiled.periods[1].reasons["failed_by_agent"], 1);
    })
    .await;
}

async fn send_back(fixture: &Fixture, id: &str) {
    let input = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Check the totals".to_owned()).unwrap())
        .build();
    let target = TaskTarget {
        path_space: None,
        task_id: id,
    };
    fixture
        .state
        .run_write(async |write| return_task(write, &fixture.person, target, input).await)
        .await
        .unwrap();
}

async fn returned_on_goal(fixture: &Fixture) -> String {
    let goal = fixture
        .state
        .run_write(async |write| set_goal(write, &fixture.person, SPACE, goal_input()).await)
        .await
        .unwrap();
    let task = NewTask::builder()
        .title(TaskTitle::try_from("Reconcile refunds".to_owned()).unwrap())
        .goal(goal.key)
        .build();
    let id = finished_by(fixture, &fixture.agent, SPACE, (task, None)).await;
    send_back(fixture, &id).await;
    id
}

async fn failed_unfiled(fixture: &Fixture) -> String {
    let task = fixture.task("Verify the release manifest").await;
    let failure = TaskFailureInput::builder()
        .reason(TaskReason::try_from("Missing installer checksum".to_owned()).unwrap())
        .build();
    let input = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(failure))
        .build();
    fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), input).await)
        .await
        .unwrap();
    task.task_id.expose().clone()
}

#[tokio::test]
async fn get_figure_counts_accepted_results_by_week_for_reader_and_space() {
    databases(async |fixture| {
        fixture.space().await;
        let task = finished(fixture, "team", "Vendor refunds").await;
        finished(fixture, "team", "Payroll").await;
        accept(fixture, &task).await;
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &["team"]).await;
        let read = async |caller, space: Option<&str>| {
            let figure = read_done_lately(&fixture.state, caller, named(space, None), MINE)
                .await
                .unwrap();
            let counts = |series: &DoneLatelySeries| {
                let weeks: Vec<_> = series.weeks.iter().map(|week| week.accepted).collect();
                (series.space.slug.clone(), weeks)
            };
            figure.series.iter().map(counts).collect::<Vec<_>>()
        };

        let owned = read(&fixture.person, None).await;
        let shared = read(&bob, Some("team")).await;
        let joined = read(&bob, None).await;
        let every = (DoneLatelyGoals::All, None);
        let every = read_done_lately(&fixture.state, &bob, named(None, None), every)
            .await
            .unwrap();

        let this_week = vec![("team".to_owned(), vec![0, 0, 0, 0, 0, 0, 0, 1])];
        assert_eq!(owned, this_week);
        assert_eq!(shared, this_week);
        assert!(joined.is_empty());
        let counted: u64 = every.series[0].weeks.iter().map(|week| week.accepted).sum();
        assert_eq!((every.series.len(), counted), (1, 1));
    })
    .await;
}

#[tokio::test]
async fn get_figure_answers_a_space_the_policy_refuses_as_not_found() {
    databases(async |fixture| {
        fixture.space().await;
        add_space(fixture, "Ops").await;
        let ops = read_done_lately(
            &fixture.state,
            &fixture.person,
            named(Some("ops"), None),
            MINE,
        )
        .await
        .unwrap()
        .space
        .unwrap()
        .id;
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_figure",
                space_id: Some(ops.clone()),
            })),
            ..Gates::default()
        });
        let read = async |space, id| {
            read_done_lately(&state, &fixture.person, named(space, id), MINE)
                .await
                .map_err(|error| error.code())
                .map(|figure| figure.space.unwrap().slug)
        };
        let unknown = uuid::Uuid::now_v7().to_string();

        let allowed = read(Some("team"), None).await;
        let refused = read(Some("ops"), None).await;
        let beside = read(Some("team"), Some(ops.as_str())).await;
        let missing = read(Some("team"), Some(unknown.as_str())).await;

        assert_eq!(allowed.unwrap(), "team");
        assert_eq!(refused, read(Some("nowhere"), None).await);
        assert_eq!(beside, missing);
        assert_eq!(beside, refused);
    })
    .await;
}

#[tokio::test]
async fn list_latest_results_leaves_out_a_result_whose_file_or_link_is_erased() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        finished(fixture, "team", "Notes").await;
        let report = fixture.task("Report").await;
        let store = register(&fixture.state, &fixture.streams, &fixture.agent, &report).await;
        finish_registration(fixture, &report, store).await;
        finish(fixture, &fixture.agent, report.task_id.expose(), None).await;
        let space = space_id(fixture).await;
        let before =
            list_latest_results(&fixture.state, &fixture.person, named(None, None), page())
                .await
                .unwrap();

        for item in &before.items {
            let ResultDeliverable::File(file) = &item.files[0] else {
                panic!("expected a file");
            };
            let scope = Scope {
                kind: ScopeKind::File,
                id: file.file.id.parse().unwrap(),
            };
            tombstone(fixture, space, scope).await;
        }
        let after = list_latest_results(&fixture.state, &fixture.person, named(None, None), page())
            .await
            .unwrap();

        assert_eq!(before.items.len(), 2);
        assert!(after.items.is_empty());
    })
    .await;
}

fn named<'a>(slug_or_id: Option<&'a str>, id: Option<&'a str>) -> NamedSpace<'a> {
    NamedSpace { slug_or_id, id }
}

async fn accept(fixture: &Fixture, task: &str) {
    let target = TaskTarget {
        path_space: None,
        task_id: task,
    };
    let verdict = AcceptTaskInput::builder().version(1).build();
    fixture
        .state
        .run_write(async |write| accept_task(write, &fixture.person, target, verdict).await)
        .await
        .unwrap();
}

async fn add_space(fixture: &Fixture, name: &str) {
    create(fixture, NewSpace::new(name.to_owned(), None).unwrap()).await;
}

async fn create(fixture: &Fixture, input: NewSpace) {
    let space = fixture
        .state
        .run_write(async |write| create_space(write, &fixture.person, input).await)
        .await
        .unwrap();
    fixture.join_agent(&fixture.agent, &space.0.slug).await;
}

async fn link(fixture: &Fixture, agent: &Caller, target: TaskTarget<'_>) {
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/notes".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| {
            link_agent_file(write, agent, target, link).await?;
            Ok::<_, lorebay_core::AgentFileError>(())
        })
        .await
        .unwrap();
}

/// A task finished with one link as its result's file.
async fn finished(fixture: &Fixture, space: &str, title: &str) -> String {
    let task = TaskTitle::try_from(title.to_owned()).unwrap();
    finished_by(fixture, &fixture.agent, space, (task.into(), None)).await
}

/// A task in the team space whose finished result asks the fixture's person for a review.
async fn asked_to_review(fixture: &Fixture, title: &str) -> String {
    let task = TaskTitle::try_from(title.to_owned()).unwrap();
    let reviewer = ReviewerRef::Id(fixture.person.person_id().to_owned());
    finished_by(
        fixture,
        &fixture.agent,
        "team",
        (task.into(), Some(reviewer)),
    )
    .await
}

async fn finished_by(
    fixture: &Fixture,
    agent: &Caller,
    space: &str,
    (task, reviewer): (NewTask, Option<ReviewerRef>),
) -> String {
    let task = fixture
        .state
        .run_write(async |write| create_task(write, agent, space, task).await)
        .await
        .unwrap();
    link(fixture, agent, target(&task)).await;
    finish(fixture, agent, task.task_id.expose(), reviewer).await;
    task.task_id.expose().to_owned()
}

async fn finish(fixture: &Fixture, agent: &Caller, task: &str, reviewer: Option<ReviewerRef>) {
    let target = TaskTarget {
        path_space: None,
        task_id: task,
    };
    let draft = TaskResultDraft::builder()
        .headline(Some("Done".to_owned()))
        .build();
    let ending = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(draft).unwrap()),
        review: None,
        reviewer,
        ending: TaskEnding::Done,
    };
    fixture
        .state
        .run_write(async |write| finish_task(write, agent, target, ending).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn inbox_records_leaves_returned_task_out_of_new_work() {
    databases(async |fixture| {
        fixture.space().await;
        let id = finished(fixture, "team", "Report").await;
        send_back(fixture, &id).await;
        let connection = &fixture.database;
        let tenant = fixture.person.tenant_id.parse().unwrap();
        let person = Uuid::parse_str(fixture.person.person_id()).unwrap();
        let task = inbox_task_record(connection, tenant, &id)
            .await
            .unwrap()
            .unwrap();

        let records = inbox_records(connection, person, &[task]).await.unwrap();

        assert!(!records.tasks[&task].new_for_reader);
    })
    .await;
}

#[tokio::test]
async fn list_latest_results_hides_a_file_denied_by_host_policy() {
    databases(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Report").await;
        let file = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
        finish_registration(fixture, &task, file.clone()).await;
        finish(fixture, &fixture.agent, task.task_id.expose(), None).await;
        let state = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseReadTarget {
                operation: "get_file",
                target: file.file_id,
                agent_only: false,
            })),
            ..Gates::default()
        });

        let filtered =
            list_latest_results(&state, &fixture.person, named(Some(SPACE), None), page())
                .await
                .unwrap();

        assert_eq!(filtered.items[0].task.title, "Report");
        assert!(filtered.items[0].files.is_empty());
    })
    .await;
}

#[tokio::test]
async fn list_latest_results_refuses_member_agent() {
    databases(async |fixture| {
        fixture.space().await;
        let result = list_latest_results(
            &fixture.state,
            &fixture.agent,
            named(Some(SPACE), None),
            page(),
        )
        .await;
        assert_eq!(result.unwrap_err().code(), "caller.person_only");
    })
    .await;
}

#[tokio::test]
async fn done_lately_refuses_member_agent() {
    databases(async |fixture| {
        fixture.space().await;
        let result = read_done_lately(
            &fixture.state,
            &fixture.agent,
            named(Some(SPACE), None),
            MINE,
        )
        .await;
        assert_eq!(result.unwrap_err().code(), "caller.person_only");
    })
    .await;
}

#[tokio::test]
async fn list_task_outcomes_includes_visible_failure() {
    databases(async |fixture| {
        fixture.space().await;
        let failed = failed_unfiled(fixture).await;
        let outcomes = list_task_outcomes(
            &fixture.state,
            &fixture.person,
            named(Some(SPACE), None),
            page(),
        )
        .await
        .unwrap();

        assert!(outcomes.page.items.iter().any(|outcome| {
            outcome.task_id == failed && outcome.kind == TaskOutcomeKind::Failed
        }));
    })
    .await;
}

fn resolver_with(fixture: &Fixture, extras: &[(&str, &str, i64)]) -> Arc<TestCallerResolver> {
    let resolver = TestCallerResolver::default();
    let now = Utc::now();
    let agent = fixture.agent.agent.as_ref().unwrap();
    resolver.add_sponsored_agent(
        &fixture.person.tenant_id,
        fixture.person.person_id(),
        fixture.person.account_id.as_deref(),
        TestCallerResolver::sponsored_now(&agent.id, &agent.name, now),
    );
    for &(id, name, days_ago) in extras {
        let created = now - Duration::days(days_ago);
        resolver.add_sponsored_agent(
            &fixture.person.tenant_id,
            fixture.person.person_id(),
            fixture.person.account_id.as_deref(),
            TestCallerResolver::sponsored_now(id, name, created),
        );
    }
    Arc::new(resolver)
}

async fn cancel_held_task(fixture: &Fixture, agent: &Caller) {
    let task = fixture.task("Draft summary").await;
    let words = TaskReason::try_from("Not needed anymore".to_owned()).unwrap();
    let input = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::Stopped,
            words,
            of: None,
        })
        .build();
    fixture
        .state
        .run_write(async |write| cancel_task(write, agent, target(&task), input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn read_own_returned_failed_counts_each_sponsored_agent() {
    databases(async |fixture| {
        fixture.space().await;
        returned_on_goal(fixture).await;
        cancel_held_task(fixture, &fixture.agent).await;
        let idle_id = "01900000-0000-7000-8000-0000000000aa";
        let resolver = resolver_with(fixture, &[(idle_id, "Alpha", 90)]);
        let state = fixture.state_with(Gates {
            caller: Some(resolver),
            ..Gates::default()
        });

        let figure = read_own_returned_failed(&state, &fixture.person, (None, page()))
            .await
            .unwrap();

        let items = &figure.page.items;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "Alpha");
        assert!(items[0].previous.is_some());
        assert_eq!(items[0].current.results_returned, 0);
        assert_eq!(items[0].current.tasks_canceled, 0);
        assert_eq!(
            items[1].agent.to_string(),
            fixture.agent.agent.as_ref().unwrap().id
        );
        assert!(items[1].previous.is_none());
        assert_eq!(items[1].current.results_returned, 1);
        assert_eq!(items[1].current.tasks_canceled, 1);
    })
    .await;
}

#[tokio::test]
async fn read_own_returned_failed_leaves_out_another_persons_agent() {
    databases(async |fixture| {
        fixture.space().await;
        returned_on_goal(fixture).await;
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &[SPACE]).await;
        let state = fixture.state_with(Gates {
            caller: Some(Arc::new(resolver)),
            ..Gates::default()
        });

        let figure = read_own_returned_failed(&state, &bob, (None, page()))
            .await
            .unwrap();

        assert!(figure.page.items.is_empty());
    })
    .await;
}

#[tokio::test]
async fn read_own_returned_failed_excludes_work_reader_cannot_open() {
    databases(async |fixture| {
        fixture.space().await;
        returned_on_goal(fixture).await;
        let resolver = resolver_with(fixture, &[]);
        let state = fixture.state_with(Gates {
            caller: Some(resolver),
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_task",
                space_id: None,
            })),
            ..Gates::default()
        });

        let figure = read_own_returned_failed(&state, &fixture.person, (None, page()))
            .await
            .unwrap();

        assert_eq!(figure.page.items.len(), 1);
        assert_eq!(
            figure.page.items[0].agent.to_string(),
            fixture.agent.agent.as_ref().unwrap().id
        );
        assert_eq!(figure.page.items[0].current.results_returned, 0);
        assert_eq!(figure.page.items[0].current.tasks_canceled, 0);
    })
    .await;
}

#[tokio::test]
async fn read_own_returned_failed_shows_nothing_of_another_organization() {
    databases(async |fixture| {
        fixture.space().await;
        let outsider = other_tenant(fixture).await;
        let mut foreign_agent = fixture.agent.clone();
        foreign_agent.tenant_id = outsider.tenant_id.clone();
        foreign_agent.person_id = outsider.person_id.clone();
        fixture.join_agent(&foreign_agent, SPACE).await;
        let task = NewTask::builder()
            .title(TaskTitle::try_from("Foreign work".to_owned()).unwrap())
            .build();
        let id = finished_by(fixture, &foreign_agent, SPACE, (task, None)).await;
        let input = ReturnTaskInput::builder()
            .version(1)
            .reason(TaskReason::try_from("Check totals".to_owned()).unwrap())
            .build();
        fixture
            .state
            .run_write(async |write| {
                return_task(
                    write,
                    &outsider,
                    TaskTarget {
                        path_space: None,
                        task_id: &id,
                    },
                    input,
                )
                .await
            })
            .await
            .unwrap();
        let resolver = TestCallerResolver::default();
        let foreign_id = foreign_agent.agent.as_ref().unwrap().id.clone();
        resolver.add_sponsored_agent(
            &outsider.tenant_id,
            outsider.person_id(),
            outsider.account_id.as_deref(),
            TestCallerResolver::sponsored_now(&foreign_id, "Foreign", Utc::now()),
        );
        let state = fixture.state_with(Gates {
            caller: Some(Arc::new(resolver)),
            ..Gates::default()
        });

        let figure = read_own_returned_failed(&state, &fixture.person, (None, page()))
            .await
            .unwrap();

        assert!(figure.page.items.is_empty());
    })
    .await;
}

#[tokio::test]
async fn read_own_returned_failed_refuses_agent_caller() {
    databases(async |fixture| {
        fixture.space().await;
        let result = read_own_returned_failed(&fixture.state, &fixture.agent, (None, page())).await;
        assert_eq!(result.unwrap_err().code(), "caller.person_only");
    })
    .await;
}
