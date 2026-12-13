use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lorebay_core::{ActorChannel, ActorKind};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde_json::{Value, from_value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::audit_event::{Column, Entity, Model};

/// Attribution and record references retained for one event.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuditEntry {
    pub event_id: Uuid,
    pub tenant_id: Uuid,
    pub kind: String,
    pub actor_kind: Option<ActorKind>,
    /// The person who acted or the agent's sponsor, as recorded by the event producer.
    pub actor_person_id: Option<Uuid>,
    pub actor_agent_id: Option<Uuid>,
    pub actor_sign_in_id: Option<Uuid>,
    pub actor_token_id: Option<Uuid>,
    pub actor_channel: Option<ActorChannel>,
    pub target_kind: Option<String>,
    pub target_id: Option<Uuid>,
    pub target_key: Option<String>,
    pub target_token: Option<String>,
    pub space_id: Option<Uuid>,
    /// Event producers keep text and secrets out of all event fields, so metadata strings are codes.
    pub codes: BTreeMap<String, String>,
    pub is_deletion: bool,
    pub occurred_at: DateTime<Utc>,
}

impl TryFrom<Model> for AuditEntry {
    type Error = DbErr;

    fn try_from(model: Model) -> Result<Self, DbErr> {
        Ok(Self {
            event_id: model.event_id,
            tenant_id: model.tenant_id,
            kind: model.kind,
            actor_kind: model
                .actor_kind
                .map(Value::String)
                .map(from_value)
                .transpose()
                .map_err(json_error)?,
            actor_person_id: model.actor_person_id,
            actor_agent_id: model.actor_agent_id,
            actor_sign_in_id: model.actor_sign_in_id,
            actor_token_id: model.actor_token_id,
            actor_channel: model
                .actor_channel
                .map(Value::String)
                .map(from_value)
                .transpose()
                .map_err(json_error)?,
            target_kind: model.target_kind,
            target_id: model.target_id,
            target_key: model.target_key,
            target_token: model.target_token,
            space_id: model.space_id,
            codes: from_value(model.codes).map_err(json_error)?,
            is_deletion: model.is_deletion,
            occurred_at: model.occurred_at.with_timezone(&Utc),
        })
    }
}

/// A tenant's entries, newest first, at most `limit`.
///
/// Before serving or exporting this trusted read's raw entries, the Host must enforce org-admin
/// access and show entries in or about Private spaces only as counts to readers with neither
/// membership in those spaces nor Reach.
pub async fn list_audit_entries(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    limit: u64,
) -> Result<Vec<AuditEntry>, DbErr> {
    Entity::find()
        .filter(Column::TenantId.eq(tenant_id))
        .order_by_desc(Column::OccurredAt)
        .order_by_desc(Column::EventId)
        .limit(limit.min(MAX_SQL_LIMIT))
        .all(connection)
        .await?
        .into_iter()
        .map(AuditEntry::try_from)
        .collect()
}

const MAX_SQL_LIMIT: u64 = i64::MAX as u64;

fn json_error(error: serde_json::Error) -> DbErr {
    DbErr::Json(error.to_string())
}
