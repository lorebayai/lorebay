use std::slice::from_ref;
use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, erase,
};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::replay_file_deletion;
use super::tasks::replay_task_deletion;
use crate::repository::{PinLockRepository, lock_comments};
use crate::{Entitlements, Write};

const PART: &str = "core.record_deletion";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DeletedRecord {
    File { task_id: Uuid, person_id: Uuid },
    Task,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DeletedOfferOutcome {
    Settled {
        request_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold_id: Option<Uuid>,
        holder_person_id: Uuid,
        option_id: Option<Uuid>,
        decided_at_millis: i64,
        decision_id: Uuid,
    },
    Withdrawn {
        request_id: Uuid,
        actor_person_id: Option<Uuid>,
        decided_at_millis: i64,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RecordDeletion {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub id: Uuid,
    pub at_millis: i64,
    /// Database clock captured at live deletion for offer deadline comparisons on replay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub db_at_millis: Option<i64>,
    pub target: DeletedRecord,
    /// Exact offer outcomes settled or withdrawn during live task deletion, kept for replay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default = Vec::new())]
    pub offers: Vec<DeletedOfferOutcome>,
}

impl RecordDeletion {
    pub async fn record(self, write: &mut Write<'_>) -> anyhow::Result<()> {
        let Some(journal) = write.state().personal_context_erasure() else {
            return Ok(());
        };
        let kind = match self.target {
            DeletedRecord::File { .. } => ScopeKind::File,
            DeletedRecord::Task => ScopeKind::Record,
        };
        let erasure = Erasure::builder()
            .scope(Scope { kind, id: self.id })
            .tenant_id(Some(self.tenant_id))
            .space_id(Some(self.space_id))
            .cause(ErasureCause::Deletion)
            .class(PurgeClass::Hour)
            .build();
        let parts = ErasureParts::from([(PART.to_owned(), serde_json::to_value(self)?)]);
        let record = erase(
            write.transaction(),
            journal.registry(),
            from_ref(&erasure),
            &parts,
        )
        .await?;
        write.record_erasure(record);
        Ok(())
    }

    async fn replay(
        &self,
        tx: &DatabaseTransaction,
        entitlements: &dyn Entitlements,
    ) -> anyhow::Result<()> {
        let task_id = match self.target {
            DeletedRecord::File { task_id, .. } => task_id,
            DeletedRecord::Task => self.id,
        };
        // Replay may run after the space has been erased, so it only takes an existing pin lock.
        PinLockRepository(tx)
            .lock_existing(self.tenant_id, self.space_id)
            .await?;
        lock_comments(tx, self.tenant_id, task_id).await?;
        match self.target {
            DeletedRecord::File { person_id, .. } => {
                replay_file_deletion(tx, entitlements, self, task_id, person_id).await?
            }
            DeletedRecord::Task => replay_task_deletion(tx, entitlements, self).await?,
        }
        Ok(())
    }
}

/// Registers journal replay for file and task deletions.
pub fn record_deletion_purge_functions(
    entitlements: Arc<dyn Entitlements>,
) -> Vec<Arc<dyn PurgeFunction>> {
    [ScopeKind::File, ScopeKind::Record]
        .into_iter()
        .map(|kind| {
            Arc::new(RecordDeletionReplay {
                kind,
                entitlements: entitlements.clone(),
            }) as Arc<dyn PurgeFunction>
        })
        .collect()
}

struct RecordDeletionReplay {
    kind: ScopeKind,
    entitlements: Arc<dyn Entitlements>,
}

impl PurgeFunction for RecordDeletionReplay {
    fn name(&self) -> &'static str {
        PART
    }

    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        // The deleting write and journal replay remove source rows before the purge runs.
        async {
            Ok(PurgeStep {
                done: true,
                last_key: None,
            })
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            let deletion: RecordDeletion =
                serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            deletion
                .replay(tx, self.entitlements.as_ref())
                .await
                .map_err(StorageError::Other)
        }
        .boxed()
    }
}
