use chrono::DateTime;
use futures_util::poll;
use lorebay_core::{
    AgentFileCleanupError, CleanupResult, LibraryState, remove_abandoned_agent_files,
    remove_orphaned_files,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::helpers::{Fixture, Gates, Pause, Records, register, with_postgres};

#[derive(Clone, Copy)]
enum Kind {
    Abandoned,
    Orphaned,
}

impl Kind {
    async fn run(self, state: &LibraryState) -> Result<CleanupResult, AgentFileCleanupError> {
        match self {
            Self::Abandoned => remove_abandoned_agent_files(state).await,
            Self::Orphaned => remove_orphaned_files(state).await,
        }
    }

    fn spawn(
        self,
        state: LibraryState,
    ) -> JoinHandle<Result<CleanupResult, AgentFileCleanupError>> {
        tokio::spawn(async move { self.run(&state).await })
    }

    #[expect(
        clippy::unwrap_used,
        reason = "scenario setup must fail on an invalid fixture"
    )]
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
        fixture
            .database
            .execute(Query::update().table(Alias::new("space_agent_file")).value(
                Alias::new("created_at"),
                Expr::value(DateTime::UNIX_EPOCH.fixed_offset()),
            ))
            .await
            .unwrap();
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

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions verify a refused location does not block continuation"
)]
async fn refusal(kind: Kind) {
    with_postgres(async |fixture| {
        let locations = kind.prepare(fixture, 3).await;
        fixture.storage.refuse(&locations[0]);
        let result = kind.run(&fixture.state).await.unwrap();
        assert_eq!(result.removed, 2);
        assert!(!result.work_left);
        assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
        assert_removed(fixture, &locations[1..]);
        assert!(
            fixture.storage.contains(&locations[0], b"orphan")
                || fixture.storage.contains(&locations[0], b"abandoned")
        );
        fixture.storage.age();
        let next = Kind::Orphaned.run(&fixture.state).await.unwrap();
        assert_eq!(next.removed, 0);
        assert!(!next.work_left);
        assert_eq!(fixture.storage.attempts(&locations[0]), 2);
        assert_eq!(rows(&fixture.database, "space_cleanup_file").await, 0);
    })
    .await;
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
        let first = kind.run(&state).await.unwrap();
        assert!(
            records.lock().unwrap()[0].is_empty(),
            "initializing scan bookkeeping must not record a content change"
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
