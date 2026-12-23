use lorebay_core::{
    AcceptTaskInput, DoneLatelySeries, LinkAddress, NewAgentFileLink, NewSpace, TaskEnding,
    TaskFinishInput, TaskResultDraft, TaskResultInput, TaskTarget, accept_task, archive_space,
    create_space, finish_task, link_agent_file, list_latest_results, read_done_lately,
};

use super::helpers::{
    Fixture, TestCallerResolver, new_task_in_space, org_member, page, with_sqlite,
};

#[tokio::test]
async fn list_latest_results_returns_latest_results_from_readable_spaces() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        add_space(fixture, "Ops").await;
        add_space(fixture, "Old").await;
        finished(fixture, "team", "Vendor refunds").await;
        finished(fixture, "ops", "Payroll").await;
        finished(fixture, "old", "Offsite").await;
        fixture.task("Still working").await;
        archive_space(&fixture.state, &fixture.person, "old", true)
            .await
            .unwrap();
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &["team"]).await;

        let owned = list_latest_results(&fixture.state, &fixture.person, page())
            .await
            .unwrap();
        let joined = list_latest_results(&fixture.state, &bob, page())
            .await
            .unwrap();

        let titles: Vec<_> = owned.items.iter().map(|item| &item.task.title).collect();
        assert_eq!(titles, ["Payroll", "Vendor refunds"]);
        assert_eq!(joined.items.len(), 1);
        assert_eq!(joined.items[0].task.title, "Vendor refunds");
        assert_eq!(joined.items[0].space.slug, "team");
        assert_eq!(joined.items[0].files.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn get_figure_counts_accepted_results_by_week_for_reader_and_space() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = finished(fixture, "team", "Vendor refunds").await;
        finished(fixture, "team", "Payroll").await;
        let target = TaskTarget {
            path_space: None,
            task_id: &task,
        };
        let verdict = AcceptTaskInput::builder().version(1).build();
        fixture
            .state
            .run_write(async |write| accept_task(write, &fixture.person, target, verdict).await)
            .await
            .unwrap();
        let resolver = TestCallerResolver::default();
        let (bob, _) =
            org_member(&fixture.state, &resolver, &fixture.person, "bob", &["team"]).await;
        let read = async |caller, space: Option<&str>| {
            let figure = read_done_lately(&fixture.state, caller, space.as_slice(), None)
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

        let this_week = vec![("team".to_owned(), vec![0, 0, 0, 0, 0, 0, 0, 1])];
        assert_eq!(owned, this_week);
        assert_eq!(shared, this_week);
        assert!(joined.is_empty());
    })
    .await;
}

async fn add_space(fixture: &Fixture, name: &str) {
    let input = NewSpace::new(name.to_owned(), None).unwrap();
    let space = fixture
        .state
        .run_write(async |write| create_space(write, &fixture.person, input).await)
        .await
        .unwrap();
    fixture.join_agent(&fixture.agent, &space.0.slug).await;
}

/// A task finished with one link as its result's file.
async fn finished(fixture: &Fixture, space: &str, title: &str) -> String {
    let task = new_task_in_space(&fixture.state, &fixture.agent, space, title).await;
    let target = || TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    };
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/notes".to_owned()).unwrap())
        .build();
    let draft = TaskResultDraft::builder()
        .headline(Some("Done".to_owned()))
        .build();
    let ending = TaskFinishInput {
        title: None,
        result: Some(TaskResultInput::try_new(draft).unwrap()),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    fixture
        .state
        .run_write(async |write| {
            link_agent_file(write, &fixture.agent, target(), link).await?;
            Ok::<_, lorebay_core::AgentFileError>(())
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(), ending).await)
        .await
        .unwrap();
    task.task_id.expose().to_owned()
}
