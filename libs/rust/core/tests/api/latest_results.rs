use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    AcceptTaskInput, Caller, CancelTaskInput, CreatedTask, DeclineTaskInput, DoneLatelyGoals,
    DoneLatelySeries, FILE_SEARCH_SURFACE, FileAt, FileSearchQuery, FileSearchSort,
    FileVersionState, LinkAddress, NamedSpace, NewAgentFileLink, NewSpace, NewTask, PageOptions,
    ResultDeliverable, ReturnTaskInput, ReviewerRef, SpaceFileFilters, SpaceVisibility,
    TaskCancelCode, TaskCancelReason, TaskChanges, TaskDeclineReason, TaskEnding, TaskFailureInput,
    TaskFinishInput, TaskGoalChange, TaskReason, TaskResultDraft, TaskResultInput, TaskTarget,
    TaskTitle, accept_task, archive_space, cancel_task, change_task, claim_task, create_space,
    create_task, decline_task, finish_task, link_agent_file, list_latest_results, list_space_files,
    list_task_outcomes, read_done_lately, read_returned_failed, read_space, read_space_file,
    return_task, search_space_files, set_goal,
};
use lorebay_storage::{Scope, ScopeKind};

use super::declined_duplicates::RefuseReadTarget;
use super::goals::input as goal_input;
use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, TestCallerResolver, finish_registration, org_member, page,
    register, target, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;
use super::pins::{space_id, tombstone};
use super::task_claims::StepClock;

const MINE: (DoneLatelyGoals, Option<&str>) = (DoneLatelyGoals::Mine, None);

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

#[tokio::test]
async fn latest_results_apply_read_filter() {
    databases(assert_latest_results_read_filter).await;
}

async fn assert_latest_results_read_filter(f: &Fixture) {
    f.space().await;
    add_space(f, "Ops").await;
    finished(f, "team", "Team work").await;
    finished(f, "ops", "Ops work").await;
    let all = list_latest_results(&f.state, &f.person, named(None, None), page())
        .await
        .unwrap();
    let team = all
        .items
        .iter()
        .find(|item| item.space.slug == "team")
        .unwrap();
    let file = team
        .files
        .iter()
        .find_map(|item| match item {
            ResultDeliverable::File(file) => Some(file),
            ResultDeliverable::Tombstone(_) => None,
        })
        .unwrap();
    let team_space = team.space.id.clone();
    for target in [file.file.id.clone(), team_space] {
        assert_latest_files_hidden(f, target).await;
    }
}

async fn assert_latest_files_hidden(f: &Fixture, target: String) {
    let state = refused_file_state(f, target);
    for space in [None, Some("team")] {
        let filtered = list_latest_results(&state, &f.person, named(space, None), page())
            .await
            .unwrap();
        let team = filtered
            .items
            .iter()
            .find(|item| item.space.slug == "team")
            .unwrap();
        assert!(team.files.is_empty());
        let ops = filtered.items.iter().find(|item| item.space.slug == "ops");
        assert_eq!(
            ops.map(|item| !item.files.is_empty()),
            space.is_none().then_some(true)
        );
    }
}

fn refused_file_state(f: &Fixture, target: String) -> lorebay_core::LibraryState {
    f.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_file",
            target,
            agent_only: false,
        })),
        ..Gates::default()
    })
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
async fn task_outcomes_page_newest_first_and_break_ties_by_id() {
    databases(async |fixture| {
        fixture.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let state = fixture.state_with(Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        });
        seed_three_outcomes(&state, fixture, &clock).await;
        let mut cursor = None;
        let mut seen = Vec::new();
        for step in 0..3 {
            let answer = list_task_outcomes(
                &state,
                &fixture.person,
                named(Some(SPACE), None),
                PageOptions {
                    page_size: 1,
                    cursor,
                },
            )
            .await
            .unwrap();
            assert_eq!(answer.page.items.len(), 1);
            let item = &answer.page.items[0];
            seen.push((
                item.kind,
                item.id,
                item.at,
                item.reason_code.clone(),
                item.reason.clone(),
                item.agent.is_some(),
            ));
            cursor = answer.page.next_cursor;
            assert_eq!(cursor.is_some(), step < 2);
        }
        assert_eq!(seen[0].0, lorebay_core::TaskOutcomeKind::Failed);
        assert_eq!(seen[0].3.as_deref(), Some("failed_by_agent"));
        assert_eq!(seen[0].4.as_deref(), Some("Missing manifest"));
        assert!(seen[0].5);
        assert_eq!(seen[1].2, seen[2].2);
        assert!(seen[1].1 > seen[2].1);
        let mut rest = [seen[1].0, seen[2].0];
        rest.sort_by_key(|kind| format!("{kind:?}"));
        assert_eq!(
            rest,
            [
                lorebay_core::TaskOutcomeKind::Declined,
                lorebay_core::TaskOutcomeKind::Returned,
            ]
        );
        for (_, _, _, code, reason, has_agent) in &seen[1..] {
            assert!(has_agent);
            assert!(code.is_some() || reason.is_some());
        }
    })
    .await;
}

