use std::collections::{HashMap, HashSet};

use lorebay_storage::{Scope, StorageError, covering_tombstones};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::agent_file_stores::version_scopes;
use super::super::space_access::{READ_ROLES, check_caller_namespace, readable_space_roles};
use super::super::stored::{require_stored_id, stored_id};
use super::kinds::takes_rendition;
use super::read::{FilePreview, PreviewError, file_preview, require_preview_browser};
use crate::entity::{render_job, space_agent_file as file, space_agent_file_version as version};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, RESULT_BATCH, RenderJobRepository,
    unique_uuids,
};
use crate::{
    AgentFileError, Allowance, CallContext, CallOperation, CallTarget, Caller, LibraryState,
    OperationHandle, TaskAccessError,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewVersion {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub task_id: Uuid,
    pub file_id: Uuid,
    pub version_id: Uuid,
    pub takes_rendition: bool,
    pub preview: Option<FilePreview>,
}

/// Reads live preview versions and optional preview states for a browser session in its namespace.
pub async fn read_preview_versions(
    state: &LibraryState,
    caller: &Caller,
    (namespace, operation): (&str, &'static str),
    version_ids: &[&str],
    with_previews: bool,
) -> Result<Vec<Option<PreviewVersion>>, PreviewError> {
    require_preview_browser(state, caller)?;
    let parsed: Vec<_> = version_ids.iter().map(|id| stored_id(id)).collect();
    state
        .run_read(caller, operation, CallTarget::None, async |handle| {
            read_versions(
                handle,
                (state, caller),
                (namespace, operation),
                &parsed,
                with_previews,
            )
            .await
        })
        .await
}

async fn read_versions(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    (namespace, operation): (&str, &'static str),
    parsed: &[Option<Uuid>],
    with_previews: bool,
) -> Result<Vec<Option<PreviewVersion>>, PreviewError> {
    let tx = handle.transaction();
    check_caller_namespace(tx, caller, namespace).await?;
    handle.check_live_tenant(&caller.tenant_id).await?;
    let valid_ids: Vec<_> = parsed.iter().copied().flatten().collect();
    if valid_ids.is_empty() {
        return Ok(vec![None; parsed.len()]);
    }
    let tenant = require_stored_id(&caller.tenant_id)?;
    let versions = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .live_in_tenant(tenant, &valid_ids)
        .await?;
    if versions.is_empty() {
        return Ok(vec![None; parsed.len()]);
    }
    let file_ids: Vec<_> = versions.iter().map(|row| row.file_id).collect();
    let files: HashMap<_, _> = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_tenant(tenant, &file_ids)
        .await?
        .into_iter()
        .filter(|file| file.file_name.is_some())
        .map(|file| (file.id, file))
        .collect();
    let space_ids = unique_uuids(&files.values().map(|file| file.space_id).collect::<Vec<_>>());
    let allowed_spaces =
        allowed_readable_spaces((tx, state), caller, operation, &space_ids).await?;
    let candidates: Vec<_> = versions
        .into_iter()
        .filter(|row| {
            row.tombstone.is_none()
                && files
                    .get(&row.file_id)
                    .is_some_and(|file| allowed_spaces.contains(&file.space_id))
        })
        .collect();
    let surviving = unerased_versions(tx, candidates).await?;
    build_results(
        (tx, state),
        tenant,
        &files,
        surviving,
        (parsed, with_previews),
    )
    .await
}

async fn allowed_readable_spaces(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    operation: &'static str,
    space_ids: &[Uuid],
) -> Result<HashSet<Uuid>, PreviewError> {
    if space_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let roles = readable_space_roles(tx, caller, space_ids)
        .await
        .map_err(|error| AgentFileError::from(TaskAccessError::from(error)))?;
    let readable: Vec<_> = roles
        .into_iter()
        .filter(|(_, role)| READ_ROLES.contains(role))
        .map(|(space_id, _)| (space_id, space_id.to_string()))
        .collect();
    let mut allowed = HashSet::new();
    for chunk in readable.chunks(RESULT_BATCH) {
        let calls: Vec<_> = chunk
            .iter()
            .map(|(_, space)| {
                CallContext::builder()
                    .caller(caller)
                    .operation(CallOperation::Read(operation))
                    .target(CallTarget::Space(space))
                    .build()
            })
            .collect();
        let decisions = state.allow_caller_policy_batch(tx, &calls).await?;
        for ((space_id, _), decision) in chunk.iter().zip(decisions) {
            if matches!(decision, Allowance::Allowed) {
                allowed.insert(*space_id);
            }
        }
    }
    Ok(allowed)
}

async fn unerased_versions(
    tx: &DatabaseTransaction,
    versions: Vec<version::Model>,
) -> Result<Vec<version::Model>, PreviewError> {
    if versions.is_empty() {
        return Ok(Vec::new());
    }
    let scopes: Vec<_> = versions.iter().flat_map(version_scopes).collect();
    let erased: HashSet<Scope> = covering_tombstones(tx, &scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .map(|tombstone| tombstone.scope)
        .collect();
    Ok(versions
        .into_iter()
        .filter(|row| {
            !version_scopes(row)
                .into_iter()
                .any(|scope| erased.contains(&scope))
        })
        .collect())
}

async fn build_results(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    tenant: Uuid,
    files: &HashMap<Uuid, file::Model>,
    surviving: Vec<version::Model>,
    (parsed, with_previews): (&[Option<Uuid>], bool),
) -> Result<Vec<Option<PreviewVersion>>, PreviewError> {
    let mut jobs_by_version = if with_previews && !surviving.is_empty() {
        let ids: Vec<_> = surviving.iter().map(|row| row.id).collect();
        load_jobs(tx, tenant, &ids).await?
    } else {
        HashMap::new()
    };
    let renderer = &state.settings().preview_kinds;
    let mut by_id = HashMap::with_capacity(surviving.len());
    for row in surviving {
        let Some(name) = files
            .get(&row.file_id)
            .and_then(|file| file.file_name.as_deref())
        else {
            continue;
        };
        let preview = if with_previews {
            let size = row
                .size
                .and_then(|size| u64::try_from(size).ok())
                .ok_or_else(|| anyhow::Error::from(StorageError::Corrupt))?;
            let jobs = jobs_by_version.remove(&row.id).unwrap_or_default();
            Some(file_preview(row.id, name, size, renderer, &jobs)?)
        } else {
            None
        };
        by_id.insert(
            row.id,
            PreviewVersion {
                tenant_id: row.tenant_id,
                space_id: row.space_id,
                task_id: row.task_id,
                file_id: row.file_id,
                version_id: row.id,
                takes_rendition: takes_rendition(name, renderer),
                preview,
            },
        );
    }
    Ok(parsed
        .iter()
        .map(|id| id.and_then(|id| by_id.get(&id).cloned()))
        .collect())
}

async fn load_jobs(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<render_job::Model>>, PreviewError> {
    let rows = RenderJobRepository::builder()
        .connection(tx)
        .build()
        .for_versions(tenant, ids)
        .await?;
    let mut grouped: HashMap<Uuid, Vec<render_job::Model>> = HashMap::new();
    for row in rows {
        grouped.entry(row.version_id).or_default().push(row);
    }
    Ok(grouped)
}
