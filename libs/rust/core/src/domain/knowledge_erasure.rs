use std::collections::BTreeSet;
use std::iter::once;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, erase,
};
use sea_orm::sea_query::{Expr, ExprTrait};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, IntoActiveModel, QueryFilter,
    QuerySelect, QueryTrait, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::cleanup_file_versions;
use super::knowledge_files::end_replayed_proposal_files;
use crate::entity::{
    space_knowledge as entry, space_knowledge_approval_outcome as approval_outcome,
    space_knowledge_mark as mark, space_knowledge_mark_outcome as mark_outcome,
    space_knowledge_proposal as proposal, space_knowledge_proposal_revision as revision,
    space_knowledge_proposal_view as view, space_knowledge_read as knowledge_read,
    space_knowledge_version as version, space_person_request as request,
    space_request_hold as hold, space_request_relay as relay, space_step_up as step_up,
    space_task_knowledge as task_knowledge,
};
use crate::{Entitlements, Write};

use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, KnowledgeProposalRepository, NameKind,
    PersonRequestRepository, PinLockRepository, PinRepository, SearchNameRepository,
};

const PART: &str = "core.knowledge_erasure";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct KnowledgeErasure {
    entry: Uuid,
    tenant: Uuid,
    #[serde(default)]
    space: Option<Uuid>,
    proposals: Vec<Uuid>,
    versions: Vec<Uuid>,
    requests: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct KnowledgeVersionErasure {
    version: Uuid,
    tenant: Uuid,
    space: Uuid,
    #[serde(default)]
    proposals: Vec<Uuid>,
    pub(super) by: Uuid,
    pub(super) at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SourceErasure {
    Entry(KnowledgeErasure),
    Version(KnowledgeVersionErasure),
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
            space: Some(entry.space_id),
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

    pub(super) async fn remove(
        &self,
        tx: &DatabaseTransaction,
        entitlements: &dyn Entitlements,
    ) -> anyhow::Result<()> {
        self.remove_files(tx, entitlements).await?;
        self.clear_references(tx).await?;
        if !self.proposals.is_empty() {
            approval_outcome::Entity::delete_many()
                .filter(approval_outcome::Column::TenantId.eq(self.tenant))
                .filter(approval_outcome::Column::ProposalId.is_in(self.proposals.iter().copied()))
                .exec(tx)
                .await?;
            view::Entity::delete_many()
                .filter(view::Column::TenantId.eq(self.tenant))
                .filter(view::Column::ProposalId.is_in(self.proposals.iter().copied()))
                .exec(tx)
                .await?;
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
        knowledge_read::Entity::delete_many()
            .filter(knowledge_read::Column::TenantId.eq(self.tenant))
            .filter(knowledge_read::Column::KnowledgeId.eq(self.entry))
            .exec(tx)
            .await?;
        SearchNameRepository(tx)
            .remove(NameKind::Knowledge, &[(self.tenant, self.entry)])
            .await?;
        entry::Entity::delete_by_id(self.entry).exec(tx).await?;
        Ok(())
    }

    async fn remove_files(
        &self,
        tx: &DatabaseTransaction,
        entitlements: &dyn Entitlements,
    ) -> anyhow::Result<()> {
        let files = AgentFileRepository::builder().connection(tx).build();
        if let Some(space) = self.space {
            PinRepository(tx)
                .delete_for_outer((self.tenant, space), self.entry)
                .await?;
        }
        let ids = files
            .lock_knowledge_file_ids(self.tenant, self.entry)
            .await?;
        if ids.is_empty() {
            return Ok(());
        }
        let versions = AgentFileVersionRepository::builder().connection(tx).build();
        let rows = versions
            .lock_knowledge_versions(self.tenant, self.entry)
            .await?;
        cleanup_file_versions(tx, entitlements, &rows, PurgeClass::Hour, SystemTime::now()).await?;
        versions
            .delete_ids_in_tenant(self.tenant, rows.into_iter().map(|row| row.id).collect())
            .await?;
        files.delete_ids_in_tenant(self.tenant, ids).await?;
        Ok(())
    }

    async fn settle_requests(&self, tx: &DatabaseTransaction) -> Result<(), DbErr> {
        let parents = proposal::Entity::find()
            .select_only()
            .column(proposal::Column::RequestId)
            .filter(proposal::Column::TenantId.eq(self.tenant))
            .filter(proposal::Column::KnowledgeId.eq(self.entry))
            .into_tuple::<Uuid>()
            .all(tx)
            .await?
            .into_iter()
            .chain(self.requests.iter().copied())
            .collect::<BTreeSet<_>>();
        if parents.is_empty() {
            return Ok(());
        }
        let parents = parents.into_iter().collect::<Vec<_>>();
        let siblings = proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(self.tenant))
            .filter(proposal::Column::RequestId.is_in(parents.iter().copied()))
            .filter(proposal::Column::KnowledgeId.ne(self.entry))
            .all(tx)
            .await?;
        let repository = PersonRequestRepository::builder().connection(tx).build();
        let requests = repository.locked_ids(&parents).await?;
        // Each request keeps its own surviving decision and pending siblings.
        for parent in requests {
            if let Some(model) = replayed_request(parent, &siblings) {
                repository.update(model).await?;
            }
        }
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
        let mark_ids = mark::Entity::find()
            .select_only()
            .column(mark::Column::Id)
            .filter(mark::Column::TenantId.eq(self.tenant))
            .filter(mark::Column::KnowledgeId.eq(self.entry))
            .into_query();
        let relay_filter = if self.proposals.is_empty() {
            relay::Column::KnowledgeId
                .eq(self.entry)
                .or(relay::Column::Id.in_subquery(mark_ids))
        } else {
            relay::Column::KnowledgeId
                .eq(self.entry)
                .or(relay::Column::ProposalId.is_in(self.proposals.iter().copied()))
                .or(relay::Column::Id.in_subquery(mark_ids))
        };
        let decisions = relay::Entity::find()
            .select_only()
            .column(relay::Column::Id)
            .filter(relay::Column::TenantId.eq(self.tenant))
            .filter(relay_filter.clone())
            .into_query();
        hold::Entity::update_many()
            .col_expr(hold::Column::State, Expr::value("taken_back"))
            .col_expr(
                hold::Column::UpdatedAt,
                Expr::value(Utc::now().fixed_offset()),
            )
            .filter(hold::Column::TenantId.eq(self.tenant))
            .filter(hold::Column::Kind.eq("not_me"))
            .filter(hold::Column::State.eq("held"))
            .filter(hold::Column::DecisionId.in_subquery(decisions))
            .exec(tx)
            .await?;
        relay::Entity::delete_many()
            .filter(relay::Column::TenantId.eq(self.tenant))
            .filter(relay_filter)
            .exec(tx)
            .await?;
        Ok(())
    }

    pub(super) fn erasures(&self, entry: &entry::Model) -> Vec<Erasure> {
        self.proposals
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
            }))
            .map(|scope| {
                Erasure::builder()
                    .scope(scope)
                    .tenant_id(Some(entry.tenant_id))
                    .space_id(Some(entry.space_id))
                    .cause(ErasureCause::Erasure)
                    .class(PurgeClass::Hour)
                    .build()
            })
            .collect()
    }

    pub(super) async fn record(
        &self,
        write: &mut Write<'_>,
        entry: &entry::Model,
    ) -> anyhow::Result<Uuid> {
        let journal = write.personal_context_erasure()?;
        let erasures = self.erasures(entry);
        let parts = ErasureParts::from([(PART.into(), serde_json::to_value(self)?)]);
        let record = erase(write.transaction(), journal.registry(), &erasures, &parts).await?;
        let entry_id = record.entry_id;
        write.record_erasure(record);
        Ok(entry_id)
    }
}

