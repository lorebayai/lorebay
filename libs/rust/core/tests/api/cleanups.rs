use chrono::DateTime;
use futures_util::poll;
use lorebay_core::{
    AgentFileCleanupError, Caller, CleanupResult, LibraryState, TenantKind, WriteOperation,
    remove_abandoned_agent_files, remove_orphaned_files,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Pause, Records, assert_system_records, capture_cleanup, cleanup_rows,
    known_file_refs, next_pid, register, with_postgres, with_sqlite,
};

type CleanupCall = JoinHandle<Result<CleanupResult, AgentFileCleanupError>>;

#[derive(Clone, Copy)]
enum Kind {
    Abandoned,
    Orphaned,
}

impl Kind {
    fn operation(self) -> WriteOperation {
        match self {
            Self::Abandoned => WriteOperation::RemoveAbandonedAgentFiles,
            Self::Orphaned => WriteOperation::RemoveOrphanedFiles,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Abandoned => "abandoned_agent_files",
            Self::Orphaned => "orphaned_files",
        }
    }

    async fn run(self, state: &LibraryState) -> Result<CleanupResult, AgentFileCleanupError> {
        match self {
            Self::Abandoned => remove_abandoned_agent_files(state).await,
            Self::Orphaned => remove_orphaned_files(state).await,
        }
    }

    fn spawn(self, state: LibraryState) -> CleanupCall {
        tokio::spawn(async move { self.run(&state).await })
    }

    async fn prepare(self, fixture: &Fixture, count: usize) -> Vec<String> {
        if matches!(self, Self::Orphaned) {
            return fixture.storage.orphaned(count);
        }
        fixture.space().await;
        let task = fixture.task("Cleanup").await;
        let mut locations = Vec::new();
        for _ in 0..count {
            let item = register(&fixture.state, &fixture.agent, &task).await;
            locations.push(fixture.storage.upload(&item, b"abandoned"));
        }
        age_files(fixture).await;
        locations
    }
}

#[tokio::test]
async fn remove_abandoned_agent_files_rolls_back_cancelled_batch_and_resumes() {
    cancellation(Kind::Abandoned).await;
}

#[tokio::test]
async fn remove_orphaned_files_rolls_back_cancelled_batch_and_resumes() {
    cancellation(Kind::Orphaned).await;
}

#[tokio::test]
async fn remove_abandoned_agent_files_removes_each_file_once_when_calls_overlap() {
    overlap(Kind::Abandoned).await;
}

#[tokio::test]
async fn remove_orphaned_files_removes_each_file_once_when_calls_overlap() {
    overlap(Kind::Orphaned).await;
}

#[tokio::test]
async fn remove_abandoned_agent_files_reports_more_work_and_resumes_from_database() {
    continuation(Kind::Abandoned).await;
}

#[tokio::test]
async fn remove_orphaned_files_reports_more_work_and_resumes_from_database() {
    continuation(Kind::Orphaned).await;
}

#[tokio::test]
async fn remove_abandoned_agent_files_resumes_after_acknowledged_prefix_when_deadline_expires() {
    slow_deletion(Kind::Abandoned).await;
}

#[tokio::test]
async fn remove_orphaned_files_resumes_after_acknowledged_prefix_when_deadline_expires() {
    slow_deletion(Kind::Orphaned).await;
}

#[tokio::test]
async fn remove_abandoned_agent_files_continues_after_refused_location() {
    refusal(Kind::Abandoned).await;
}

#[tokio::test]
async fn remove_orphaned_files_continues_after_refused_location() {
    refusal(Kind::Orphaned).await;
}

