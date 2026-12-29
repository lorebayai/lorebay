use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lorebay_storage::StorageError;
use sea_orm::DatabaseTransaction;
use serde_json::{Map, json};
use uuid::Uuid;

use crate::entity::space_agent_file_version as version;
use crate::operation::{object_ref, object_refs};
use crate::{
    AgentFileError, Entitlements, Event, EventKind, EventLog, FILE_BYTES_FREED, FILE_STORE_ENDED,
    FreedBytes, Refs, StorageOrigin,
};

pub(super) struct StorageSettlement<'a> {
    pub entitlements: &'a dyn Entitlements,
    pub job: Option<PurgeEvents<'a>>,
}

pub(super) struct PurgeEvents<'a> {
    pub log: &'a EventLog,
    pub origins: &'a BTreeMap<(Uuid, Uuid), StorageOrigin>,
}

impl StorageSettlement<'_> {
    pub async fn settle_versions(
        &self,
        tx: &DatabaseTransaction,
        rows: &[version::Model],
        now: DateTime<Utc>,
    ) -> Result<(), AgentFileError> {
        let mut events = Vec::new();
        let mut frees: Vec<(StorageOrigin, Vec<FreedBytes>)> = Vec::new();
        for row in rows.iter().filter(|row| {
            row.erased_at.is_none() && row.refused_at.is_none() && row.completed_at.is_some()
        }) {
            let origin = self.origin_for(row)?;
            let freed = freed_version(row)?;
            if self.job.is_some() {
                events.push(freed_event(row, &freed, origin, now));
            }
            if let Some((_, group)) = frees.iter_mut().find(|(kind, _)| *kind == origin) {
                group.push(freed);
            } else {
                frees.push((origin, vec![freed]));
            }
        }
        for (origin, freed) in frees {
            self.entitlements.free_bytes(tx, &freed, origin).await?;
        }
        for row in rows.iter().filter(|row| is_pending(row)) {
            let origin = self.origin_for(row)?;
            self.entitlements
                .settle_store(tx, row.id, None, origin)
                .await?;
            if self.job.is_some() {
                events.push(ended_event(row, origin, now));
            }
        }
        if let Some(job) = &self.job {
            job.log
                .append(tx, &events)
                .await
                .map_err(anyhow::Error::from)?;
        }
        Ok(())
    }

    fn origin_for(&self, row: &version::Model) -> Result<StorageOrigin, StorageError> {
        match &self.job {
            None => Ok(StorageOrigin::Inline),
            Some(job) => job
                .origins
                .get(&(row.tenant_id, row.space_id))
                .copied()
                .ok_or(StorageError::Corrupt),
        }
    }
}

pub(super) fn ended_store_refs(row: &version::Model) -> Refs {
    let mut refs = object_refs("file", row.file_id, Some(row.space_id));
    refs.outermost = match (row.task_id, row.goal_id) {
        (Some(task_id), None) => Some(object_ref("task", task_id)),
        (None, Some(goal_id)) => Some(object_ref("goal", goal_id)),
        _ => None,
    };
    refs
}

fn is_pending(row: &version::Model) -> bool {
    row.erased_at.is_none() && row.refused_at.is_none() && row.completed_at.is_none()
}

fn freed_version(row: &version::Model) -> Result<FreedBytes, StorageError> {
    let bytes = row
        .size
        .and_then(|size| u64::try_from(size).ok())
        .ok_or(StorageError::Corrupt)?;
    Ok(FreedBytes {
        id: row.id,
        person_id: row.person_id.ok_or(StorageError::Corrupt)?.to_string(),
        agent_id: row.agent_id,
        bytes,
    })
}

fn freed_event(
    row: &version::Model,
    freed: &FreedBytes,
    origin: StorageOrigin,
    now: DateTime<Utc>,
) -> Event {
    let space_id = (origin == StorageOrigin::DeleteSpaceRows).then_some(row.space_id);
    job_event(
        row.tenant_id,
        FILE_BYTES_FREED,
        origin,
        now,
        (
            Refs {
                space_id,
                ..Refs::default()
            },
            Map::from_iter([
                ("id".to_owned(), json!(freed.id)),
                ("bytes".to_owned(), json!(freed.bytes)),
                ("person_id".to_owned(), json!(freed.person_id)),
                ("agent_id".to_owned(), json!(freed.agent_id)),
            ]),
        ),
    )
}

fn ended_event(row: &version::Model, origin: StorageOrigin, now: DateTime<Utc>) -> Event {
    job_event(
        row.tenant_id,
        FILE_STORE_ENDED,
        origin,
        now,
        (
            if row.knowledge_id.is_some() {
                Refs::default()
            } else {
                ended_store_refs(row)
            },
            Map::from_iter([("store_id".to_owned(), json!(row.id))]),
        ),
    )
}

fn job_event(
    tenant: Uuid,
    kind: EventKind,
    origin: StorageOrigin,
    now: DateTime<Utc>,
    (refs, metadata): (Refs, Map<String, serde_json::Value>),
) -> Event {
    let operation = match origin {
        StorageOrigin::DeletePurgeScopes => "DeletePurgeScopes",
        StorageOrigin::DeleteSpaceRows => "DeleteSpaceRows",
        StorageOrigin::DeleteTenantRows => "DeleteTenantRows",
        StorageOrigin::EndAbandonedStores => "EndAbandonedStores",
        StorageOrigin::Inline => "Inline",
    };
    Event::builder()
        .id(Uuid::now_v7())
        .tenant_id(tenant)
        .kind(kind.name)
        .schema_version(kind.version)
        .operation(operation)
        .occurred_at(now)
        .refs(refs)
        .metadata(metadata)
        .build()
}
