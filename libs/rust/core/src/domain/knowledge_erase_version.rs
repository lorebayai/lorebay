use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use lorebay_messages::{Message, Value, message};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseTransaction, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};
use uuid::Uuid;

use super::knowledge_erase::{
    EraseKnowledgePreview, EraseKnowledgeResult, entry_preview, erase_entry,
};
use super::knowledge_erasure::KnowledgeVersionErasure;
use super::knowledge_input::stored_derived_display_name;
use super::knowledge_proposal_erase::ProposalTextErasure;
use super::knowledge_provenance::{ProvenanceSource, applied_proposals};
use super::knowledge_rebase::{ProposalEnd, stale_open_proposals};
use super::knowledge_rules::check_rules_limit;
use super::stored::{require_stored_id, stored_time};
use super::time::now_millis;
use crate::entity::{
    space_comment as comment, space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version, space_pin as pin,
};
use crate::events::KNOWLEDGE_VERSION_ERASED;
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, KnowledgeVersionRepository,
    RequestRelayRepository,
};
use crate::{Caller, KnowledgeError, TargetKind, Write, WriteOperation, fold_letters, messages};

pub(super) async fn selected_version(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    number: Option<i64>,
) -> Result<Option<version::Model>, KnowledgeError> {
    let Some(number) = number else {
        return Ok(None);
    };
    let row = KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .find_by_number(&entry.id.to_string(), number)
        .await?
        .filter(|row| row.erased_at.is_none())
        .ok_or(KnowledgeError::NotFound)?;
    if row.kind == "deletion" {
        return Err(KnowledgeError::InvalidInput {
            field: "version",
            code: "validation.failed",
            detail: message!(
                messages,
                "knowledge-erase-removal-version",
                version = Value::Count(number)
            ),
        });
    }
    Ok(Some(row))
}

pub(super) async fn remaining_content(
    tx: &DatabaseTransaction,
    entry: Uuid,
    number: i64,
) -> Result<Option<version::Model>, KnowledgeError> {
    Ok(version::Entity::find()
        .filter(version::Column::KnowledgeId.eq(entry))
        .filter(version::Column::Version.ne(number))
        .filter(version::Column::Kind.eq("content"))
        .filter(version::Column::ErasedAt.is_null())
        .order_by_desc(version::Column::Version)
        .one(tx)
        .await?)
}

struct MatchedProposal {
    id: Uuid,
    request_id: Uuid,
    pending: bool,
}

async fn matched_proposals(
    tx: &DatabaseTransaction,
    selected: &version::Model,
) -> Result<Vec<MatchedProposal>, KnowledgeError> {
    let Some(request_id) = selected.person_request_id else {
        return Ok(Vec::new());
    };
    let proposals = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .requesters(&[request_id])
        .await?;
    let relays = RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .by_knowledge_pairs(&[(selected.knowledge_id, selected.version)])
        .await?;
    let source = ProvenanceSource::from(selected);
    let unique: BTreeMap<Uuid, MatchedProposal> =
        applied_proposals(&proposals, &relays, request_id, &source)
            .into_iter()
            .filter(|row| row.erased_at.is_none())
            .map(|row| {
                (
                    row.id,
                    MatchedProposal {
                        id: row.id,
                        request_id: row.request_id,
                        pending: row.status == "pending",
                    },
                )
            })
            .collect();
    Ok(unique.into_values().collect())
}

async fn has_other_pending_proposals(
    tx: &DatabaseTransaction,
    entry_id: Uuid,
    number: i64,
    requests: &[Uuid],
    matched_ids: &[Uuid],
) -> Result<bool, KnowledgeError> {
    let mut query = proposal::Entity::find()
        .filter(proposal::Column::RequestId.is_in(requests.iter().copied()))
        .filter(proposal::Column::Status.eq("pending"))
        .filter(
            Condition::any()
                .add(proposal::Column::KnowledgeId.ne(entry_id))
                .add(proposal::Column::BaseVersion.ne(number))
                .add(proposal::Column::BaseVersion.is_null()),
        );
    if !matched_ids.is_empty() {
        query = query.filter(proposal::Column::Id.is_not_in(matched_ids.iter().copied()));
    }
    Ok(query.count(tx).await? > 0)
}

async fn lock_matched_proposals(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, KnowledgeError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(proposal::Entity::find()
        .filter(proposal::Column::TenantId.eq(tenant_id))
        .filter(proposal::Column::Id.is_in(ids.iter().copied()))
        .order_by_asc(proposal::Column::Id)
        .lock_exclusive()
        .all(tx)
        .await?
        .into_iter()
        .filter(|row| row.erased_at.is_none())
        .map(|row| row.id)
        .collect())
}

