use std::slice::from_ref;
use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, erase,
};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::Write;
use crate::repository::{
    AgentArrivalRepository, AgentDepartureNoticeRepository, MemberRepository, SpaceSlugRepository,
};

/// Registers the cleanup replayed when a deleted space's tombstone is restored.
pub fn space_rows_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(SpaceRowsPurge)]
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct SpaceRows {
    space_id: Uuid,
    at_millis: i64,
}

impl SpaceRows {
    pub(super) async fn erase(&self, write: &mut Write<'_>, tenant: Uuid) -> anyhow::Result<()> {
        let journal = write.personal_context_erasure()?;
        let erasure = Erasure::builder()
            .scope(Scope {
                kind: ScopeKind::Space,
                id: self.space_id,
            })
            .tenant_id(Some(tenant))
            .space_id(Some(self.space_id))
            .cause(ErasureCause::Deletion)
            .class(PurgeClass::Day)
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
}

pub(super) async fn end_space_access(
    tx: &DatabaseTransaction,
    rows: &SpaceRows,
) -> Result<(), DbErr> {
    MemberRepository::builder()
        .connection(tx)
        .build()
        .remove_people_for_space(rows.space_id, rows.at_millis)
        .await?;
    SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(rows.space_id)
        .await?;
    AgentArrivalRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(rows.space_id)
        .await?;
    AgentDepartureNoticeRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(rows.space_id)
        .await?;
    Ok(())
}

const PART: &str = "core.space_rows";

struct SpaceRowsPurge;

impl PurgeFunction for SpaceRowsPurge {
    fn name(&self) -> &'static str {
        PART
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Space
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
        // TODO(#844): Purge the deleted space's remaining rows in batches.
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
            let rows = serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            end_space_access(tx, &rows)
                .await
                .map_err(anyhow::Error::from)?;
            Ok(())
        }
        .boxed()
    }
}
