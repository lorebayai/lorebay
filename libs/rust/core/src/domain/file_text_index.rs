use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::covering_tombstones;
use lorebay_types::Surface;
use sea_orm::{IntoActiveModel, Set};
use uuid::Uuid;

use super::agent_file_stores::{read_texts_object, scanned_text_ref, version_scopes};
use super::request_decide::database_now;
use crate::entity::{space_agent_file_version as version, space_file_text as text};
use crate::operation::{object_ref, object_refs};
use crate::repository::{AgentFileVersionRepository, file_text::FileTextRepository};
use crate::search_text::fold_letters;
use crate::{FileStreams, LibraryState, WriteOperation};

/// Search a task's files and links, including the text that agents can read.
pub const FILE_SEARCH_SURFACE: Surface = Surface("file_search");

// The search contract limits the indexed prefix to one decimal megabyte.
const SEARCHED_BYTES: usize = 1_000_000;
const FILE_TEXT_LEASE: LeaseKey = LeaseKey::new(25);

pub(super) fn file_text_limit(state: &LibraryState) -> usize {
    state.settings().core.files.scanned_text.min(SEARCHED_BYTES)
}

pub(crate) struct IndexFileTextsJob;

impl Job for IndexFileTextsJob {
    fn key(&self) -> &str {
        "core.add_file_texts"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(FILE_TEXT_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let Some(state) = context.parts().get::<LibraryState>() else {
            return Box::pin(async { Err(anyhow::anyhow!("Core state is missing")) });
        };
        let interval = state.settings().core.files.text_index_every;
        let tick = context.clone();
        Box::pin(every(context, interval, async move || {
            index_tick(&tick).await
        }))
    }
}

async fn index_tick(context: &JobContext) -> Result<()> {
    let state = context
        .parts()
        .get::<LibraryState>()
        .context("Core state is missing")?;
    if !state.settings().released.contains(FILE_SEARCH_SURFACE) {
        return Ok(());
    }
    let streams = context
        .parts()
        .get::<FileStreams>()
        .context("File streams are missing")?;
    let limit = file_text_limit(&state);
    let applied = i64::try_from(limit)?;
    index_pass(context, &state, &streams, (limit, applied), None).await?;
    index_pass(context, &state, &streams, (limit, applied), Some(applied)).await
}

async fn index_pass(
    context: &JobContext,
    state: &LibraryState,
    streams: &FileStreams,
    limit: (usize, i64),
    stale: Option<i64>,
) -> Result<()> {
    let mut after = None;
    while !context.is_stopping() {
        let rows = context.step(versions_page(state, after, stale)).await?;
        let Some(last) = rows.last() else { break };
        after = Some(last.id);
        for row in rows {
            if context.is_stopping() {
                break;
            }
            let id = row.id;
            if let Err(error) = context.step(index_text(state, streams, row, limit)).await {
                tracing::warn!(%error, version = %id, "could not add file text to search");
            }
        }
    }
    Ok(())
}

async fn versions_page(
    state: &LibraryState,
    after: Option<Uuid>,
    stale: Option<i64>,
) -> Result<Vec<version::Model>> {
    state
        .run_server_read(async |read| {
            let repo = AgentFileVersionRepository::builder()
                .connection(read.transaction())
                .build();
            Ok(repo.text_index_page(after, stale).await?)
        })
        .await
}

async fn index_text(
    state: &LibraryState,
    streams: &FileStreams,
    row: version::Model,
    (limit, limit_bytes): (usize, i64),
) -> Result<()> {
    let Some((location, size, chain)) = scanned_text_ref(&row)? else {
        return Ok(());
    };
    let key = streams.keys.for_read(&chain).await?;
    let rendered = read_texts_object(streams, &key, &location, size, limit).await?;
    let visible = rendered.text.replace('\0', " ");
    let folded = fold_letters(&visible);
    let searched_bytes = rendered.text_cut.is_some().then_some(limit_bytes);
    state
        .run_write(async |write| {
            write.begin_server_operation_as(WriteOperation::AddFileTexts)?;
            let tx = write.transaction();
            let repo = AgentFileVersionRepository::builder().connection(tx).build();
            let texts = FileTextRepository(tx);
            let Some(locked) = repo.lock_for_text_index(row.id).await? else {
                write.finish_without_record();
                return Ok(());
            };
            if locked.text_storage_key != row.text_storage_key
                || (locked.text_indexed_at.is_some()
                    && texts.limit(row.id).await? == Some(limit_bytes))
                || !covering_tombstones(tx, &version_scopes(&locked))
                    .await?
                    .is_empty()
            {
                write.finish_without_record();
                return Ok(());
            }
            let now = database_now(tx).await?.fixed_offset();
            texts
                .upsert(text::ActiveModel {
                    version_id: Set(locked.id),
                    tenant_id: Set(locked.tenant_id),
                    space_id: Set(locked.space_id),
                    file_id: Set(locked.file_id),
                    text: Set(visible),
                    text_folded: Set(folded),
                    limit_bytes: Set(limit_bytes),
                    searched_bytes: Set(searched_bytes),
                    created_at: Set(now),
                    updated_at: Set(now),
                })
                .await?;
            let mut refs = object_refs("file", locked.file_id, Some(locked.space_id));
            refs.outermost = locked.task_id.map(|id| object_ref("task", id));
            refs.version = locked.version_number;
            let mut active = locked.into_active_model();
            active.text_indexed_at = Set(Some(now));
            repo.update(active).await?;
            write.record_metadata(
                WriteOperation::AddFileTexts,
                &row.tenant_id.to_string(),
                vec![refs],
                Default::default(),
            );
            Ok(())
        })
        .await
}
