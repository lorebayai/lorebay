use std::collections::{HashMap, HashSet};

use lorebay_storage::{Scope, covering_tombstones};
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::agent_file_stores::version_scopes;
use super::super::agent_files::version_record_id;
use super::super::space_access::{READ_ROLES, check_caller_namespace, readable_space_roles};
use super::super::stored::{require_stored_id, stored_id};
use super::kinds::{takes_frame, takes_media, takes_rendition};
use super::read::{FilePreview, PreviewError, file_preview, require_preview_browser, stored_size};
use crate::entity::space_agent_file_version as version;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, RESULT_BATCH, RenderJobRepository,
    published_attachment_condition, readable_attachment_condition, unique_uuids,
};
use crate::{
    AgentFileError, Allowance, CallContext, CallOperation, CallTarget, Caller, LibraryState,
    OperationHandle, SpaceRole, TaskAccessError,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewVersion {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub record_id: Uuid,
    pub file_id: Uuid,
    pub version_id: Uuid,
    pub takes_frame: bool,
    pub takes_media: bool,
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
    let surviving = readable_versions((tx, state), caller, operation, (tenant, &valid_ids)).await?;
    build_results((tx, state), tenant, surviving, (parsed, with_previews)).await
}

/// The asked versions that are live and that the caller may read, each with its file's name.
pub(in crate::domain) async fn readable_versions(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    operation: &'static str,
    (tenant, ids): (Uuid, &[Uuid]),
) -> Result<Vec<(version::Model, String)>, PreviewError> {
    let versions = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .live_in_tenant(tenant, ids)
        .await?;
    if versions.is_empty() {
        return Ok(Vec::new());
    }
    let file_ids: Vec<_> = versions.iter().map(|row| row.file_id).collect();
    let space_ids = unique_uuids(&versions.iter().map(|row| row.space_id).collect::<Vec<_>>());
    let allowed_spaces =
        allowed_readable_spaces((tx, state), caller, operation, &space_ids).await?;
    let access = if caller.is_agent() {
        published_attachment_condition()
    } else {
        let leads = allowed_spaces
            .iter()
            .filter_map(|(id, role)| {
                matches!(role, SpaceRole::Admin | SpaceRole::Owner).then_some(*id)
            })
            .collect::<Vec<_>>();
        let contributors = allowed_spaces
            .iter()
            .filter_map(|(id, role)| (*role == SpaceRole::Contributor).then_some(*id))
            .collect::<Vec<_>>();
        readable_attachment_condition(
            require_stored_id(caller.person_id())?,
            (&leads, &contributors),
        )
    };
    let files: HashMap<_, _> = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_tenant_with(tenant, &file_ids, access)
        .await?
        .into_iter()
        .filter(|file| allowed_spaces.contains_key(&file.space_id))
        .filter_map(|file| file.file_name.map(|name| (file.id, name)))
        .collect();
    let candidates: Vec<_> = versions
        .into_iter()
        .filter(|row| row.tombstone_code.is_none() && files.contains_key(&row.file_id))
        .collect();
    let surviving = unerased_versions(tx, candidates).await?;
    Ok(surviving
        .into_iter()
        .filter_map(|row| files.get(&row.file_id).map(|name| (row, name.clone())))
        .collect())
}

async fn allowed_readable_spaces(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    operation: &'static str,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, SpaceRole>, PreviewError> {
    let mut readable = Vec::new();
    for chunk in space_ids.chunks(RESULT_BATCH) {
        let roles = readable_space_roles(tx, caller, chunk)
            .await
            .map_err(|error| AgentFileError::from(TaskAccessError::from(error)))?;
        readable.extend(
            roles
                .into_iter()
                .filter(|(_, role)| READ_ROLES.contains(role))
                .map(|(space_id, role)| (space_id, role, space_id.to_string())),
        );
    }
    let mut allowed = HashMap::new();
    for chunk in readable.chunks(RESULT_BATCH) {
        let calls: Vec<_> = chunk
            .iter()
            .map(|(_, _, space)| {
                CallContext::builder()
                    .caller(caller)
                    .operation(CallOperation::Read(operation))
                    .target(CallTarget::Space(space))
                    .build()
            })
            .collect();
        let decisions = state.allow_caller_policy_batch(tx, &calls).await?;
        for ((space_id, role, _), decision) in chunk.iter().zip(decisions) {
            if matches!(decision, Allowance::Allowed) {
                allowed.insert(*space_id, *role);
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
    surviving: Vec<(version::Model, String)>,
    (parsed, with_previews): (&[Option<Uuid>], bool),
) -> Result<Vec<Option<PreviewVersion>>, PreviewError> {
    let mut jobs_by_version: HashMap<Uuid, Vec<_>> = HashMap::new();
    if with_previews && !surviving.is_empty() {
        let ids: Vec<_> = surviving.iter().map(|(row, _)| row.id).collect();
        for row in RenderJobRepository::builder()
            .connection(tx)
            .build()
            .for_versions(tenant, &ids)
            .await?
        {
            jobs_by_version.entry(row.version_id).or_default().push(row);
        }
    }
    let renderer = &state.settings().preview_kinds;
    let mut by_id = HashMap::with_capacity(surviving.len());
    for (row, name) in surviving {
        let preview = if with_previews {
            let size = stored_size(&row)?;
            let jobs = jobs_by_version.remove(&row.id).unwrap_or_default();
            Some(file_preview(&row, &name, size, state.settings(), &jobs)?)
        } else {
            None
        };
        by_id.insert(
            row.id,
            PreviewVersion {
                tenant_id: row.tenant_id,
                space_id: row.space_id,
                record_id: version_record_id(&row)?,
                file_id: row.file_id,
                version_id: row.id,
                takes_frame: takes_frame(&name, renderer),
                takes_media: takes_media(&name, renderer),
                takes_rendition: takes_rendition(&name, renderer),
                preview,
            },
        );
    }
    Ok(parsed
        .iter()
        .map(|id| id.and_then(|id| by_id.get(&id).cloned()))
        .collect())
}