pub(super) fn replayed_request(
    parent: request::Model,
    siblings: &[proposal::Model],
) -> Option<request::ActiveModel> {
    let children = siblings
        .iter()
        .filter(|child| child.request_id == parent.id);
    if parent.status != "pending" || children.clone().any(|child| child.status == "pending") {
        return None;
    }
    let last = children
        .filter(|child| matches!(child.status.as_str(), "approved" | "rejected"))
        .max_by_key(|child| (child.decided_at, child.id));
    let mut model = parent.into_active_model();
    model.status = Set(if last.is_some() {
        "resolved"
    } else {
        "withdrawn"
    }
    .into());
    model.open_task_id = Set(None);
    model.waits_on = Set(None);
    model.decision_id = Set(last.and_then(|child| child.decision_id));
    model.decided_by = Set(last.and_then(|child| child.decided_by));
    model.decided_at = Set(Some(
        last.and_then(|child| child.decided_at)
            .unwrap_or_else(|| Utc::now().fixed_offset()),
    ));
    super::person_request_apply::keep_channel(&mut model, last);
    if last.is_none() {
        let (words, code, values) = super::knowledge_erase::erased_reason().columns();
        model.cause = Set(Some("knowledge_erased".into()));
        model.reason = Set(words);
        model.reason_code = Set(code);
        model.reason_values = Set(values);
    }
    Some(model)
}

