use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{Erasure, ErasureCause, ErasureParts, PurgeClass, Scope, ScopeKind, erase};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QuerySelect, QueryTrait, Set,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::confirmation::{Confirmation, ConfirmationTarget};
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::resolved_display_name;
use super::knowledge_erase::erase_confirmation;
use super::knowledge_files::{end_replayed_proposal_files, scrub_proposal_file_names};
use super::knowledge_hash::resolved_proposal_title;
use super::person_request_apply::{
    lock_batch_tasks, lock_proposal_parent, observed_rows, reload_entry, reload_proposal,
};
use super::request_decide::{HoldAction, settle_held_voids};
use crate::entity::{
    space_comment as comment, space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_proposal_revision as revision, space_knowledge_proposal_view as proposal_view,
    space_person_request as request, space_pin as pin, space_request_hold as hold,
    space_request_relay as relay,
};
use crate::events::KNOWLEDGE_PROPOSAL_ERASED;
use crate::operation::object_refs;
use crate::repository::{KnowledgeProposalRepository, NameKind, SearchNameRepository};
use crate::{
    Caller, Entitlements, EraseKnowledgeInput, EraseKnowledgePreview, KnowledgeError,
    KnowledgeInputError, PersonRequestError, RemovalConfirmation, TargetKind, Write,
    WriteOperation,
};

pub(super) const PART: &str = "core.knowledge_proposal_erasure";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LockedProposalText {
    parents: Vec<request::Model>,
    proposal: proposal::Model,
    entry: entry::Model,
}

/// The replay part contains identities and a time, never the erased words.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ProposalTextErasure {
    tenant: Uuid,
    space: Uuid,
    proposal: Uuid,
    by: Uuid,
    at: DateTime<FixedOffset>,
}

impl ProposalTextErasure {
    pub(super) fn new(
        tenant: Uuid,
        space: Uuid,
        proposal: Uuid,
        by: Uuid,
        at: DateTime<FixedOffset>,
    ) -> Self {
        Self {
            tenant,
            space,
            proposal,
            by,
            at,
        }
    }

    pub(super) async fn apply(
        &self,
        tx: &DatabaseTransaction,
        entitlements: &dyn Entitlements,
    ) -> anyhow::Result<()> {
        let Some(child) = proposal::Entity::find_by_id(self.proposal)
            .filter(proposal::Column::TenantId.eq(self.tenant))
            .one(tx)
            .await?
        else {
            return Ok(());
        };
        let parent = child.request_id;
        self.take_back_holds(tx).await?;
        scrub_placeholder(tx, self.tenant, child.knowledge_id).await?;
        if child.status == "pending" {
            end_replayed_proposal_files(tx, entitlements, from_ref(&child), (self.by, self.at))
                .await?;
        }
        scrub_proposal_file_names(tx, &child).await?;
        let mut model = child.into_active_model();
        model.rationale = Set(None);
        model.new_content = Set(None);
        model.new_summary = Set(None);
        model.new_path = Set(None);
        model.new_display_name = Set(None);
        model.new_rule = Set(None);
        model.clear_display_name = Set(false);
        model.text_folded = Set(String::new());
        model.held_edit = Set(None);
        model.held_edit_by = Set(None);
        model.erased_by = Set(Some(self.by));
        model.erased_at = Set(Some(self.at));
        // A restored backup can precede the decision that made erasure possible.
        if model.status.as_ref() == "pending" {
            model.status = Set("withdrawn".into());
            model.decided_at = Set(Some(self.at));
        }
        model.update(tx).await?;
        revision::Entity::delete_many()
            .filter(revision::Column::TenantId.eq(self.tenant))
            .filter(revision::Column::ProposalId.eq(self.proposal))
            .exec(tx)
            .await?;
        proposal_view::Entity::delete_many()
            .filter(proposal_view::Column::TenantId.eq(self.tenant))
            .filter(proposal_view::Column::ProposalId.eq(self.proposal))
            .exec(tx)
            .await?;
        self.settle_parent(tx, parent).await
    }

