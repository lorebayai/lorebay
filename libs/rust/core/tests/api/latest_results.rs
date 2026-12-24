use std::sync::Arc;

use lorebay_core::{
    AcceptTaskInput, Caller, DoneLatelyGoals, DoneLatelySeries, LinkAddress, NamedSpace,
    NewAgentFileLink, NewSpace, NewTask, ResultDeliverable, ReviewerRef, SpaceVisibility,
    TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, TaskTarget, TaskTitle,
    accept_task, archive_space, create_space, create_task, finish_task, link_agent_file,
    list_latest_results, read_done_lately, read_space, set_goal,
};
use lorebay_storage::{Scope, ScopeKind};

use super::goals::input as goal_input;
use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, finish_registration, org_member, page,
    register, with_postgres, with_sqlite,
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
        archive_space(&fixture.state, &fixture.person, "old", true)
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
async fn list_latest_results_and_get_figure_refuse_an_agent() {
    databases(async |fixture| {
        fixture.space().await;

        let results =
            list_latest_results(&fixture.state, &fixture.agent, named(None, None), page()).await;
        let figure =
            read_done_lately(&fixture.state, &fixture.agent, named(None, None), MINE).await;

        assert!(results.is_err());
        assert!(figure.is_err());
    })
    .await;
}

#[tokio::test]
async fn list_latest_results_leaves_out_a_private_space_the_person_is_not_in() {
    databases(async |fixture| {
        fixture.space().await;
        let input = NewSpace::new("Secret".into(), None)
            .unwrap()
            .with_visibility(SpaceVisibility::Private);
        create(fixture, input).await;
        let task = finished(fixture, "secret", "Acquisition").await;
        accept(fixture, &task).await;
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &["team"]).await;

        let results = list_latest_results(&fixture.state, &bob, named(None, None), page())
            .await
            .unwrap();
        let own = read_done_lately(&fixture.state, &bob, named(None, None), MINE)
            .await
            .unwrap();
        let space = read_done_lately(&fixture.state, &bob, named(Some("secret"), None), MINE).await;

        assert!(results.items.is_empty());
        assert!(own.series.is_empty());
        assert!(space.is_err());
    })
    .await;
}

#[tokio::test]
async fn get_figure_counts_another_persons_result_on_the_readers_goal() {
    databases(async |fixture| {
        fixture.space().await;
        let goal = fixture
            .state
            .run_write(async |write| set_goal(write, &fixture.person, "team", goal_input()).await)
            .await
            .unwrap();
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &["team"]).await;
        let scout = fixture.agent_named(&bob, "scout").await;
        let task = NewTask::builder()
            .title(TaskTitle::try_from("Release notes".to_owned()).unwrap())
            .goal(goal.key.clone())
            .build();
        let task = finished_by(fixture, &scout, "team", (task, None)).await;
        accept(fixture, &task).await;

        let own = read_done_lately(&fixture.state, &fixture.person, named(None, None), MINE)
            .await
            .unwrap();

        let accepted: u64 = own.series[0].weeks.iter().map(|week| week.accepted).sum();
        assert_eq!(accepted, 1);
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
    let target = || TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    };
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/notes".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| {
            link_agent_file(write, agent, target(), link).await?;
            Ok::<_, lorebay_core::AgentFileError>(())
        })
        .await
        .unwrap();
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