pub(super) async fn preview_version(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    number: i64,
) -> Result<EraseKnowledgePreview, KnowledgeError> {
    let selected = selected_version(tx, entry, Some(number))
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    if remaining_content(tx, selected.knowledge_id, selected.version)
        .await?
        .is_none()
    {
        let mut preview = entry_preview(tx, entry).await?;
        preview.version = Some(number);
        return Ok(preview);
    }
    let matched = matched_proposals(tx, &selected).await?;
    let matched_ids: Vec<Uuid> = matched.iter().map(|row| row.id).collect();
    let (withdraws_reopened, closes_reopened, open) =
        preview_open_proposals(tx, entry.id, number, &matched, &matched_ids).await?;
    let (comments, pins) =
        preview_comments_and_pins(tx, entry.tenant_id, selected.id, &matched_ids).await?;
    Ok(EraseKnowledgePreview {
        target: TargetKind::KnowledgeEntry,
        version: Some(number),
        erases_entry: false,
        withdraws_reopened,
        closes_reopened,
        versions: 1,
        proposals: open + u64::try_from(matched_ids.len()).map_err(anyhow::Error::from)?,
        comments,
        pins,
        confirmation: String::new(),
    })
}

async fn preview_open_proposals(
    tx: &DatabaseTransaction,
    entry_id: Uuid,
    number: i64,
    matched: &[MatchedProposal],
    matched_ids: &[Uuid],
) -> Result<(bool, bool, u64), KnowledgeError> {
    let reopened_requests: Vec<Uuid> = matched
        .iter()
        .filter(|row| row.pending)
        .map(|row| row.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let withdraws_reopened = !reopened_requests.is_empty();
    let closes_reopened = withdraws_reopened
        && !has_other_pending_proposals(tx, entry_id, number, &reopened_requests, matched_ids)
            .await?;
    let mut open_query = proposal::Entity::find()
        .filter(proposal::Column::KnowledgeId.eq(entry_id))
        .filter(proposal::Column::BaseVersion.eq(number))
        .filter(proposal::Column::Status.eq("pending"));
    if !matched_ids.is_empty() {
        open_query = open_query.filter(proposal::Column::Id.is_not_in(matched_ids.iter().copied()));
    }
    Ok((
        withdraws_reopened,
        closes_reopened,
        open_query.count(tx).await?,
    ))
}

async fn preview_comments_and_pins(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    selected_id: Uuid,
    matched_ids: &[Uuid],
) -> Result<(u64, u64), KnowledgeError> {
    let comment_filter = if matched_ids.is_empty() {
        Condition::all().add(comment::Column::VersionId.eq(selected_id))
    } else {
        Condition::any()
            .add(comment::Column::VersionId.eq(selected_id))
            .add(comment::Column::RecordId.is_in(matched_ids.iter().copied()))
    };
    let comments = comment::Entity::find()
        .filter(comment::Column::TenantId.eq(tenant_id))
        .filter(comment_filter)
        .count(tx)
        .await?;
    let pins = if matched_ids.is_empty() {
        0
    } else {
        pin::Entity::find()
            .filter(pin::Column::TenantId.eq(tenant_id))
            .filter(pin::Column::OuterId.is_in(matched_ids.iter().copied()))
            .count(tx)
            .await?
    };
    Ok((comments, pins))
}

async fn erase_matched_proposals(
    write: &mut Write<'_>,
    candidates: &[Uuid],
    entry: &entry::Model,
    (by, at): (Uuid, DateTime<Utc>),
) -> Result<Vec<Uuid>, KnowledgeError> {
    let proposals =
        lock_matched_proposals(write.transaction(), entry.tenant_id, candidates).await?;
    for &proposal in &proposals {
        ProposalTextErasure::new(
            entry.tenant_id,
            entry.space_id,
            proposal,
            by,
            at.fixed_offset(),
        )
        .apply(write.transaction(), write.entitlements())
        .await?;
    }
    Ok(proposals)
}

async fn lock_selected_version(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    number: i64,
) -> Result<version::Model, KnowledgeError> {
    let selected = selected_version(tx, entry, Some(number))
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    version::Entity::find_by_id(selected.id)
        .lock_exclusive()
        .one(tx)
        .await?
        .ok_or(KnowledgeError::NotFound)
}

pub(super) async fn erase_version(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    number: i64,
) -> Result<EraseKnowledgeResult, KnowledgeError> {
    let selected = lock_selected_version(write.transaction(), &entry, number).await?;
    if remaining_content(write.transaction(), selected.knowledge_id, selected.version)
        .await?
        .is_none()
    {
        return Ok(EraseKnowledgeResult {
            entry_id: erase_entry(write, caller, entry).await?,
            notice: None,
        });
    }
    let matched = matched_proposals(write.transaction(), &selected).await?;
    let matched_ids: Vec<Uuid> = matched.iter().map(|row| row.id).collect();
    let reopened_ids: Vec<Uuid> = matched
        .iter()
        .filter(|row| row.pending)
        .map(|row| row.id)
        .collect();
    stale_open_proposals(
        write,
        caller,
        WriteOperation::EraseKnowledge,
        (
            &entry,
            ProposalEnd::Withdrawn {
                cause: "knowledge_erased",
                version: Some(number),
                matched: &reopened_ids,
            },
        ),
        None,
    )
    .await?;
    let by = require_stored_id(caller.person_id())?;
    let at = Utc::now();
    let approved_proposals = erase_matched_proposals(write, &matched_ids, &entry, (by, at)).await?;
    let mut replay = KnowledgeVersionErasure::new(&selected, &entry, by, approved_proposals);
    replay.at = at;
    let notice = erase_version_rows(
        write.transaction(),
        &selected,
        &entry,
        (replay.by, replay.at),
        write.state().settings().core.texts.rules as u64,
    )
    .await?;
    let entry_id = replay.record(write, &entry).await?;
    record_version_erased_event(write, caller, &entry, number, selected.id);
    Ok(EraseKnowledgeResult { entry_id, notice })
}

fn record_version_erased_event(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: &entry::Model,
    number: i64,
    version_id: Uuid,
) {
    write.record_kind_metadata(
        WriteOperation::EraseKnowledge,
        KNOWLEDGE_VERSION_ERASED,
        &caller.tenant_id,
        (
            vec![object_refs("knowledge", entry.id, Some(entry.space_id))],
            [
                ("version".into(), serde_json::json!(number)),
                ("version_id".into(), serde_json::json!(version_id)),
            ]
            .into(),
        ),
    );
}

pub(super) async fn erase_version_rows(
    tx: &DatabaseTransaction,
    selected: &version::Model,
    entry: &entry::Model,
    (by, at): (Uuid, DateTime<Utc>),
    rules_limit: u64,
) -> Result<Option<Message>, KnowledgeError> {
    let remaining = remaining_content(tx, selected.knowledge_id, selected.version)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let notice = if entry.deleted_at.is_none() && entry.latest_version == Some(selected.version) {
        bring_back(tx, entry, (selected, remaining), rules_limit).await?
    } else {
        None
    };
    let mut model = selected.clone().into_active_model();
    model.content = Set(None);
    model.summary = Set(None);
    model.erased_by = Set(Some(by));
    model.erased_at = Set(Some(at.fixed_offset()));
    model.update(tx).await?;
    Ok(notice)
}

async fn bring_back(
    tx: &DatabaseTransaction,
    entry: &entry::Model,
    (erased, remaining): (&version::Model, version::Model),
    rules_limit: u64,
) -> Result<Option<Message>, KnowledgeError> {
    let body = remaining
        .content
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Knowledge content is missing"))?;
    let mut rule = remaining.rule;
    let mut notice = None;
    if rule {
        match check_rules_limit(tx, entry, true, body, rules_limit).await {
            Ok(()) => {}
            Err(KnowledgeError::RulesLimitReached { .. }) => {
                rule = false;
                notice = Some(message!(
                    messages,
                    "knowledge-erase-rules-fallback",
                    version = Value::Count(remaining.version)
                ));
            }
            Err(error) => return Err(error),
        }
    }
    let mut model = entry.clone().into_active_model();
    model.latest_version = Set(Some(remaining.version));
    model.rule = Set(rule);
    model.derived_display_name = Set(stored_derived_display_name(
        &entry.path,
        entry.display_name.as_deref(),
        Some(body),
    ));
    model.text_folded = Set(Some(fold_letters(&format!(
        "{}\n{body}",
        remaining.summary.as_deref().unwrap_or_default()
    ))));
    model.updated_at = Set(stored_time(now_millis()?)?);
    KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .update(model)
        .await?;
    // Erasure takes text, never files: the version back in force lists the entry's current ones.
    let mut restored = remaining.into_active_model();
    restored.file_ids = Set(erased.file_ids.clone());
    restored.update(tx).await?;
    Ok(notice)
}
