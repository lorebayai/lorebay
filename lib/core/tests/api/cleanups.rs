use futures_util::poll;
use lorebay_lib_core::{
    AGENT_FILE_CLEANUP_BATCH_SIZE, AgentFileCleanupError, CleanupResult, LibraryState,
    remove_abandoned_agent_files, remove_orphaned_files,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::helpers::{Fixture, Gates, Pause, register, with_postgres};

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
            .execute(
                Query::update()
                    .table(Alias::new("space_agent_file"))
                    .value(Alias::new("created_at"), Expr::value(0_i64)),
            )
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
        let locations = kind
            .prepare(fixture, AGENT_FILE_CLEANUP_BATCH_SIZE + 1)
            .await;
        let first = kind.run(&fixture.state).await.unwrap();
        assert_eq!(first.removed, AGENT_FILE_CLEANUP_BATCH_SIZE as u64);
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
