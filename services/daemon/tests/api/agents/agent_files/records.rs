use std::sync::Arc;

use lorebay_core::{AllowAll, file_location_owners, file_purge_functions};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
};
use sea_orm::{SqliteTransactionMode, TransactionOptions, TransactionTrait};

use crate::helpers::Server;

pub(crate) async fn erase_version(server: &Server, id: &str) {
    let db = server.open_database().await;
    // SQLite fails a read transaction's upgrade to a write at once, with no busy wait, while the server writes.
    let tx = db
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    let registry = ErasureRegistry::new(
        file_purge_functions(
            Arc::new(AllowAll),
            lorebay_core::EventLog::new(vec![], lorebay_core::EventWake::default()),
        ),
        file_location_owners(),
    )
    .unwrap();
    erase(
        &tx,
        &registry,
        &[Erasure {
            covers_record: None,
            scope: Scope {
                kind: ScopeKind::Version,
                id: id.parse().unwrap(),
            },
            tenant_id: None,
            space_id: None,
            cause: ErasureCause::Deletion,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