/// Registers source-row cleanup replayed before serving a restored database.
pub fn knowledge_erasure_purge_functions(
    entitlements: Arc<dyn Entitlements>,
    rules_limit: u64,
) -> Vec<Arc<dyn PurgeFunction>> {
    vec![
        Arc::new(KnowledgeErasureReplay::Entry {
            entitlements: entitlements.clone(),
            rules_limit,
        }),
        Arc::new(KnowledgeErasureReplay::Proposal { entitlements }),
    ]
}

enum KnowledgeErasureReplay {
    Entry {
        entitlements: Arc<dyn Entitlements>,
        rules_limit: u64,
    },
    Proposal {
        entitlements: Arc<dyn Entitlements>,
    },
}

impl PurgeFunction for KnowledgeErasureReplay {
    fn name(&self) -> &'static str {
        match self {
            Self::Entry { .. } => PART,
            Self::Proposal { .. } => super::knowledge_proposal_erase::PART,
        }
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
            match self {
                Self::Proposal { entitlements } => {
                    let rows: super::knowledge_proposal_erase::ProposalTextErasure =
                        serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
                    rows.apply(tx, entitlements.as_ref()).await?;
                }
                Self::Entry {
                    entitlements,
                    rules_limit,
                } => {
                    let rows: SourceErasure =
                        serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
                    match rows {
                        SourceErasure::Entry(rows) => {
                            rows.settle_requests(tx)
                                .await
                                .map_err(anyhow::Error::from)?;
                            rows.remove(tx, entitlements.as_ref()).await?;
                        }
                        SourceErasure::Version(row) => {
                            row.replay(tx, (entitlements.as_ref(), *rules_limit))
                                .await?;
                        }
                    }
                }
            }
            Ok(())
        }
        .boxed()
    }
}

impl KnowledgeVersionErasure {
    pub(super) fn new(
        version: &version::Model,
        entry: &entry::Model,
        by: Uuid,
        proposals: Vec<Uuid>,
    ) -> Self {
        Self {
            version: version.id,
            tenant: entry.tenant_id,
            space: entry.space_id,
            proposals,
            by,
            at: Utc::now(),
        }
    }

    pub(super) async fn record(
        &self,
        write: &mut Write<'_>,
        entry: &entry::Model,
    ) -> anyhow::Result<Uuid> {
        let journal = write.personal_context_erasure()?;
        let erasures = once(Scope {
            kind: ScopeKind::Version,
            id: self.version,
        })
        .chain(self.proposals.iter().map(|id| Scope {
            kind: ScopeKind::Record,
            id: *id,
        }))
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
        let id = record.entry_id;
        write.record_erasure(record);
        Ok(id)
    }

