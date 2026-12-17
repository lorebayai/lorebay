use std::sync::atomic::{AtomicBool, Ordering};

use sea_orm::{DatabaseConnection, DbBackend, ExecResult, QueryResult, Statement};
use sea_orm_migration::async_trait;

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
