use std::sync::atomic::{AtomicBool, Ordering};

use sea_orm::{
    AccessMode, DatabaseConnection, DbBackend, ExecResult, IsolationLevel, QueryResult, Statement,
    TransactionTrait,
};
use sea_orm_migration::async_trait;

use super::super::super::helpers::wait_for_database_lock_waiters;
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn moment_facts_omit_names_when_purge_commits_during_read() {
    on_both_backends(async |db| {
        let [removed, survivor] = [(); 2].map(|()| Uuid::now_v7());
        let ev = event(KIND, Utc::now());
        let names = named(&[(removed, "Removed"), (survivor, "Survivor")]);
        keep_and_append(db, &ev, &record_names(&ev, &names)).await;
        let connection = PurgeAfterRead {
            db,
            removed,
            first: AtomicBool::new(true),
        };
        assert_eq!(
            moment_facts(&connection, &tenant_audit(), &[ev.id])
                .await
                .unwrap(),
            HashMap::from([(ev.id, named(&[(survivor, "Survivor")]))]),
            "a purge between reading names and checking tombstones cannot return erased text"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn event_retention_serializes_with_fact_purge_on_postgres() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("sqlite") {
        return;
    }
    on_both_backends(async |db| {
        let now = Utc::now();
        let removed = Uuid::now_v7();
        let [older, newer] = retention_cross_path_facts(db, now, removed).await;
        let function = moment_fact_purge_functions()
            .into_iter()
            .find(|f| f.scope_kind() == ScopeKind::Record && f.cause() == ErasureCause::Removal)
            .unwrap();
        let tx = db
            .database
            .connection()
            .begin_with_config(
                Some(IsolationLevel::ReadCommitted),
                Some(AccessMode::ReadWrite),
            )
            .await
            .unwrap();
        hold_moment_facts(&tx, older.id, now + TimeDelta::hours(36))
            .await
            .unwrap();
        let retention = start_retention_at(db, now + TimeDelta::days(2)).await;
        let result = purge_after_retention_waits(db, &tx, &*function, removed).await;
        let ended = if result.is_ok() {
            tx.commit().await
        } else {
            tx.rollback().await
        };
        let deleted = result.is_ok()
            && ended.is_ok()
            && eventually(WAIT, async || {
                event_ids(db).await.is_ok_and(|ids| ids.is_empty())
            })
            .await;
        retention.stop().await;
        assert!(
            result.is_ok(),
            "purge must finish while retention waits on its fact: {result:?}"
        );
        ended.unwrap();
        assert!(deleted, "retention must finish after the purge commits");
        assert!(
            read(db, &tenant_audit(), &[older.id, newer.id])
                .await
                .is_empty()
        );
    })
    .await;
}

async fn purge_after_retention_waits(
    db: &EventsDatabase,
    tx: &DatabaseTransaction,
    function: &dyn PurgeFunction,
    removed: Uuid,
) -> Result<PurgeStep, StorageError> {
    wait_for_database_lock_waiters(db.database.connection(), 1, |queries| {
        queries[0].contains("moment_fact")
    })
    .await
    .map_err(StorageError::Other)?;
    tx.execute(
        Query::select().expr(Func::cust(Alias::new("set_config")).args([
            "lock_timeout".into(),
            "500ms".into(),
            true.into(),
        ])),
    )
    .await
    .map_err(|error| StorageError::Other(error.into()))?;
    function
        .purge(
            tx,
            &PurgeRequest {
                scope: &Scope {
                    kind: ScopeKind::Record,
                    id: removed,
                },
                from: None,
                to: None,
                class: PurgeClass::Hour,
            },
        )
        .await
}

async fn retention_cross_path_facts(
    db: &EventsDatabase,
    now: DateTime<Utc>,
    removed: Uuid,
) -> [Event; 2] {
    let older = event(KIND, now - TimeDelta::days(91));
    let names = named(&[(removed, "Removed")]);
    keep_and_append(db, &older, &record_names(&older, &names)).await;
    hold(db, &[older.id], now + TimeDelta::days(1)).await;
    assert!(sweep_until(db, now, async || event_ids(db).await.unwrap().is_empty()).await);
    assert_eq!(kept(db, &[older.id]).await, [older.id]);
    let newer = event(KIND, now - TimeDelta::days(91));
    assert!(older.id < newer.id);
    keep_and_append(db, &newer, &record_names(&newer, &names)).await;
    [older, newer]
}

struct PurgeAfterRead<'a> {
    db: &'a EventsDatabase,
    removed: Uuid,
    first: AtomicBool,
}

impl PurgeAfterRead<'_> {
    fn connection(&self) -> &DatabaseConnection {
        self.db.database.connection()
    }
}

#[async_trait::async_trait]
impl ConnectionTrait for PurgeAfterRead<'_> {
    fn get_database_backend(&self) -> DbBackend {
        self.connection().get_database_backend()
    }

    async fn execute_raw(&self, stmt: Statement) -> Result<ExecResult, DbErr> {
        self.connection().execute_raw(stmt).await
    }

    async fn execute_unprepared(&self, _sql: &str) -> Result<ExecResult, DbErr> {
        Err(DbErr::Custom("unprepared SQL is not supported".into()))
    }

    async fn query_one_raw(&self, stmt: Statement) -> Result<Option<QueryResult>, DbErr> {
        self.connection().query_one_raw(stmt).await
    }

    async fn query_all_raw(&self, stmt: Statement) -> Result<Vec<QueryResult>, DbErr> {
        let rows = self.connection().query_all_raw(stmt).await?;
        if self.first.swap(false, Ordering::SeqCst) {
            let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
            apply_erasures(
                self.db,
                &registry,
                &[erasure(
                    ScopeKind::Record,
                    self.removed,
                    None,
                    ErasureCause::Removal,
                )],
            )
            .await;
            let function = moment_fact_purge_functions()
                .into_iter()
                .find(|f| f.scope_kind() == ScopeKind::Record && f.cause() == ErasureCause::Removal)
                .unwrap();
            purge_fact_scope(
                self.db,
                &*function,
                Scope {
                    kind: ScopeKind::Record,
                    id: self.removed,
                },
                None,
            )
            .await;
        }
        Ok(rows)
    }
}
