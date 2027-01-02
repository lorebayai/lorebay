use anyhow::{Context, Result, bail, ensure};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::id::{decode_task_id, encode_task_id};
use super::key::{KeyKind, format_key};
use super::short_links::{FoundLink, find_link, valid_link_token};
use crate::entity::{
    space_checkpoint as checkpoint, space_goal as goal, space_goal_plan as plan,
    space_goal_round as round, space_goal_update as update, space_person_request as request,
    space_task as task, space_task_result as result,
};
use crate::repository::{SpaceRepository, TaskRepository};
use crate::require_live_tenant;

/// A live record the operator can erase, with its outermost record's identity.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OperatorRecord {
    pub kind: String,
    pub db_id: Uuid,
    pub public_id: String,
    pub tenant_id: Uuid,
    pub space_id: Option<Uuid>,
    pub outermost_kind: String,
    pub outermost_id: Uuid,
    pub key: String,
}

/// Resolves task IDs, record UUIDs and task, goal, request or suggestion short links, without writing.
pub async fn resolve_operator_record(
    db: &impl ConnectionTrait,
    target: &str,
) -> Result<OperatorRecord> {
    let record = resolve_record_parts(db, target).await?;
    if let Some(space_id) = record.space_id {
        ensure!(
            SpaceRepository::builder()
                .connection(db)
                .build()
                .live_by_id(&space_id.to_string())
                .await?
                .is_some(),
            "record not found"
        );
    }
    require_live_tenant(db, &record.tenant_id.to_string()).await?;
    Ok(record)
}

/// Resolves a record target even when its space or tenant is deleted, for resuming a pending act.
pub async fn resolve_operator_record_for_resume(
    db: &impl ConnectionTrait,
    target: &str,
) -> Result<Option<OperatorRecord>> {
    match resolve_record_parts(db, target).await {
        Ok(record) => Ok(Some(record)),
        Err(_) => Ok(None),
    }
}

async fn resolve_record_parts(db: &impl ConnectionTrait, target: &str) -> Result<OperatorRecord> {
    let (kind, id, outermost_kind, outermost_id) = if decode_task_id(target).is_some() {
        let task = TaskRepository::builder()
            .connection(db)
            .build()
            .by_random_id(target)
            .await?
            .context("record not found")?;
        ("task", task.id, "task", task.id)
    } else if let Ok(id) = Uuid::parse_str(target) {
        ensure!(id.to_string() == target, "record UUID must be canonical");
        resolve_uuid(db, id).await?
    } else {
        resolve_link(db, target).await?
    };
    build_record(db, kind, id, outermost_kind, outermost_id).await
}

async fn build_record(
    db: &impl ConnectionTrait,
    kind: &str,
    id: Uuid,
    outermost_kind: &str,
    outermost_id: Uuid,
) -> Result<OperatorRecord> {
    let (tenant_id, space_id, public_id, key) = match outermost_kind {
        "task" => {
            let row = task::Entity::find_by_id(outermost_id)
                .one(db)
                .await?
                .context("record not found")?;
            let public_id = if kind == "task" {
                encode_task_id(row.random_id)
            } else {
                id.to_string()
            };
            (
                row.tenant_id,
                Some(row.space_id),
                public_id,
                format_key(KeyKind::Task, row.number),
            )
        }
        "goal" => {
            let row = goal::Entity::find_by_id(outermost_id)
                .one(db)
                .await?
                .context("record not found")?;
            (
                row.tenant_id,
                Some(row.space_id),
                id.to_string(),
                format_key(KeyKind::Goal, row.number),
            )
        }
        _ => {
            let row = request::Entity::find_by_id(outermost_id)
                .one(db)
                .await?
                .context("record not found")?;
            let key = row
                .number
                .map_or_else(|| "-".into(), |n| format_key(KeyKind::Request, n));
            (row.tenant_id, row.space_id, id.to_string(), key)
        }
    };
    Ok(OperatorRecord {
        kind: kind.into(),
        db_id: id,
        public_id,
        tenant_id,
        space_id,
        outermost_kind: outermost_kind.into(),
        outermost_id,
        key,
    })
}

async fn resolve_uuid(
    db: &impl ConnectionTrait,
    id: Uuid,
) -> Result<(&'static str, Uuid, &'static str, Uuid)> {
    if task::Entity::find_by_id(id).one(db).await?.is_some() {
        return Ok(("task", id, "task", id));
    }
    if let Some(row) = checkpoint::Entity::find_by_id(id).one(db).await? {
        return Ok(("checkpoint", id, "task", row.task_id));
    }
    if let Some(row) = result::Entity::find_by_id(id).one(db).await? {
        return Ok(("result", id, "task", row.task_id));
    }
    if goal::Entity::find_by_id(id).one(db).await?.is_some() {
        return Ok(("goal", id, "goal", id));
    }
    if let Some(row) = plan::Entity::find_by_id(id).one(db).await? {
        return Ok(("plan", id, "goal", row.goal_id));
    }
    if let Some(row) = round::Entity::find_by_id(id).one(db).await? {
        return Ok(("round", id, "goal", row.goal_id));
    }
    if let Some(row) = update::Entity::find_by_id(id).one(db).await? {
        return Ok(("update", id, "goal", row.goal_id));
    }
    if request::Entity::find_by_id(id).one(db).await?.is_some() {
        return Ok(("request", id, "request", id));
    }
    bail!("record not found")
}

async fn resolve_link(
    db: &impl ConnectionTrait,
    target: &str,
) -> Result<(&'static str, Uuid, &'static str, Uuid)> {
    let parsed = Url::parse(target).ok();
    let path = parsed.as_ref().map_or(target, Url::path);
    let parts: Vec<_> = path.trim_matches('/').split('/').collect();
    let (letter, token) = match parts.as_slice() {
        [token] => (None, *token),
        [letter @ ("t" | "n" | "g" | "r"), token] => (Some(*letter), *token),
        _ => bail!("record not found"),
    };
    ensure!(valid_link_token(token), "record not found");
    let link = find_link(db, token).await?.context("record not found")?;
    let (actual, resolved_kind, target_id) = match link {
        FoundLink::Task { id, .. } => ("t", "task", task_uuid_from_public(db, &id).await?),
        FoundLink::Suggestion {
            task_id: Some(id), ..
        } => ("n", "task", task_uuid_from_public(db, &id).await?),
        FoundLink::Suggestion {
            goal_id: Some(id), ..
        } => (
            "n",
            "goal",
            Uuid::parse_str(&id).context("record not found")?,
        ),
        FoundLink::Goal { goal_id, .. } => (
            "g",
            "goal",
            Uuid::parse_str(&goal_id).context("record not found")?,
        ),
        FoundLink::Request { request_id, .. } => (
            "r",
            "request",
            Uuid::parse_str(&request_id).context("record not found")?,
        ),
        _ => bail!("this kind of record cannot be erased here"),
    };
    ensure!(
        letter.is_none_or(|letter| letter == actual),
        "short-link kind does not match"
    );
    Ok((resolved_kind, target_id, resolved_kind, target_id))
}

async fn task_uuid_from_public(db: &impl ConnectionTrait, public: &str) -> Result<Uuid> {
    let random = decode_task_id(public).context("record not found")?;
    Ok(task::Entity::find()
        .filter(task::Column::RandomId.eq(random))
        .one(db)
        .await?
        .context("record not found")?
        .id)
}
