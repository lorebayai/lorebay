use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::Database;
use lorebay_jobs::LeaseKey;
use lorebay_renderer::{PreviewKind, RenditionKind};
use lorebay_storage::{StorageError, lock_scope_for_publish};
use lorebay_types::Parts;
use sea_orm::{DatabaseTransaction, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::agent_file_stores::scope_chain;
use super::super::agent_files::version_record_id;
use super::kinds::{Planned, plan, rendition_name};
use crate::entity::{render_job, space_agent_file_version as version};
use crate::repository::{AgentFileRepository, AgentFileVersionRepository, RenderJobRepository};
use crate::{Applied, ChangeConsumer, Event, HandlerVersion, LogHandler, Start};

/// Makes the preview jobs of uploaded files up to `largest_preview` bytes.
pub fn previews_consumer(
    renderer: Vec<PreviewKind>,
    largest_preview: u64,
) -> Arc<dyn ChangeConsumer> {
    Arc::new(PreviewsConsumer {
        renderer,
        largest_preview,
    })
}

/// Makes the version's pending jobs, of every planned rendition or of `only` one.
pub(in crate::domain) async fn create_jobs(
    tx: &DatabaseTransaction,
    (file_id, number): (Uuid, i64),
    (renderer, largest_preview): (&[PreviewKind], u64),
    only: Option<RenditionKind>,
    created_at: DateTime<Utc>,
) -> Result<()> {
    let Some((name, row)) = uploaded_version(tx, file_id, number).await? else {
        return Ok(());
    };
    create_jobs_for_version(
        tx,
        (Some(&name), &row),
        (renderer, largest_preview),
        only,
        created_at,
    )
    .await
}

/// The caller already holds the file lock and has the current version row.
pub(in crate::domain) async fn create_jobs_for_version(
    tx: &DatabaseTransaction,
    (name, row): (Option<&str>, &version::Model),
    (renderer, largest_preview): (&[PreviewKind], u64),
    only: Option<RenditionKind>,
    created_at: DateTime<Utc>,
) -> Result<()> {
    let Some(name) = name.filter(|_| row.completed_at.is_some() && row.erased_at.is_none()) else {
        return Ok(());
    };
    match lock_scope_for_publish(tx, &scope_chain(row)?).await {
        Ok(()) => {}
        Err(StorageError::ScopeErased(_)) => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    let size = u64::try_from(row.size.ok_or(StorageError::Corrupt)?)?;
    let scanned = row.scanned == Some(true);
    if let Planned::Jobs(kind, kinds) = plan(name, (size, largest_preview), renderer, scanned) {
        let record_id = version_record_id(row)?;
        let rows = kinds
            .into_iter()
            .filter(|&rendition| only.is_none_or(|one| one == rendition))
            .map(|rendition| {
                let kinds = (kind.as_str(), rendition_name(rendition));
                pending_job(row, record_id, created_at, kinds)
            })
            .collect();
        RenderJobRepository::builder()
            .connection(tx)
            .build()
            .insert_pending(rows)
            .await?;
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PreviewsConsumer {
    renderer: Vec<PreviewKind>,
    largest_preview: u64,
}

impl ChangeConsumer for PreviewsConsumer {
    fn name(&self) -> &str {
        "previews"
    }
    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for PreviewsConsumer {
    fn handler_version(&self) -> HandlerVersion {
        HandlerVersion::builder().library(4).build()
    }
    fn lease_key(&self) -> LeaseKey {
        LeaseKey::new(22)
    }
    fn start(&self) -> Start {
        Start::Backfill
    }
    fn versions(&self, kind: &str) -> Option<&[i16]> {
        matches!(kind, "file.uploaded" | "file.restored").then_some(&[1])
    }
    fn read<'a>(
        &'a self,
        _database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        Box::pin(async { Ok(Parts::default()) })
    }
    fn apply<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        event: &'a Event,
        _read: &'a Parts,
        _after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let file_id = event
                .refs
                .record
                .as_ref()
                .filter(|record| record.kind == "file")
                .context("upload event has no file ref")?
                .id;
            let number = event
                .refs
                .version
                .filter(|number| *number > 0)
                .context("upload event has no version ref")?;
            let version = (file_id, number);
            let planning = (self.renderer.as_slice(), self.largest_preview);
            create_jobs(tx, version, planning, None, event.occurred_at).await?;
            Ok(Applied::Done)
        })
    }
    fn committed<'a>(
        &'a self,
        _database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn resync<'a>(
        &'a self,
        _database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

pub(in crate::domain) fn pending_job(
    row: &version::Model,
    record_id: Uuid,
    created_at: DateTime<Utc>,
    (file_kind, rendition_kind): (&str, &str),
) -> render_job::ActiveModel {
    render_job::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(row.tenant_id),
        space_id: Set(row.space_id),
        record_id: Set(record_id),
        file_id: Set(row.file_id),
        version_id: Set(row.id),
        rendition_kind: Set(rendition_kind.into()),
        file_kind: Set(file_kind.into()),
        size: Set(row.size.unwrap_or_default()),
        state: Set(super::RenditionState::Pending.as_str().into()),
        reason: Set(None),
        attempts: Set(0),
        attempt_id: Set(None),
        location: Set(None),
        grant_hash: Set(None),
        claimed_until: Set(None),
        agent_sign_in_id: Set(None),
        person_sign_in_id: Set(None),
        agent_session_key: Set(None),
        channel: Set(None),
        rendition_size: Set(None),
        parts: Set(None),
        facts: Set(None),
        created_at: Set(created_at.fixed_offset()),
        updated_at: Set(created_at.fixed_offset()),
        recorded_at: Set(None),
        failed_at: Set(None),
    }
}

async fn uploaded_version(
    tx: &DatabaseTransaction,
    file_id: Uuid,
    number: i64,
) -> Result<Option<(String, version::Model)>> {
    let Some(file) = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(file_id)
        .await?
    else {
        return Ok(None);
    };
    let Some(name) = file.file_name else {
        return Ok(None);
    };
    let Some(row) = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_file_and_number(file_id, number)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some((name, row)))
}
