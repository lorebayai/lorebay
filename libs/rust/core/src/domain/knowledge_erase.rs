use lorebay_messages::{Message, Value, message};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, PaginatorTrait, QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::knowledge::{
    BatchTasks, SpaceWriteLock, lock_knowledge_space, lock_swept_entry, readable_entry,
    resolved_display_name,
};
use super::knowledge_erasure::KnowledgeErasure;
use super::knowledge_rebase::{ProposalEnd, stale_open_proposals};
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, check_space_membership};
use crate::entity::{
    space, space_comment as comment, space_knowledge as entry,
    space_knowledge_proposal as proposal, space_knowledge_version as version, space_pin as pin,
};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::KnowledgeRepository;
use crate::{
    CallTarget, Caller, KnowledgeError, KnowledgeTarget, StoredReason, TargetKind, Write,
    WriteOperation,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EraseKnowledgeInput {
    pub target: Option<KnowledgeTarget>,
    pub proposal: Option<String>,
    pub confirm: bool,
    pub name: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EraseKnowledgePreview {
    pub target: TargetKind,
    pub versions: u64,
    pub proposals: u64,
    pub comments: u64,
    pub pins: u64,
}

impl EraseKnowledgePreview {
    pub(super) fn confirm_message(&self) -> Message {
        if self.target == TargetKind::KnowledgeProposal {
            message!(messages, "knowledge-erase-proposal-confirm")
        } else {
            message!(messages, "knowledge-erase-confirm")
        }
    }

    pub fn words(&self) -> Vec<Message> {
        let count = |n| Value::Count(i64::try_from(n).unwrap_or(i64::MAX));
        let mut words = vec![
            message!(
                messages,
                "knowledge-erase-proposals",
                count = count(self.proposals)
            ),
            message!(
                messages,
                "knowledge-erase-comments",
                count = count(self.comments)
            ),
            message!(messages, "knowledge-erase-pins", count = count(self.pins)),
            if self.target == TargetKind::KnowledgeProposal {
                message!(messages, "knowledge-erase-proposal-copies")
            } else {
                message!(messages, "knowledge-erase-copies")
            },
        ];
        if self.target != TargetKind::KnowledgeProposal {
            words.insert(
                0,
                message!(
                    messages,
                    "knowledge-erase-versions",
                    count = count(self.versions)
                ),
            );
        }
        words
    }
}

/// Permanently erases an entry or a decided proposal's text after Owner confirmation.
pub async fn erase_knowledge(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: EraseKnowledgeInput,
) -> Result<Uuid, KnowledgeError> {
    write
        .begin_operation(
            caller,
            WriteOperation::EraseKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    // TODO(#720): Refuse personal tokens with token.control.
    caller.person()?;
    let found = check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    require_erase_owner(&found.space, found.role)?;
    let (space, id, role) = lock_knowledge_space(
        write,
        caller,
        space,
        if input.proposal.is_some() {
            SpaceWriteLock::Share
        } else {
            SpaceWriteLock::SharePins
        },
    )
    .await?;
    require_erase_owner(&space, role)?;
    if input.proposal.is_some() {
        let locked = super::knowledge_proposal_erase::lock_proposal(write, &id, &input)
            .await
            .map_err(super::person_requests::knowledge_error)?;
        crate::open_space(write, space.id, crate::SpaceEntry::Target(role)).await?;
        write
            .allow_write(caller, WriteOperation::EraseKnowledge, Some(&id), None)
            .await??;
        return super::knowledge_proposal_erase::erase_proposal(write, caller, locked, &input)
            .await
            .map_err(super::person_requests::knowledge_error);
    }
    let entry = lock_erase_entry(
        write,
        caller,
        &id,
        input
            .target
            .as_ref()
            .ok_or(crate::KnowledgeInputError::InvalidTarget)?,
    )
    .await?;
    crate::open_space(write, space.id, crate::SpaceEntry::Target(role)).await?;
    confirm_erase(write.transaction(), &entry, &input).await?;
    write
        .allow_write(caller, WriteOperation::EraseKnowledge, Some(&id), None)
        .await??;
    erase_entry(write, caller, entry).await
}

pub(super) async fn erase_knowledge_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: EraseKnowledgeInput,
) -> Result<(), KnowledgeError> {
    if input.proposal.is_some() {
        let locked = super::knowledge_proposal_erase::lock_proposal(write, space, &input)
            .await
            .map_err(super::person_requests::knowledge_error)?;
        super::knowledge_proposal_erase::erase_proposal(write, caller, locked, &input)
            .await
            .map_err(super::person_requests::knowledge_error)?;
        return Ok(());
    }
    let entry = lock_erase_entry(
        write,
        caller,
        space,
        input
            .target
            .as_ref()
            .ok_or(crate::KnowledgeInputError::InvalidTarget)?,
    )
    .await?;
    confirm_erase(write.transaction(), &entry, &input).await?;
    erase_entry(write, caller, entry).await?;
    Ok(())
}

pub(super) fn require_erase_owner(
    space: &space::Model,
    role: SpaceRole,
) -> Result<(), SpaceAccessError> {
    if role != SpaceRole::Owner {
        return Err(SpaceAccessError::KnowledgeEraseRoleRequired {
            space: space.name.clone(),
        });
    }
    Ok(())
}

pub(super) fn confirm_name(entry: &entry::Model, name: Option<&str>) -> Result<(), KnowledgeError> {
    if name != Some(resolved_display_name(entry).as_str()) {
        return Err(KnowledgeError::ConfirmMismatch);
    }
    Ok(())
}

pub(super) fn erased_reason() -> StoredReason {
    StoredReason::coded(
        "knowledge.erased_reason",
        message!(messages, "knowledge-erased-reason"),
    )
}

pub(super) async fn erase_preview(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
) -> Result<EraseKnowledgePreview, KnowledgeError> {
    let proposals = proposal::Entity::find()
        .filter(proposal::Column::TenantId.eq(entry.tenant_id))
        .select_only()
        .column(proposal::Column::Id)
        .filter(proposal::Column::KnowledgeId.eq(entry.id))
        .into_tuple::<Uuid>()
        .all(tx)
        .await?;
    let records = proposals
        .iter()
        .copied()
        .chain([entry.id])
        .collect::<Vec<_>>();
    Ok(EraseKnowledgePreview {
        target: TargetKind::KnowledgeEntry,
        versions: version::Entity::find()
            .filter(version::Column::TenantId.eq(entry.tenant_id))
            .filter(version::Column::KnowledgeId.eq(entry.id))
            .count(tx)
            .await?,
        proposals: u64::try_from(proposals.len()).map_err(anyhow::Error::from)?,
        comments: comment::Entity::find()
            .filter(comment::Column::TenantId.eq(entry.tenant_id))
            .filter(comment::Column::RecordId.is_in(records.iter().copied()))
            .count(tx)
            .await?,
        pins: pin::Entity::find()
            .filter(pin::Column::TenantId.eq(entry.tenant_id))
            .filter(pin::Column::OuterId.is_in(records))
            .count(tx)
            .await?,
    })
}

async fn lock_erase_entry(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    target: &KnowledgeTarget,
) -> Result<entry::Model, KnowledgeError> {
    if target.path.is_none() {
        return lock_swept_entry(write.transaction(), space, target, BatchTasks::Erase).await;
    }
    let repository = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let entry = readable_entry(&repository, &caller.tenant_id, space, target, caller)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let target = KnowledgeTarget::from_reference(entry.id.to_string())?;
    lock_swept_entry(write.transaction(), space, &target, BatchTasks::Erase).await
}

async fn confirm_erase(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    input: &EraseKnowledgeInput,
) -> Result<(), KnowledgeError> {
    if !input.confirm {
        return Err(KnowledgeError::EraseConfirm(
            erase_preview(tx, entry).await?,
        ));
    }
    confirm_name(entry, input.name.as_deref())
}

async fn erase_entry(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
) -> Result<Uuid, KnowledgeError> {
    stale_open_proposals(
        write,
        caller,
        WriteOperation::EraseKnowledge,
        (
            &entry,
            ProposalEnd::Withdrawn {
                cause: "knowledge_erased",
            },
        ),
        None,
    )
    .await?;
    let rows = KnowledgeErasure::read(write.transaction(), &entry).await?;
    super::pins::remove_entry_pins(write.transaction(), &entry).await?;
    rows.remove(write.transaction(), write.entitlements())
        .await?;
    let entry_id = rows.record(write, &entry).await?;
    write.record_metadata(
        WriteOperation::EraseKnowledge,
        &caller.tenant_id,
        vec![object_refs("knowledge", entry.id, Some(entry.space_id))],
        [("short_link".into(), serde_json::json!(entry.link_token))].into(),
    );
    Ok(entry_id)
}