    async fn replay(
        &self,
        tx: &DatabaseTransaction,
        (entitlements, rules_limit): (&dyn Entitlements, u64),
    ) -> anyhow::Result<()> {
        for &id in &self.proposals {
            super::knowledge_proposal_erase::ProposalTextErasure::new(
                self.tenant,
                self.space,
                id,
                self.by,
                self.at.fixed_offset(),
            )
            .apply(tx, entitlements)
            .await?;
        }
        let Some(version) = version::Entity::find_by_id(self.version).one(tx).await? else {
            return Ok(());
        };
        let Some(entry) = entry::Entity::find_by_id(version.knowledge_id)
            .one(tx)
            .await?
        else {
            return Ok(());
        };
        replay_version_proposals(tx, &version, (entitlements, self.by), self.at).await?;
        match super::knowledge_erase_version::erase_version_rows(
            tx,
            &version,
            &entry,
            (self.by, self.at),
            rules_limit,
        )
        .await
        {
            Ok(_) => {}
            Err(crate::KnowledgeError::NotFound) => {
                let rows = KnowledgeErasure::read(tx, &entry).await?;
                rows.settle_requests(tx).await?;
                PinLockRepository(tx)
                    .lock_existing(entry.tenant_id, entry.space_id)
                    .await?;
                super::pins::remove_entry_pins(tx, &entry).await?;
                rows.remove(tx, entitlements).await?;
                lorebay_storage::record_replay_erasures(rows.erasures(&entry))?;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

async fn replay_version_proposals(
    tx: &DatabaseTransaction,
    version: &version::Model,
    (entitlements, by): (&dyn Entitlements, Uuid),
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let children = proposal::Entity::find()
        .filter(proposal::Column::TenantId.eq(version.tenant_id))
        .filter(proposal::Column::KnowledgeId.eq(version.knowledge_id))
        .filter(proposal::Column::BaseVersion.eq(version.version))
        .all(tx)
        .await?;
    let ids = children.iter().map(|child| child.id).collect::<Vec<_>>();
    let relays = relay::Entity::find()
        .select_only()
        .column(relay::Column::Id)
        .filter(relay::Column::TenantId.eq(version.tenant_id))
        .filter(relay::Column::ProposalId.is_in(ids.iter().copied()))
        .into_query();
    hold::Entity::update_many()
        .col_expr(hold::Column::State, Expr::value("taken_back"))
        .col_expr(hold::Column::UpdatedAt, Expr::value(at.fixed_offset()))
        .filter(hold::Column::TenantId.eq(version.tenant_id))
        .filter(hold::Column::State.eq("held"))
        .filter(hold::Column::Kind.eq("not_me"))
        .filter(hold::Column::DecisionId.in_subquery(relays))
        .exec(tx)
        .await?;
    let pending = children
        .iter()
        .filter(|child| child.status == "pending")
        .cloned()
        .collect::<Vec<_>>();
    end_replayed_proposal_files(tx, entitlements, &pending, (by, at.fixed_offset())).await?;
    let pending = pending.iter().map(|child| child.id).collect::<Vec<_>>();
    KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .stale_ids(&pending, at.timestamp_millis(), "withdrawn")
        .await?;
    let parents = children
        .iter()
        .map(|child| child.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let siblings = proposal::Entity::find()
        .filter(proposal::Column::TenantId.eq(version.tenant_id))
        .filter(proposal::Column::RequestId.is_in(parents.iter().copied()))
        .all(tx)
        .await?;
    let repository = PersonRequestRepository::builder().connection(tx).build();
    let requests = repository.locked_ids(&parents).await?;
    // Each parent retains its own surviving decisions and pending siblings.
    for parent in requests {
        if let Some(model) = replayed_request(parent, &siblings) {
            repository.update(model).await?;
        }
    }
    Ok(())
}
