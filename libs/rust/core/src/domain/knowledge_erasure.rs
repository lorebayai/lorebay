use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, erase,
};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QuerySelect};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::Write;
use crate::entity::{
    space_knowledge as entry, space_knowledge_mark as mark,
    space_knowledge_mark_outcome as mark_outcome, space_knowledge_proposal as proposal,
    space_knowledge_proposal_revision as revision, space_knowledge_version as version,
    space_request_relay as relay, space_step_up as step_up, space_task_knowledge as task_knowledge,
};

use crate::repository::{NameKind, SearchNameRepository};

const PART: &str = "core.knowledge_erasure";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct KnowledgeErasure {
    entry: Uuid,
    tenant: Uuid,
    proposals: Vec<Uuid>,
    versions: Vec<Uuid>,
    requests: Vec<Uuid>,
}

impl KnowledgeErasure {
    pub(super) async fn read(
        tx: &DatabaseTransaction,
        entry: &entry::Model,
    ) -> Result<Self, DbErr> {
        let children = proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(entry.tenant_id))
            .filter(proposal::Column::KnowledgeId.eq(entry.id))
            .all(tx)
            .await?;
        let parents = children
            .iter()
            .map(|child| child.request_id)
            .collect::<BTreeSet<_>>();
        let remaining = proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(entry.tenant_id))
            .select_only()
            .column(proposal::Column::RequestId)
            .filter(proposal::Column::RequestId.is_in(parents.iter().copied()))
            .filter(proposal::Column::KnowledgeId.ne(entry.id))
            .into_tuple::<Uuid>()
            .all(tx)
            .await?
            .into_iter()
            .collect::<BTreeSet<_>>();
        Ok(Self {
            entry: entry.id,
            tenant: entry.tenant_id,
            proposals: children.iter().map(|child| child.id).collect(),
            versions: version::Entity::find()
                .select_only()
                .column(version::Column::Id)
                .filter(version::Column::KnowledgeId.eq(entry.id))
                .into_tuple()
                .all(tx)
                .await?,
            requests: parents.difference(&remaining).copied().collect(),
        })
    }

    pub(super) async fn remove(&self, tx: &DatabaseTransaction) -> Result<(), DbErr> {
        self.clear_references(tx).await?;
        if !self.proposals.is_empty() {
            revision::Entity::delete_many()
                .filter(revision::Column::TenantId.eq(self.tenant))
                .filter(revision::Column::ProposalId.is_in(self.proposals.iter().copied()))
                .exec(tx)
                .await?;
        }
        proposal::Entity::delete_many()
            .filter(proposal::Column::TenantId.eq(self.tenant))
            .filter(proposal::Column::KnowledgeId.eq(self.entry))
            .exec(tx)
            .await?;
        version::Entity::delete_many()
            .filter(version::Column::TenantId.eq(self.tenant))
            .filter(version::Column::KnowledgeId.eq(self.entry))
            .exec(tx)
            .await?;
        task_knowledge::Entity::delete_many()
            .filter(task_knowledge::Column::TenantId.eq(self.tenant))
            .filter(task_knowledge::Column::KnowledgeId.eq(self.entry))
            .exec(tx)
            .await?;
        mark_outcome::Entity::delete_many()
            .filter(mark_outcome::Column::TenantId.eq(self.tenant))
            .filter(mark_outcome::Column::EntryId.eq(self.entry))
            .exec(tx)
            .await?;
        mark::Entity::delete_many()
            .filter(mark::Column::TenantId.eq(self.tenant))
            .filter(mark::Column::KnowledgeId.eq(self.entry))
            .exec(tx)
            .await?;
        SearchNameRepository(tx)
            .remove(NameKind::Knowledge, &[(self.tenant, self.entry)])
            .await?;
        entry::Entity::delete_by_id(self.entry).exec(tx).await?;
        Ok(())
    }

    async fn clear_references(&self, tx: &DatabaseTransaction) -> Result<(), DbErr> {
        proposal::Entity::update_many()
            .filter(proposal::Column::TenantId.eq(self.tenant))
            .col_expr(
                proposal::Column::DeclineDuplicateOf,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(proposal::Column::DeclineDuplicateOf.eq(self.entry))
            .exec(tx)
            .await?;
        if !self.proposals.is_empty() {
            step_up::Entity::delete_many()
                .filter(step_up::Column::TenantId.eq(self.tenant))
                .filter(step_up::Column::ProposalId.is_in(self.proposals.iter().copied()))
                .exec(tx)
                .await?;
        }
        let relay_filter = if self.proposals.is_empty() {
            relay::Column::KnowledgeId.eq(self.entry)
        } else {
            relay::Column::KnowledgeId
                .eq(self.entry)
                .or(relay::Column::ProposalId.is_in(self.proposals.iter().copied()))
        };
        relay::Entity::delete_many()
            .filter(relay::Column::TenantId.eq(self.tenant))
            .filter(relay_filter)
            .exec(tx)
            .await?;
        Ok(())
    }

    pub(super) async fn record(
        &self,
        write: &mut Write<'_>,
        entry: &entry::Model,
    ) -> anyhow::Result<Uuid> {
        let journal = write.personal_context_erasure()?;
        let scopes = self
            .proposals
            .iter()
            .chain(&self.requests)
            .copied()
            .chain([self.entry])
            .map(|id| Scope {
                kind: ScopeKind::Record,
                id,
            })
            .chain(self.versions.iter().map(|id| Scope {
                kind: ScopeKind::Version,
                id: *id,
            }));
        let erasures = scopes
            .map(|scope| {
                Erasure::builder()
                    .scope(scope)
                    .tenant_id(Some(entry.tenant_id))
                    .space_id(Some(entry.space_id))
                    .cause(ErasureCause::Erasure)
                    .class(PurgeClass::Hour)
                    .build()
            })
            .collect::<Vec<_>>();
        let parts = ErasureParts::from([(PART.into(), serde_json::to_value(self)?)]);
        let record = erase(write.transaction(), journal.registry(), &erasures, &parts).await?;
        let entry_id = record.entry_id;
        write.record_erasure(record);
        Ok(entry_id)
    }
}

/// Registers source-row cleanup replayed before serving a restored database.
pub fn knowledge_erasure_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(KnowledgeErasureReplay)]
}

struct KnowledgeErasureReplay;

impl PurgeFunction for KnowledgeErasureReplay {
    fn name(&self) -> &'static str {
        PART
    }
    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Record
    }
    fn cause(&self) -> ErasureCause {
        ErasureCause::Erasure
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
            let rows: KnowledgeErasure =
                serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            rows.remove(tx).await.map_err(anyhow::Error::from)?;
            Ok(())
        }
        .boxed()
    }
}
