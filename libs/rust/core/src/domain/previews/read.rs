use lorebay_renderer::{Facts, PreviewKind, RenditionKind};
use lorebay_storage::StorageError;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::{Position, Url};
use uuid::Uuid;

use super::super::agent_file_stores::{check_scopes, resolve_file_version};
use super::super::agent_files::path_file;
use super::super::key::{ItemRef, KeyKind};
use super::super::space_access::check_caller_namespace;
use super::super::stored::stored_id;
use super::RenditionState;
use super::kinds::{Planned, PreviewFileKind, plan, rendition_name};
use crate::entity::{render_job, space_agent_file as file, space_agent_file_version as version};
use crate::repository::{AgentFileVersionRepository, RenderJobRepository};
use crate::{
    ActorChannel, AgentFileError, CallTarget, Caller, CallerError, FileAt, LibraryState,
    TenantError,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FilePreview {
    pub version_id: Uuid,
    pub state: &'static str,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub renditions: Vec<FileRendition>,
    pub facts: Facts,
    pub changed_slides: Option<Vec<u32>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileRendition {
    pub kind: &'static str,
    pub state: &'static str,
    pub reason: Option<String>,
    pub parts: u32,
}

#[derive(Debug, Error)]
pub enum PreviewError {
    #[error("{0}")]
    BrowserOnly(String),
    #[error(transparent)]
    File(#[from] AgentFileError),
}

impl From<CallerError> for PreviewError {
    fn from(error: CallerError) -> Self {
        Self::File(AgentFileError::Caller(error))
    }
}
impl From<anyhow::Error> for PreviewError {
    fn from(error: anyhow::Error) -> Self {
        Self::File(AgentFileError::Internal(error))
    }
}
impl From<DbErr> for PreviewError {
    fn from(error: DbErr) -> Self {
        Self::File(AgentFileError::Database(error))
    }
}
impl From<TenantError> for PreviewError {
    fn from(error: TenantError) -> Self {
        Self::File(AgentFileError::Tenant(error))
    }
}

/// Reads one live version's preview state for a browser session in its current namespace.
pub async fn get_file_preview(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    at: FileAt<'_>,
    version: &str,
) -> Result<FilePreview, PreviewError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Err(PreviewError::BrowserOnly(browser_only_refusal(state)));
    }
    let result = state
        .run_read(
            caller,
            "get_file_preview",
            CallTarget::Space(at.space),
            async |handle| {
                let tx = handle.transaction();
                check_caller_namespace(tx, caller, namespace).await?;
                let parent = path_file(
                    handle,
                    caller,
                    at.space,
                    ItemRef::parse(KeyKind::File, at.file),
                )
                .await?;
                let name = parent
                    .file_name
                    .as_deref()
                    .ok_or(AgentFileError::NotFound)?;
                let row = preview_version(tx, &parent, version).await?;
                check_scopes(tx, &row).await?;
                let size = row
                    .size
                    .and_then(|size| u64::try_from(size).ok())
                    .ok_or_else(|| anyhow::Error::from(StorageError::Corrupt))?;
                let jobs = RenderJobRepository::builder()
                    .connection(tx)
                    .build()
                    .for_version(row.id)
                    .await?;
                let preview =
                    file_preview(row.id, name, size, &state.settings().preview_kinds, &jobs)?;
                Ok(preview)
            },
        )
        .await;
    match result {
        Err(PreviewError::File(AgentFileError::VersionDeleted { .. })) => {
            Err(AgentFileError::NotFound.into())
        }
        other => other,
    }
}

pub(crate) fn browser_only_refusal(state: &LibraryState) -> String {
    let web = Url::parse(&state.settings().web_base).ok();
    let host = web.as_ref().map_or("this host", |url| {
        &url[Position::BeforeHost..Position::AfterPort]
    });
    lorebay_http::browser_only_detail(host)
}

async fn preview_version(
    tx: &DatabaseTransaction,
    parent: &file::Model,
    selected: &str,
) -> Result<version::Model, AgentFileError> {
    let row = if let Ok(number) = selected.parse::<i64>() {
        if number <= 0 || number.to_string() != selected {
            return Err(AgentFileError::NotFound);
        }
        resolve_file_version(tx, parent, Some(number)).await?
    } else if let Some(id) = stored_id(selected) {
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .by_id(id, false)
            .await?
    } else {
        return Err(AgentFileError::NotFound);
    };
    row.filter(|row| {
        row.file_id == parent.id && row.completed_at.is_some() && row.erased_at.is_none()
    })
    .ok_or(AgentFileError::NotFound)
}

fn rendition_state(
    kind: RenditionKind,
    file_kind: PreviewFileKind,
    rows: &[render_job::Model],
) -> Result<FileRendition, anyhow::Error> {
    let row = rows
        .iter()
        .find(|row| row.rendition_kind == rendition_name(kind));
    let state = match row {
        Some(row) => {
            if PreviewFileKind::parse(&row.file_kind) != Some(file_kind) {
                return Err(StorageError::Corrupt.into());
            }
            RenditionState::parse(&row.state).ok_or(StorageError::Corrupt)?
        }
        None => RenditionState::Pending,
    };
    Ok(FileRendition {
        kind: rendition_name(kind),
        state: state.preview_state(),
        reason: row.and_then(|row| row.reason.clone()),
        parts: 0,
    })
}

fn file_preview(
    version_id: Uuid,
    name: &str,
    size: u64,
    renderer: &[PreviewKind],
    jobs: &[render_job::Model],
) -> Result<FilePreview, anyhow::Error> {
    let mut preview = FilePreview {
        version_id,
        state: "preparing",
        reason: None,
        detail: None,
        renditions: Vec::new(),
        facts: Facts::default(),
        changed_slides: None,
    };
    match plan(name, size, renderer) {
        Planned::Failed(reason) => {
            preview.state = "failed";
            preview.reason = Some(reason.code().into());
            preview.detail = Some(reason.detail(size));
        }
        Planned::Jobs(kind, kinds) => {
            preview.renditions = kinds
                .into_iter()
                .map(|rendition| rendition_state(rendition, kind, jobs))
                .collect::<Result<_, _>>()?;
            if let Some(failed) = preview
                .renditions
                .iter()
                .find(|rendition| rendition.kind != "scriptless" && rendition.state == "failed")
            {
                preview.state = "failed";
                preview.reason.clone_from(&failed.reason);
            } else if preview
                .renditions
                .iter()
                .all(|rendition| rendition.state == "ready")
            {
                preview.state = "ready";
            }
        }
    }
    Ok(preview)
}
