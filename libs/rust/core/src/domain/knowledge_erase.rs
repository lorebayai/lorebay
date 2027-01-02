use lorebay_messages::{Message, Value, message};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, PaginatorTrait, QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::confirmation::{
    Confirmation, ConfirmationFacts, ConfirmationOperation, ConfirmationTarget, EraseKnowledgeFacts,
};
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
    CallTarget, Caller, KnowledgeError, KnowledgeTarget, RemovalConfirmation, StoredReason,
    TargetKind, Write, WriteOperation,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EraseKnowledgeInput {
    #[builder(default = None)]
    pub version: Option<i64>,
    #[builder(default = None)]
    pub target: Option<KnowledgeTarget>,
    #[builder(default = None)]
    pub proposal: Option<String>,
    pub confirm: RemovalConfirmation,
    pub name: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EraseKnowledgePreview {
    pub target: TargetKind,
    pub version: Option<i64>,
    pub erases_entry: bool,
    #[builder(default = false)]
    pub withdraws_reopened: bool,
    #[builder(default = false)]
    pub closes_reopened: bool,
    pub versions: u64,
    pub proposals: u64,
    pub comments: u64,
    pub pins: u64,
    #[builder(default = String::new())]
    pub confirmation: String,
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
            } else if self.version.is_some() && !self.erases_entry {
                message!(messages, "knowledge-erase-version-copies")
            } else {
                message!(messages, "knowledge-erase-copies")
            },
        ];
        if self.target != TargetKind::KnowledgeProposal {
            words.insert(
                0,
                match self.version {
                    Some(number) if !self.erases_entry => message!(
                        messages,
                        "knowledge-erase-version",
                        version = Value::Count(number)
                    ),
                    _ => message!(
                        messages,
                        "knowledge-erase-versions",
                        count = count(self.versions)
                    ),
                },
            );
            if self.version.is_some() && self.erases_entry {
                words.push(message!(messages, "knowledge-erase-only-version"));
            } else if self.version.is_some() && self.withdraws_reopened {
                words.push(if self.closes_reopened {
                    message!(messages, "knowledge-erase-reopened-closes")
                } else {
                    message!(messages, "knowledge-erase-reopened")
                });
            }
        }
        words
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EraseKnowledgeResult {
    pub entry_id: Uuid,
    pub notice: Option<Message>,
}

/// Permanently erases a published or removed entry, one version, or a decided proposal's text after Owner confirmation.
pub async fn erase_knowledge(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: EraseKnowledgeInput,
) -> Result<EraseKnowledgeResult, KnowledgeError> {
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
        } else if input.version.is_some() {
            SpaceWriteLock::ExclusivePins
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
        let entry_id =
            super::knowledge_proposal_erase::erase_proposal(write, caller, locked, &input)
                .await
                .map_err(super::person_requests::knowledge_error)?;
        return Ok(EraseKnowledgeResult {
            entry_id,
            notice: None,
        });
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
    erase_selected(write, caller, entry, input.version).await
}

pub(super) async fn erase_knowledge_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: EraseKnowledgeInput,
) -> Result<EraseKnowledgeResult, KnowledgeError> {
    if input.proposal.is_some() {
        let locked = super::knowledge_proposal_erase::lock_proposal(write, space, &input)
            .await
            .map_err(super::person_requests::knowledge_error)?;
        let entry_id =
            super::knowledge_proposal_erase::erase_proposal(write, caller, locked, &input)
                .await
                .map_err(super::person_requests::knowledge_error)?;
        return Ok(EraseKnowledgeResult {
            entry_id,
            notice: None,
        });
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
    erase_selected(write, caller, entry, input.version).await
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
    number: Option<i64>,
) -> Result<EraseKnowledgePreview, KnowledgeError> {
    let mut preview = match number {
        Some(number) => super::knowledge_erase_version::preview_version(tx, entry, number).await?,
        None => entry_preview(tx, entry).await?,
    };
    let target = match number {
        Some(version) => ConfirmationTarget::KnowledgeVersion {
            entry: entry.id,
            version,
        },
        None => ConfirmationTarget::KnowledgeEntry(entry.id),
    };
    preview.confirmation = erase_confirmation(target, &preview).encode()?;
    Ok(preview)
}

pub(super) fn erase_confirmation(
    target: ConfirmationTarget,
    preview: &EraseKnowledgePreview,
) -> Confirmation {
    Confirmation {
        operation: ConfirmationOperation::EraseKnowledge,
        target,
        facts: ConfirmationFacts::EraseKnowledge(EraseKnowledgeFacts::capture(preview)),
    }
}

pub(super) async fn entry_preview(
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
        version: None,
        erases_entry: true,
        withdraws_reopened: false,
        closes_reopened: false,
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
        confirmation: String::new(),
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
    super::knowledge_erase_version::selected_version(tx, entry, input.version).await?;
    match &input.confirm {
        RemovalConfirmation::Preview => Err(KnowledgeError::EraseConfirm(
            erase_preview(tx, entry, input.version).await?,
        )),
        RemovalConfirmation::Confirmed(token) => {
            confirm_name(entry, input.name.as_deref())?;
            let preview = erase_preview(tx, entry, input.version).await?;
            let target = match input.version {
                Some(version) => ConfirmationTarget::KnowledgeVersion {
                    entry: entry.id,
                    version,
                },
                None => ConfirmationTarget::KnowledgeEntry(entry.id),
            };
            let expected = erase_confirmation(target, &preview);
            if !Confirmation::verify(token, &expected) {
                return Err(KnowledgeError::PreviewChanged(preview));
            }
            Ok(())
        }
        RemovalConfirmation::Approved => confirm_name(entry, input.name.as_deref()),
    }
}

pub(super) async fn erase_entry(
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
                version: None,
                matched: &[],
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

async fn erase_selected(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    number: Option<i64>,
) -> Result<EraseKnowledgeResult, KnowledgeError> {
    if let Some(number) = number {
        return super::knowledge_erase_version::erase_version(write, caller, entry, number).await;
    }
    Ok(EraseKnowledgeResult {
        entry_id: erase_entry(write, caller, entry).await?,
        notice: None,
    })
}
