use lorebay_core::{
    LinkAddress, NewAgentFileLink, NewSpace, TaskEnding, TaskFinishInput, TaskResultDraft,
    TaskResultInput, TaskTarget, archive_space, create_space, finish_task, link_agent_file,
    list_latest_results,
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
async fn finished(fixture: &Fixture, space: &str, title: &str) {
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
}