    async fn take_back_holds(&self, tx: &DatabaseTransaction) -> anyhow::Result<()> {
        let decisions = relay::Entity::find()
            .select_only()
            .column(relay::Column::Id)
            .filter(relay::Column::TenantId.eq(self.tenant))
            .filter(relay::Column::ProposalId.eq(self.proposal))
            .into_query();
        hold::Entity::update_many()
            .col_expr(hold::Column::State, Expr::value("taken_back"))
            .col_expr(hold::Column::UpdatedAt, Expr::value(self.at))
            .filter(hold::Column::TenantId.eq(self.tenant))
            .filter(hold::Column::Kind.eq("not_me"))
            .filter(hold::Column::State.eq("held"))
            .filter(hold::Column::DecisionId.in_subquery(decisions))
            .exec(tx)
            .await?;
        Ok(())
    }

    async fn settle_parent(&self, tx: &DatabaseTransaction, id: Uuid) -> anyhow::Result<()> {
        let Some(parent) = request::Entity::find_by_id(id).one(tx).await? else {
            return Ok(());
        };
        let children = proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(self.tenant))
            .filter(proposal::Column::RequestId.eq(id))
            .all(tx)
            .await?;
        if let Some(model) = super::knowledge_erasure::replayed_request(parent, &children) {
            model.update(tx).await?;
        }
        Ok(())
    }

    async fn record(&self, write: &mut Write<'_>) -> anyhow::Result<Uuid> {
        let journal = write.personal_context_erasure()?;
        let erasure = Erasure::builder()
            .scope(Scope {
                kind: ScopeKind::Record,
                id: self.proposal,
            })
            .tenant_id(Some(self.tenant))
            .space_id(Some(self.space))
            .cause(ErasureCause::Erasure)
            .class(PurgeClass::Hour)
            .build();
        let parts = ErasureParts::from([(PART.into(), serde_json::to_value(self)?)]);
        let record = erase(write.transaction(), journal.registry(), &[erasure], &parts).await?;
        let id = record.entry_id;
        write.record_erasure(record);
        Ok(id)
    }
}

pub(super) async fn lock_proposal(
    write: &Write<'_>,
    space: &str,
    input: &EraseKnowledgeInput,
) -> Result<LockedProposalText, PersonRequestError> {
    if input.target.is_some() || input.version.is_some() {
        return Err(KnowledgeInputError::InvalidTarget.into());
    }
    let id = input
        .proposal
        .as_deref()
        .ok_or(KnowledgeInputError::InvalidTarget)?;
    let repo = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    let child = repo
        .by_id(id)
        .await?
        .filter(|child| child.space_id.to_string() == space)
        .ok_or(PersonRequestError::NotFound)?;
    let (observed, child) = observed_rows(
        write,
        child.space_id,
        ItemRef::Id(&child.request_id.to_string()),
        id,
    )
    .await?;
    let op = WriteOperation::EraseKnowledge;
    let batches = lock_batch_tasks(write, op, (&observed, &child)).await?;
    let (parents, entry, _) = lock_proposal_parent(
        write,
        child.tenant_id,
        (&observed, &child),
        (op, None, batches),
    )
    .await?;
    let proposal = repo
        .locked(observed.id, id)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok(LockedProposalText {
        parents,
        proposal,
        entry,
    })
}

pub(super) fn proposal_name(child: &proposal::Model, entry: &entry::Model) -> String {
    if child.action == "create" {
        resolved_proposal_title(child, entry, None)
    } else {
        resolved_display_name(entry)
    }
}

pub(super) async fn proposal_preview(
    tx: &DatabaseTransaction,
    child: &proposal::Model,
) -> Result<EraseKnowledgePreview, KnowledgeError> {
    let mut preview = EraseKnowledgePreview {
        target: TargetKind::KnowledgeProposal,
        version: None,
        erases_entry: false,
        withdraws_reopened: false,
        closes_reopened: false,
        versions: 0,
        proposals: 1,
        comments: comment::Entity::find()
            .filter(comment::Column::TenantId.eq(child.tenant_id))
            .filter(comment::Column::RecordId.eq(child.id))
            .count(tx)
            .await?,
        pins: pin::Entity::find()
            .filter(pin::Column::TenantId.eq(child.tenant_id))
            .filter(pin::Column::OuterId.eq(child.id))
            .count(tx)
            .await?,
        confirmation: String::new(),
    };
    preview.confirmation =
        erase_confirmation(ConfirmationTarget::KnowledgeProposal(child.id), &preview).encode()?;
    Ok(preview)
}

