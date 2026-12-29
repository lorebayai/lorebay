use chrono::{DateTime, Utc};
use lorebay_messages::{Message, Value, message};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};
use uuid::Uuid;

use super::knowledge_erase::{
    EraseKnowledgePreview, EraseKnowledgeResult, entry_preview, erase_entry,
};
use super::knowledge_erasure::KnowledgeVersionErasure;
use super::knowledge_input::stored_derived_display_name;
use super::knowledge_rebase::{ProposalEnd, stale_open_proposals};
use super::knowledge_rules::check_rules_limit;
use super::stored::{require_stored_id, stored_time};
use super::time::now_millis;
use crate::entity::{
    space_comment as comment, space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version,
};
use crate::events::KNOWLEDGE_VERSION_ERASED;
use crate::operation::object_refs;
use crate::repository::{KnowledgeRepository, KnowledgeVersionRepository};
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
    Ok(EraseKnowledgePreview {
        target: TargetKind::KnowledgeEntry,
        version: Some(number),
        erases_entry: false,
        versions: 1,
        proposals: proposal::Entity::find()
            .filter(proposal::Column::KnowledgeId.eq(entry.id))
            .filter(proposal::Column::BaseVersion.eq(number))
            .filter(proposal::Column::Status.eq("pending"))
            .count(tx)
            .await?,
        comments: comment::Entity::find()
            .filter(comment::Column::VersionId.eq(selected.id))
            .count(tx)
            .await?,
        pins: 0,
    })
}

pub(super) async fn erase_version(
    write: &mut Write<'_>,
    caller: &Caller,
    entry: entry::Model,
    number: i64,
) -> Result<EraseKnowledgeResult, KnowledgeError> {
    let selected = selected_version(write.transaction(), &entry, Some(number))
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let selected = version::Entity::find_by_id(selected.id)
        .lock_exclusive()
        .one(write.transaction())
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    if remaining_content(write.transaction(), selected.knowledge_id, selected.version)
        .await?
        .is_none()
    {
        return Ok(EraseKnowledgeResult {
            entry_id: erase_entry(write, caller, entry).await?,
            notice: None,
        });
    }
    stale_open_proposals(
        write,
        caller,
        WriteOperation::EraseKnowledge,
        (
            &entry,
            ProposalEnd::Withdrawn {
                cause: "knowledge_erased",
                version: Some(number),
            },
        ),
        None,
    )
    .await?;
    let replay = KnowledgeVersionErasure::new(&selected, require_stored_id(caller.person_id())?);
    let notice = erase_version_rows(
        write.transaction(),
        &selected,
        &entry,
        (replay.by, replay.at),
        write.state().settings().core.texts.rules as u64,
    )
    .await?;
    let entry_id = replay.record(write, &entry).await?;
    write.record_kind_metadata(
        WriteOperation::EraseKnowledge,
        KNOWLEDGE_VERSION_ERASED,
        &caller.tenant_id,
        (
            vec![object_refs("knowledge", entry.id, Some(entry.space_id))],
            [
                ("version".into(), serde_json::json!(number)),
                ("version_id".into(), serde_json::json!(selected.id)),
            ]
            .into(),
        ),
    );
    Ok(EraseKnowledgeResult { entry_id, notice })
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
        bring_back(tx, entry, remaining, rules_limit).await?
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
    remaining: version::Model,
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
    Ok(notice)
}