#[tokio::test]
async fn remove_abandoned_agent_files_progresses_while_orphan_listing_is_pending() {
    with_postgres(async |fixture| {
        let locations = Kind::Abandoned.prepare(fixture, 1).await;
        let pause = Pause::default();
        fixture.storage.pause_list(pause.gate());
        let orphan = Kind::Orphaned.spawn(fixture.state.clone());
        pause.reached().await;
        let abandoned = timeout(Duration::from_secs(21), Kind::Abandoned.run(&fixture.state))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(abandoned.removed, 1);
        assert_removed(fixture, &locations);
        pause.release();
        orphan.await.unwrap().unwrap();
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "scenario assertions verify persisted progress at the real deadline"
)]
async fn slow_deletion(kind: Kind) {
    with_postgres(async |fixture| {
        let locations = kind.prepare(fixture, 3).await;
        let pause = Pause::default();
        fixture.storage.pause_delete_number(2, pause.gate());
        let call = kind.spawn(fixture.state.clone());
        pause.reached().await;
        let result = timeout(Duration::from_secs(21), call)
            .await
            .expect("production deadline must cancel the second delete")
            .unwrap()
            .unwrap();
        assert_eq!(result.removed, 1);
        assert!(result.work_left);
        assert_eq!(
            rows(&fixture.database, "space_cleanup_file").await,
            2,
            "successful prefix must be acknowledged before the deadline"
        );
        let first = locations
            .iter()
            .find(|location| {
                !fixture.storage.contains(location, b"abandoned")
                    && !fixture.storage.contains(location, b"orphan")
            })
            .unwrap();
        let fresh = fixture.state_with(Gates::default(), false);
        let next = kind.run(&fresh).await.unwrap();
        assert_eq!(next.removed, 2);
        assert!(!next.work_left);
        assert_eq!(fixture.storage.attempts(first), 1);
        assert_removed(fixture, &locations);
    })
    .await;
}

async fn refusal(kind: Kind) {
    with_postgres(async |fixture| refusal_case(fixture, kind).await).await;
    with_sqlite(async |fixture, _| refusal_case(fixture, kind).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions must fail on an unexpected result"
)]
async fn cancellation(kind: Kind) {
    with_postgres(async |fixture| {
        let locations = kind.prepare(fixture, 3).await;
        let pause = Pause::default();
        let cleaner = fixture.state_with(
            Gates {
                before_commit_number: Some((2, pause.gate())),
                ..Gates::default()
            },
            false,
        );
        let call = kind.spawn(cleaner);
        pause.reached().await;
        call.abort();
        assert!(call.await.unwrap_err().is_cancelled());
        assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
        if matches!(kind, Kind::Abandoned) {
            assert_eq!(rows(&fixture.database, "space_agent_file").await, 3);
        }
        assert_eq!(fixture.storage.deletes(), 0);
        cancel_pending_deletion(fixture, kind).await;
        let fresh = fixture.state_with(Gates::default(), false);
        let result = kind.run(&fresh).await.unwrap();
        assert_eq!(result.removed, 3);
        assert!(!result.work_left);
        assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
        assert_removed(fixture, &locations);
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions must fail on an unexpected result"
)]
async fn cancel_pending_deletion(fixture: &Fixture, kind: Kind) {
    let pause = Pause::default();
    fixture.storage.pause_delete(pause.gate());
    let call = kind.spawn(fixture.state_with(Gates::default(), false));
    pause.reached().await;
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 3);
    if matches!(kind, Kind::Abandoned) {
        assert_eq!(rows(&fixture.database, "space_agent_file").await, 0);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions must fail on an unexpected result"
)]
async fn overlap(kind: Kind) {
    with_postgres(async |fixture| {
        let locations = kind.prepare(fixture, 3).await;
        let pause = Pause::default();
        fixture.storage.pause_delete(pause.gate());
        let first = kind.spawn(fixture.state.clone());
        pause.reached().await;
        let second = kind.run(&fixture.state);
        tokio::pin!(second);
        assert!(poll!(second.as_mut()).is_pending());
        pause.release();
        let first = first.await.unwrap().unwrap();
        let second = second.await.unwrap();
        assert_eq!(first.removed + second.removed, 3);
        assert_eq!(fixture.storage.deletes(), 3);
        assert_removed(fixture, &locations);
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions must fail on an unexpected result"
)]
async fn continuation(kind: Kind) {
    with_postgres(async |fixture| {
        let locations = kind.prepare(fixture, 101).await;
        let records = Records::default();
        let state = fixture.state_with(
            Gates {
                records: Some(records.clone()),
                ..Gates::default()
            },
            false,
        );
        let mut expected = known_file_refs(fixture).await;
        expected.sort_by_key(|(_, refs)| refs.record.as_ref().unwrap().id);
        expected.truncate(100);
        let (first, queued) = capture_cleanup(fixture, kind.name(), || kind.spawn(state)).await;
        assert_system_records(
            &records,
            &queued,
            (
                102,
                2,
                if matches!(kind, Kind::Abandoned) {
                    1
                } else {
                    2
                },
            ),
            kind.operation(),
            &expected,
        );
        assert_eq!(first.removed, 100);
        assert!(first.work_left);
        deadline(fixture, kind).await;
        let fresh = fixture.state_with(Gates::default(), false);
        let second = kind.run(&fresh).await.unwrap();
        assert_eq!(second.removed, 1);
        assert!(!second.work_left);
        assert_eq!(fixture.storage.deletes(), locations.len());
        assert_removed(fixture, &locations);
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "the scenario asserts a bounded successful response"
)]
async fn deadline(fixture: &Fixture, kind: Kind) {
    let pause = Pause::default();
    let state = fixture.state_with(
        Gates {
            before_commit: Some(pause.gate()),
            ..Gates::default()
        },
        false,
    );
    let call = kind.spawn(state);
    pause.reached().await;
    let result = timeout(Duration::from_secs(21), call)
        .await
        .expect("cleanup must return within its production 20-second bound")
        .unwrap()
        .unwrap();
    assert_eq!(result.removed, 0);
    assert!(result.work_left);
}

fn assert_removed(fixture: &Fixture, locations: &[String]) {
    for location in locations {
        assert!(!fixture.storage.contains(location, b"abandoned"));
        assert!(!fixture.storage.contains(location, b"orphan"));
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions must fail on an unexpected result"
)]
async fn rows(database: &DatabaseConnection, table: &str) -> i64 {
    database
        .query_one(
            Query::select()
                .expr(Expr::col(Alias::new("id")).count())
                .from(Alias::new(table)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
async fn remove_orphaned_files_omits_duplicate_enqueue_and_repeated_ack_records() {
    with_postgres(async |fixture| concurrent_pages(fixture, fixture).await).await;
    with_sqlite(async |fixture, other| concurrent_pages(fixture, other).await).await;
}

#[tokio::test]
async fn remove_abandoned_agent_files_resumes_mixed_tenant_page_after_group_commit() {
    with_postgres(async |fixture| mixed_page(fixture).await).await;
    with_sqlite(async |fixture, _| mixed_page(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario setup creates a second real tenant and expired upload"
)]
async fn second_person(fixture: &Fixture, slug: &str) -> Caller {
    use lorebay_core::{
        Caller, NewTenant, PersonDetails, TenantDetails, add_person, create_tenant,
    };
    let tenant = Uuid::now_v7().to_string();
    let person = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            create_tenant(
                write,
                None,
                NewTenant::builder()
                    .id(&tenant)
                    .creator_person_id(None)
                    .details(
                        TenantDetails::new("Other".into(), slug.to_owned().try_into().unwrap())
                            .unwrap(),
                    )
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &tenant,
                TenantKind::Org,
                &person,
                PersonDetails::new("other".into(), "Other".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    Caller {
        tenant_id: tenant,
        person_id: person,
        agent_name: None,
        tenant_kind: TenantKind::Org,
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario creates an expired upload in another tenant"
)]
async fn second_tenant_file(fixture: &Fixture, slug: &str) -> Caller {
    use super::helpers::{SPACE, new_space, title};
    use lorebay_core::{Caller, create_task};
    let caller = second_person(fixture, slug).await;
    fixture
        .state
        .run_write(async |write| new_space(write, &caller, SPACE).await)
        .await
        .unwrap();
    let caller = Caller {
        agent_name: Some("worker".into()),
        ..caller
    };
    let task = fixture
        .state
        .run_write(async |write| create_task(write, &caller, SPACE, title("Other task")).await)
        .await
        .unwrap();
    let file = register(&fixture.state, &caller, &task).await;
    fixture.storage.upload(&file, b"abandoned");
    age_files(fixture).await;
    caller
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies database effects independently of failed byte attempts on both engines"
)]
async fn refusal_case(fixture: &Fixture, kind: Kind) {
    let locations = kind.prepare(fixture, 3).await;
    let expected = known_file_refs(fixture).await;
    fixture.storage.refuse(&locations[0]);
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let (result, queued) =
        capture_cleanup(fixture, kind.name(), || kind.spawn(state.clone())).await;
    assert_eq!(result.removed, 2);
    assert!(!result.work_left);
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
    assert_removed(fixture, &locations[1..]);
    assert!(
        fixture.storage.contains(&locations[0], b"orphan")
            || fixture.storage.contains(&locations[0], b"abandoned")
    );
    assert_system_records(
        &records,
        &queued,
        (
            5,
            2,
            if matches!(kind, Kind::Abandoned) {
                1
            } else {
                2
            },
        ),
        kind.operation(),
        &expected,
    );
    records.lock().unwrap().clear();
    fixture.storage.age();
    let (next, queued) = capture_cleanup(fixture, Kind::Orphaned.name(), || {
        Kind::Orphaned.spawn(state)
    })
    .await;
    assert_eq!(next.removed, 0);
    assert!(!next.work_left);
    assert_eq!(fixture.storage.attempts(&locations[0]), 2);
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
    assert_system_records(
        &records,
        &queued,
        (3, 2, 2),
        WriteOperation::RemoveOrphanedFiles,
        &[],
    );
}

#[expect(
    clippy::unwrap_used,
    clippy::too_many_lines,
    reason = "scenario compares both actual tenant groups and every durable cleanup boundary"
)]
async fn mixed_page(fixture: &Fixture) {
    Kind::Abandoned.prepare(fixture, 1).await;
    for slug in ["other-tenant", "third-tenant"] {
        second_tenant_file(fixture, slug).await;
    }
    use super::helpers::TENANT_ID;
    use lorebay_core::delete_tenant;
    let mut expected = known_file_refs(fixture).await;
    expected.retain(|(tenant, _)| tenant != TENANT_ID);
    let records = Records::default();
    let pause = Pause::default();
    let selected = Pause::default();
    let state = fixture.state_with(
        Gates {
            before_begin: Some(selected.gate()),
            before_commit_number: Some((4, pause.gate())),
            records: Some(records.clone()),
            ..Gates::default()
        },
        false,
    );
    let call = Kind::Abandoned.spawn(state);
    selected.reached().await;
    selected.release();
    selected.reached().await;
    fixture
        .state
        .run_write(async |write| delete_tenant(write, None, TENANT_ID, TenantKind::Org).await)
        .await
        .unwrap();
    for _ in 0..2 {
        selected.release();
        selected.reached().await;
    }
    selected.release();
    pause.reached().await;
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    assert_eq!(rows(&fixture.database, "space_agent_file").await, 2);
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 1);
    let state = fixture.recording_state(&records);
    let (first, mut queued) = capture_cleanup(fixture, Kind::Abandoned.name(), || {
        Kind::Abandoned.spawn(state.clone())
    })
    .await;
    assert!(first.work_left);
    let (second, last) = capture_cleanup(fixture, Kind::Abandoned.name(), || {
        Kind::Abandoned.spawn(state.clone())
    })
    .await;
    assert!(!second.work_left);
    assert_eq!(queued.0, last.0);
    queued.1.extend(last.1);
    assert_eq!(rows(&fixture.database, "space_agent_file").await, 1);
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
    assert_eq!(fixture.storage.deletes(), 2);
    assert_system_records(
        &records,
        &queued,
        (4, 2, 1),
        WriteOperation::RemoveAbandonedAgentFiles,
        &expected,
    );
    assert!(records.lock().unwrap().iter().all(|records| {
        records
            .windows(2)
            .all(|pair| pair[0].scope == pair[1].scope)
    }));
    records.lock().unwrap().clear();
    let skipped = Kind::Abandoned.run(&state).await.unwrap();
    assert_eq!(skipped.removed, 0);
    assert!(!skipped.work_left);
    assert_eq!(rows(&fixture.database, "space_agent_file").await, 1);
    let operation = WriteOperation::RemoveAbandonedAgentFiles;
    assert_system_records(&records, &queued, (2, 2, 0), operation, &[]);
    retained_prefix(fixture).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies retained-page progress at the real deadline"
)]
async fn retained_prefix(fixture: &Fixture) {
    use lorebay_core::{WriteScope, delete_tenant};
    let retained = rows(&fixture.database, "space_agent_file").await;
    let deleted = fixture.storage.deletes();
    for index in 0..100 {
        let caller = second_tenant_file(fixture, &format!("retained-{index}")).await;
        let tenant = &caller.tenant_id;
        fixture
            .state
            .run_write(async |write| delete_tenant(write, None, tenant, TenantKind::Org).await)
            .await
            .unwrap();
    }
    let live = second_tenant_file(fixture, "live-after-retained").await;
    let files = known_file_refs(fixture).await;
    let expected = files.iter().find(|row| row.0 == live.tenant_id).unwrap();
    let live_id = expected.1.record.as_ref().unwrap().id;
    assert!(files.len() > 100);
    assert!(
        files
            .iter()
            .filter(|(tenant, _)| tenant != &live.tenant_id)
            .all(|(_, refs)| refs.record.as_ref().unwrap().id < live_id)
    );
    let records = Records::default();
    let state = fixture.state_with(
        Gates {
            empty_commit_delay: Some(Duration::from_millis(210)),
            records: Some(records.clone()),
            ..Gates::default()
        },
        false,
    );
    let first = Kind::Abandoned.run(&state).await.unwrap();
    let second = Kind::Abandoned.run(&state).await.unwrap();
    assert_eq!(
        (first.removed, second.removed),
        (1, 0),
        "retained prefix must not strand both calls on the same page"
    );
    assert!(!first.work_left && !second.work_left);
    assert_eq!(
        rows(&fixture.database, "space_agent_file").await,
        retained + 100
    );
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
    assert_eq!(fixture.storage.deletes(), deleted + 1);
    let committed = records.lock().unwrap();
    let owners: Vec<_> = committed
        .iter()
        .flatten()
        .inspect(|record| assert!(!matches!(record.scope, WriteScope::Account(_))))
        .filter_map(|record| match &record.scope {
            WriteScope::Tenant(tenant) => Some((tenant.clone(), record.refs[0].clone())),
            WriteScope::SystemCleanup | WriteScope::Account(_) => None,
        })
        .collect();
    assert_eq!(owners, vec![expected.clone()]);
}

async fn concurrent_pages(fixture: &Fixture, other: &Fixture) {
    for count in [1, 0] {
        concurrent_page(fixture, other, count).await;
    }
}

async fn concurrent_page(fixture: &Fixture, other: &Fixture, count: usize) {
    fixture.storage.orphaned(count);
    let records = Records::default();
    let first_list = Pause::default();
    let second_list = Pause::default();
    let first_commit = Pause::default();
    let second_commit = Pause::default();
    let deleting = Pause::default();
    let first = scan_at_list(
        fixture,
        &fixture.database,
        Gates {
            before_commit_number: Some((2, first_commit.gate())),
            records: Some(records.clone()),
            ..Gates::default()
        },
        &first_list,
    )
    .await;
    let (report, mut pids) = mpsc::unbounded_channel();
    let begun = Arc::new(Notify::new());
    let finished = Arc::new(Notify::new());
    let postgres = fixture.database.get_database_backend() == DbBackend::Postgres;
    let second = scan_at_list(
        fixture,
        &other.database,
        Gates {
            before_commit_number: Some((2, second_commit.gate())),
            records: Some(records.clone()),
            report_pid: postgres.then_some(report),
            begin_started: Some(begun.clone()),
            begin_finished: Some(finished.clone()),
            ..Gates::default()
        },
        &second_list,
    )
    .await;
    if postgres {
        next_pid(&mut pids).await;
    } else {
        begun.notified().await;
        finished.notified().await;
    }
    first_list.release();
    first_commit.reached().await;
    second_list.release();
    wait_writer(fixture, &mut pids, &begun, &finished).await;
    if count > 0 {
        fixture.storage.pause_delete(deleting.gate());
    }
    finish_pages(
        fixture,
        (first, second),
        (&first_commit, &second_commit, &deleting),
        &records,
        count,
    )
    .await;
}

async fn scan_at_list(
    fixture: &Fixture,
    database: &DatabaseConnection,
    gates: Gates,
    listing: &Pause,
) -> CleanupCall {
    fixture.storage.pause_list(listing.gate());
    let call = Kind::Orphaned.spawn(fixture.state_on(database, gates));
    listing.reached().await;
    call
}

async fn wait_writer(
    fixture: &Fixture,
    pids: &mut mpsc::UnboundedReceiver<i32>,
    begun: &Notify,
    finished: &Notify,
) {
    if fixture.database.get_database_backend() == DbBackend::Postgres {
        fixture.wait_for_lock(next_pid(pids).await).await;
    } else {
        begun.notified().await;
        assert!(
            timeout(Duration::from_millis(100), finished.notified())
                .await
                .is_err()
        );
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario finishes both committed pages and checks exact database-effect records"
)]
async fn finish_pages(
    fixture: &Fixture,
    calls: (CleanupCall, CleanupCall),
    gates: (&Pause, &Pause, &Pause),
    records: &Records,
    count: usize,
) {
    let (first, second) = calls;
    let (first_commit, second_commit, deleting) = gates;
    first_commit.release();
    second_commit.reached().await;
    if count > 0 {
        deleting.reached().await;
    }
    let queued = cleanup_rows(fixture, Kind::Orphaned.name()).await;
    assert_eq!(queued.1.len(), count);
    second_commit.release();
    second.await.unwrap().unwrap();
    if count > 0 {
        deleting.release();
    }
    first.await.unwrap().unwrap();
    assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
    let (commits, empty, changed) = if count > 0 { (6, 3, 3) } else { (4, 2, 2) };
    {
        let commits_observed = records.lock().unwrap();
        assert_eq!(commits_observed.len(), commits);
        assert_eq!(
            commits_observed
                .iter()
                .filter(|records| records.is_empty())
                .count(),
            empty
        );
    }
    assert_system_records(
        records,
        &queued,
        (changed, 2, 2),
        WriteOperation::RemoveOrphanedFiles,
        &[],
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario seeds expired uploads that the API cannot create"
)]
async fn age_files(fixture: &Fixture) {
    fixture
        .database
        .execute(Query::update().table(Alias::new("space_agent_file")).value(
            Alias::new("created_at"),
            Expr::value(DateTime::UNIX_EPOCH.fixed_offset()),
        ))
        .await
        .unwrap();
}