async fn seed_three_outcomes(
    state: &lorebay_core::LibraryState,
    fixture: &Fixture,
    clock: &StepClock,
) {
    let returned = finished_with_clock(state, fixture, "Refund summary").await;
    let declined = finished_with_clock(state, fixture, "Duplicate notes").await;
    let failed = state
        .run_write(async |write| {
            let title = TaskTitle::try_from("Verify checksum".to_owned()).unwrap();
            create_task(write, &fixture.agent, SPACE, title).await
        })
        .await
        .unwrap();
    let return_input = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Check totals".to_owned()).unwrap())
        .build();
    state
        .run_write(async |write| {
            return_task(write, &fixture.person, target(&returned), return_input).await
        })
        .await
        .unwrap();
    let decline_input = DeclineTaskInput::builder()
        .version(1)
        .reason(TaskDeclineReason::NotNeeded)
        .build();
    state
        .run_write(async |write| {
            decline_task(write, &fixture.person, target(&declined), decline_input).await
        })
        .await
        .unwrap();
    // Advance once so the failure sorts before the two tied verdicts.
    clock.advance(60);
    let failure = TaskFailureInput::builder()
        .reason(TaskReason::try_from("Missing manifest".to_owned()).unwrap())
        .build();
    let finish_input = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(failure))
        .build();
    state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(&failed), finish_input).await
        })
        .await
        .unwrap();
}

