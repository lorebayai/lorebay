use std::collections::BTreeMap;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_core::{
    ChangeConsumer, Event, EventLog, FactName, OperationWriteRecord, RecordRef, Refs,
    TOKEN_STOPPED, TokenRequestState, WriteOperation, WriteScope, token_requests_in,
};
use lorebay_types::{Clock, unix_millis};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use serde_json::json;
use uuid::Uuid;

use super::stored::stored_time;
use crate::entity::personal_token::{Column, Entity, Model};
use crate::repository::personal_token::PersonalTokenRepository;

pub(crate) struct TokenLifecycle {
    log: EventLog,
    clock: Arc<dyn Clock>,
}

pub(crate) fn consumer(log: EventLog, clock: Arc<dyn Clock>) -> Arc<dyn ChangeConsumer> {
    Arc::new(TokenLifecycle { log, clock })
}

impl ChangeConsumer for TokenLifecycle {
    fn name(&self) -> &str {
        "auth.tokens"
    }
    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let now = unix_millis(self.clock.now())?;
            let now_time = stored_time(now)?;
            for event in events {
                if matches!(
                    event.kind.as_str(),
                    "request.resolved" | "request.withdrawn"
                ) {
                    resolve_token_request(&self.log, tx, event, now).await?;
                    continue;
                }
                let Some(space) = event.refs.space_id else {
                    continue;
                };
                let person = event
                    .refs
                    .record
                    .as_ref()
                    .filter(|r| r.kind == "person")
                    .map(|r| r.id);
                let reason = match event.kind.as_str() {
                    "member.left" | "member.removed" if person.is_some() => "left_space",
                    "space.deleted" => "space_deleted",
                    _ => continue,
                };
                let mut query = Entity::find()
                    .filter(Column::TenantId.eq(event.tenant_id))
                    .filter(Column::SpaceId.eq(space))
                    .filter(Column::EndedAt.is_null())
                    .filter(Column::ExpiresAt.gt(now_time))
                    .order_by_asc(Column::Id);
                if let Some(person) = person {
                    query = query.filter(Column::PersonId.eq(person));
                }
                let query = if tx.get_database_backend() == DbBackend::Postgres {
                    query.lock_exclusive()
                } else {
                    query
                };
                let rows = query.all(tx).await?;
                if rows.is_empty() {
                    continue;
                }
                let name = space_name(tx, space).await?;
                let line = if reason == "space_deleted" {
                    format!("{name} was deleted")
                } else {
                    format!("you left {name}")
                };
                stop(&self.log, tx, rows, (reason, &line), now).await?;
            }
            Ok(())
        })
    }
}

pub(crate) async fn stop(
    log: &EventLog,
    tx: &DatabaseTransaction,
    rows: Vec<Model>,
    reason: (&str, &str),
    now: i64,
) -> Result<(), DbErr> {
    if rows.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = rows.iter().map(|r| r.id).collect();
    let changed = PersonalTokenRepository::builder()
        .connection(tx)
        .build()
        .end(&ids, stored_time(now)?, "stopped", Some(reason))
        .await?;
    if changed.is_empty() {
        return Ok(());
    }
    let records: Vec<_> = changed
        .into_iter()
        .map(|row| {
            OperationWriteRecord::builder()
                .operation(WriteOperation::RevokeToken)
                .event_kind(Some(TOKEN_STOPPED))
                .caller(None)
                .scope(WriteScope::Tenant(row.tenant_id.to_string()))
                .space_id(row.space_id.map(|id| id.to_string()))
                .refs(vec![
                    Refs::builder()
                        .space_id(row.space_id)
                        .record(Some(RecordRef::builder().kind("token").id(row.id).build()))
                        .build(),
                ])
                .metadata(BTreeMap::from([
                    (
                        "reason".into(),
                        json!(if row.request_id.is_some() {
                            "server_rule"
                        } else {
                            reason.0
                        }),
                    ),
                    ("person_id".into(), json!(row.person_id)),
                ]))
                .fact_names(BTreeMap::from([(
                    row.id,
                    FactName {
                        name: row.name,
                        scopes: Vec::new(),
                    },
                )]))
                .build()
        })
        .collect();
    log.append_write_events(tx, &records)
        .await
        .map_err(|e| DbErr::Custom(e.to_string()))
}

async fn resolve_token_request(
    log: &EventLog,
    tx: &DatabaseTransaction,
    event: &Event,
    now: i64,
) -> anyhow::Result<()> {
    let Some(tenant) = event.tenant_id else {
        return Ok(());
    };
    let Some(request) = event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == "request")
    else {
        return Ok(());
    };
    let repo = PersonalTokenRepository::builder().connection(tx).build();
    let Some(row) = repo.waiting_for_request(tenant, request.id).await? else {
        return Ok(());
    };
    let requests = token_requests_in(tx, &tenant.to_string(), &[request.id]).await?;
    match requests.get(&request.id) {
        Some(TokenRequestState::Approved) => {
            repo.release_request(row.id, stored_time(now)?).await?
        }
        Some(TokenRequestState::Stopped) => {
            let reason = (
                row.reason_code.clone().unwrap_or_default(),
                row.reason_name.clone().unwrap_or_default(),
            );
            stop(log, tx, vec![row], (&reason.0, &reason.1), now).await?;
        }
        _ => {}
    }
    Ok(())
}

async fn space_name(tx: &DatabaseTransaction, space: Uuid) -> Result<String, DbErr> {
    lorebay_core::notification_names_in(tx, &[space])
        .await?
        .remove(&space)
        .ok_or_else(|| DbErr::RecordNotFound("Token space was not found".into()))
}