pub(super) async fn erase_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    mut locked: LockedProposalText,
    input: &EraseKnowledgeInput,
) -> Result<Uuid, PersonRequestError> {
    let decision = locked.proposal.decision_id;
    if settle_held_voids(write, &mut locked.parents, |_, hold| {
        if hold.decision_id == decision {
            HoldAction::TakeBack
        } else {
            HoldAction::Keep
        }
    })
    .await?
    {
        locked.proposal = reload_proposal(write, locked.proposal.id).await?;
        locked.entry = reload_entry(write, locked.entry.id).await?;
    }
    check_proposal_confirmation(write, &locked, input).await?;
    let child = &locked.proposal;
    let rows = ProposalTextErasure {
        tenant: child.tenant_id,
        space: child.space_id,
        proposal: child.id,
        by: super::stored::require_stored_id(caller.person_id())?,
        at: super::stored::stored_time(write.now_millis()?)?,
    };
    rows.apply(write.transaction(), write.entitlements())
        .await?;
    let id = rows.record(write).await?;
    write.record_kind_metadata(
        WriteOperation::EraseKnowledge,
        KNOWLEDGE_PROPOSAL_ERASED,
        &caller.tenant_id,
        (
            vec![object_refs(
                "knowledge_proposal",
                child.id,
                Some(child.space_id),
            )],
            Default::default(),
        ),
    );
    Ok(id)
}

async fn check_proposal_confirmation(
    write: &Write<'_>,
    locked: &LockedProposalText,
    input: &EraseKnowledgeInput,
) -> Result<(), PersonRequestError> {
    let child = &locked.proposal;
    if child.status == "pending" {
        return Err(KnowledgeError::ProposalOpen {
            proposal: child.id.to_string(),
        }
        .into());
    }
    if child.erased_at.is_some() {
        return Err(KnowledgeError::NotFound.into());
    }
    match &input.confirm {
        RemovalConfirmation::Preview => {
            return Err(KnowledgeError::EraseConfirm(
                proposal_preview(write.transaction(), child).await?,
            )
            .into());
        }
        RemovalConfirmation::Confirmed(token) => {
            if input.name.as_deref() != Some(proposal_name(child, &locked.entry).as_str()) {
                return Err(KnowledgeError::ConfirmMismatch.into());
            }
            let preview = proposal_preview(write.transaction(), child).await?;
            let expected =
                erase_confirmation(ConfirmationTarget::KnowledgeProposal(child.id), &preview);
            if !Confirmation::verify(token, &expected) {
                return Err(KnowledgeError::PreviewChanged(preview).into());
            }
        }
        RemovalConfirmation::Approved => {
            if input.name.as_deref() != Some(proposal_name(child, &locked.entry).as_str()) {
                return Err(KnowledgeError::ConfirmMismatch.into());
            }
        }
    }
    Ok(())
}

async fn scrub_placeholder(tx: &DatabaseTransaction, tenant: Uuid, id: Uuid) -> anyhow::Result<()> {
    let Some(row) = entry::Entity::find_by_id(id)
        .filter(entry::Column::TenantId.eq(tenant))
        .one(tx)
        .await?
        .filter(|row| row.latest_version.is_none())
    else {
        return Ok(());
    };
    let key = format_key(KeyKind::Knowledge, row.number);
    let mut model = row.into_active_model();
    model.path = Set(key);
    model.path_key = Set(None);
    model.display_name = Set(None);
    model.derived_display_name = Set(None);
    model.name_folded = Set(String::new());
    model.text_folded = Set(None);
    // A replay can restore a placeholder from before its decline released the path.
    if model.deleted_at.as_ref().is_none() {
        model.deleted_at = Set(Some(chrono::Utc::now().fixed_offset()));
    }
    model.update(tx).await?;
    SearchNameRepository(tx)
        .remove(NameKind::Knowledge, &[(tenant, id)])
        .await?;
    Ok(())
}
