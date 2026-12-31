use anyhow::{Context, Result, bail, ensure};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::id::{decode_task_id, encode_task_id};
use super::short_links::{FoundLink, find_link, valid_link_token};
use crate::entity::{
    space_checkpoint as checkpoint, space_task as task, space_task_result as result,
};
use crate::repository::{SpaceRepository, TaskRepository};
use crate::require_live_tenant;

/// A live record the operator can erase, with its containing task's identity.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperatorRecord {
    pub kind: String,
    pub db_id: Uuid,
    pub public_id: String,
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub outermost_id: Uuid,
    pub key: String,
}

/// Resolves task IDs, record UUIDs and task or suggestion short links, without writing.
pub async fn resolve_operator_record(
    db: &impl ConnectionTrait,
    target: &str,
) -> Result<OperatorRecord> {
    let (record, task) = resolve_record_parts(db, target).await?;
    ensure!(
        SpaceRepository::builder()
            .connection(db)
            .build()
            .live_by_id(&task.space_id.to_string())
            .await?
            .is_some(),
        "record not found"
    );
    require_live_tenant(db, &task.tenant_id.to_string()).await?;
    Ok(record)
}

/// Resolves a record target even when its space or tenant is deleted, for resuming a pending act.
pub async fn resolve_operator_record_for_resume(
    db: &impl ConnectionTrait,
    target: &str,
) -> Result<Option<OperatorRecord>> {
    match resolve_record_parts(db, target).await {
        Ok((record, _)) => Ok(Some(record)),
        Err(_) => Ok(None),
    }
}

async fn resolve_record_parts(
    db: &impl ConnectionTrait,
    target: &str,
) -> Result<(OperatorRecord, task::Model)> {
    let (kind, id, parent) = if decode_task_id(target).is_some() {
        let task = TaskRepository::builder()
            .connection(db)
            .build()
            .by_random_id(target)
            .await?
            .context("record not found")?;
        ("task", task.id, task.id)
    } else if let Ok(id) = Uuid::parse_str(target) {
        ensure!(id.to_string() == target, "record UUID must be canonical");
        resolve_uuid(db, id).await?
    } else {
        let task = resolve_link(db, target).await?;
        ("task", task, task)
    };
    let task = task::Entity::find_by_id(parent)
        .one(db)
        .await?
        .context("record not found")?;
    let record = OperatorRecord {
        kind: kind.into(),
        db_id: id,
        public_id: if kind == "task" {
            encode_task_id(task.random_id)
        } else {
            id.to_string()
        },
        tenant_id: task.tenant_id,
        space_id: task.space_id,
        outermost_id: parent,
        key: format!("T-{}", task.number),
    };
    Ok((record, task))
}

async fn resolve_uuid(db: &impl ConnectionTrait, id: Uuid) -> Result<(&'static str, Uuid, Uuid)> {
    if task::Entity::find_by_id(id).one(db).await?.is_some() {
        return Ok(("task", id, id));
    }
    if let Some(row) = checkpoint::Entity::find_by_id(id).one(db).await? {
        return Ok(("checkpoint", id, row.task_id));
    }
    if let Some(row) = result::Entity::find_by_id(id).one(db).await? {
        return Ok(("result", id, row.task_id));
    }
    bail!("record not found or not yet erasable")
}

async fn resolve_link(db: &impl ConnectionTrait, target: &str) -> Result<Uuid> {
    let parsed = Url::parse(target).ok();
    let path = parsed.as_ref().map_or(target, Url::path);
    let parts: Vec<_> = path.trim_matches('/').split('/').collect();
    let (letter, token) = match parts.as_slice() {
        [token] => (None, *token),
        [letter @ ("t" | "n" | "g" | "r"), token] => (Some(*letter), *token),
        _ => bail!("record not found"),
    };
    ensure!(valid_link_token(token), "record not found");
    let (actual, public) = match find_link(db, token).await?.context("record not found")? {
        FoundLink::Task { id, .. } => ("t", Some(id)),
        FoundLink::Suggestion {
            task_id: Some(id), ..
        } => ("n", Some(id)),
        FoundLink::Suggestion { task_id: None, .. } => ("n", None),
        FoundLink::Goal { .. } => ("g", None),
        FoundLink::Request { .. } => ("r", None),
        _ => bail!("this kind of record cannot be erased here"),
    };
    ensure!(
        letter.is_none_or(|letter| letter == actual),
        "short-link kind does not match"
    );
    let public = public.context("record not yet erasable")?;
    let random = decode_task_id(&public).context("record not found")?;
    Ok(task::Entity::find()
        .filter(task::Column::RandomId.eq(random))
        .one(db)
        .await?
        .context("record not found")?
        .id)
}