async fn finished_with_clock(
    state: &lorebay_core::LibraryState,
    fixture: &Fixture,
    title: &str,
) -> CreatedTask {
    let task = state
        .run_write(async |write| {
            create_task(
                write,
                &fixture.agent,
                SPACE,
                TaskTitle::try_from(title.to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let draft = TaskResultDraft::builder()
        .headline(Some("Done".to_owned()))
        .build();
    let ending = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(draft).unwrap()),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), ending).await)
        .await
        .unwrap();
    task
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

#[tokio::test]
async fn returned_failed_changes_version_when_a_task_moves_between_pages() {
    databases(async |fixture| {
        fixture.space().await;
        let task = returned_on_goal(fixture).await;
        failed_unfiled(fixture).await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let state = fixture.state_with(Gates {
            clock: Some(clock),
            ..Gates::default()
        });
        let read = async |cursor| {
            read_returned_failed(
                &state,
                &fixture.person,
                named(Some(SPACE), None),
                (
                    Some("UTC"),
                    PageOptions {
                        page_size: 1,
                        cursor,
                    },
                ),
            )
            .await
            .unwrap()
        };
        let first = read(None).await;
        assert!(first.page.items[0].goal.is_some());
        let cursor = first.page.next_cursor.unwrap();
        let unchanged = read(Some(cursor.clone())).await;
        assert_eq!(unchanged.version, first.version);

        let changes = TaskChanges::builder().goal(TaskGoalChange::Unfiled).build();
        fixture
            .state
            .run_write(async |write| {
                change_task(
                    write,
                    &fixture.person,
                    TaskTarget {
                        path_space: None,
                        task_id: &task,
                    },
                    changes,
                )
                .await
            })
            .await
            .unwrap();

        let changed = read(Some(cursor)).await;
        assert_ne!(changed.version, first.version);
        let unfiled = &changed.page.items[0];
        assert!(unfiled.goal.is_none());
        assert_eq!(unfiled.periods[1].results_returned, 1);
        assert_eq!(unfiled.periods[1].tasks_failed, 1);
    })
    .await;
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
    let input = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Check the totals".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| {
            return_task(
                write,
                &fixture.person,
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
    id
}

async fn failed_unfiled(fixture: &Fixture) {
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

#[tokio::test]
async fn declined_work_leaves_latest_results_and_its_files_say_declined() {
    databases(async |fixture| {
        fixture.space().await;
        let kept = finished_with_file(fixture, "Payroll").await;
        accept(fixture, kept.task_id.expose()).await;
        let declined = finished_with_file(fixture, "Vendor refunds").await;
        let verdict = DeclineTaskInput::builder()
            .version(1)
            .reason(TaskDeclineReason::NotNeeded)
            .build();
        fixture
            .state
            .run_write(async |write| {
                decline_task(write, &fixture.person, target(&declined), verdict).await
            })
            .await
            .unwrap();

        let titles = latest_titles(fixture).await;
        let states = file_states(fixture).await;

        assert_eq!(titles, ["Payroll"]);
        let turned_down = Some(FileVersionState::Declined);
        assert_eq!(states["Vendor refunds"].0, [turned_down, turned_down]);
        assert_eq!(states["Payroll"].0, [Some(FileVersionState::Final), None]);
        assert_eq!(states["Vendor refunds"].1, ["declined", "declined"]);
        assert_search_file_states(fixture, FileVersionState::Declined).await;
    })
    .await;
}

#[tokio::test]
async fn canceled_work_leaves_latest_results_and_its_files_say_canceled() {
    databases(async |fixture| {
        fixture.space().await;
        let kept = finished_with_file(fixture, "Payroll").await;
        accept(fixture, kept.task_id.expose()).await;
        let canceled = finished_with_file(fixture, "Vendor refunds").await;
        return_and_cancel(fixture, &canceled).await;

        let titles = latest_titles(fixture).await;
        let states = file_states(fixture).await;

        assert_eq!(titles, ["Payroll"]);
        assert_eq!(
            states["Vendor refunds"].0[0],
            Some(FileVersionState::Canceled)
        );
        assert_eq!(states["Payroll"].0[0], Some(FileVersionState::Final));
        assert_eq!(states["Vendor refunds"].1, ["canceled", "canceled"]);
        assert_search_file_states(fixture, FileVersionState::Canceled).await;
    })
    .await;
}

async fn assert_search_file_states(fixture: &Fixture, expected: FileVersionState) {
    let state = fixture.state_with(Gates {
        surfaces: vec![FILE_SEARCH_SURFACE],
        ..Gates::default()
    });
    let query = FileSearchQuery::builder()
        .q("Vendor refunds")
        .filters(SpaceFileFilters::default())
        .sort(FileSearchSort::Best)
        .build();
    let found = search_space_files(&state, &fixture.person, "team", page(), query)
        .await
        .unwrap();
    assert_eq!(found.matches[0].count, 2);
    assert!(
        found.items[0]
            .files
            .iter()
            .all(|hit| hit.file.file.state == Some(expected))
    );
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

/// A finished task whose result holds a stored file and a link.
async fn finished_with_file(fixture: &Fixture, title: &str) -> CreatedTask {
    let task = fixture.task(title).await;
    let store = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
    finish_registration(fixture, &task, store).await;
    link(fixture, &fixture.agent, target(&task)).await;
    finish(fixture, &fixture.agent, task.task_id.expose(), None).await;
    task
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

/// Returns the finished result, takes the task again and cancels it.
async fn return_and_cancel(fixture: &Fixture, task: &CreatedTask) {
    let back = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Check the totals".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| return_task(write, &fixture.person, target(task), back).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| claim_task(write, &fixture.agent, target(task)).await)
        .await
        .unwrap();
    let cancel = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::Stopped,
            words: TaskReason::try_from("No longer needed".to_owned()).unwrap(),
            of: None,
        })
        .build();
    fixture
        .state
        .run_write(async |write| cancel_task(write, &fixture.agent, target(task), cancel).await)
        .await
        .unwrap();
}

async fn latest_titles(fixture: &Fixture) -> Vec<String> {
    list_latest_results(&fixture.state, &fixture.person, named(None, None), page())
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.task.title)
        .collect()
}

/// By task title: what the space's list says of the file and the link, and what reading the file
/// says of it and of its version.
async fn file_states(
    fixture: &Fixture,
) -> HashMap<String, (Vec<Option<FileVersionState>>, Vec<String>)> {
    let filters = SpaceFileFilters::default();
    let groups = list_space_files(&fixture.state, &fixture.person, "team", page(), filters)
        .await
        .unwrap()
        .items;
    let mut states = HashMap::new();
    for group in groups {
        let at = FileAt {
            space: "team",
            file: &group.files[0].file.id,
        };
        let read = read_space_file(&fixture.state, &fixture.streams, &fixture.person, at, None)
            .await
            .unwrap();
        let read = serde_json::to_value(read).unwrap();
        let read = [&read["state"], &read["versions"][0]["state"]]
            .map(|state| state.as_str().unwrap_or_default().to_owned());
        let listed = group.files.iter().map(|file| file.file.state).collect();
        states.insert(group.task.title, (listed, read.to_vec()));
    }
    states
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
