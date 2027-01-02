use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, FixedOffset};
use lorebay_database::is_database_timeout;
use lorebay_http::ApiTime;
use sea_orm::{ActiveModelTrait, DbErr, IntoActiveModel, Set, SqlErr};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::file_deletion::{delete_versions_locked, deletion_reason};
use super::space_access::{READ_ROLES, check_space};
use super::stored::require_stored_id;
use crate::entity::{
    space_agent_file as file, trim_plan as plan, trim_plan_version as candidate, trim_run as run,
};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, MemberRepository, PinLockRepository,
    TrimPlanRepository, TrimPlanVersionRepository, TrimRunRepository, lock_comments,
};
use crate::{
    AgentFileError, CallTarget, Caller, CallerError, LibraryState, OperationAccess,
    SpaceAccessError, SpaceEntry, SpaceRole, TRIM_SURFACE, TenantError, TenantKind, Write,
    WriteOperation, lock_tenant_for_write, open_space,
};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TrimPlan {
    #[schema(value_type = String)]
    pub plan: Uuid,
    #[schema(value_type = String)]
    pub space_id: Uuid,
    pub versions: i64,
    pub bytes: i64,
    pub newest: i64,
    pub protected: i64,
    pub more: bool,
    pub expires_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TrimRun {
    #[schema(value_type = String)]
    pub id: Uuid,
    #[schema(value_type = String)]
    pub space_id: Uuid,
    pub plan: TrimPlan,
    pub state: String,
    pub stop_code: Option<String>,
    pub versions_deleted: i64,
    pub bytes_deleted: i64,
    pub versions_kept: i64,
    pub started_at: ApiTime,
    pub ended_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TrimStatus {
    #[schema(value_type = String)]
    pub space_id: Uuid,
    pub run: Option<TrimRun>,
}

/// A confirmed plan and a per-attempt batch bounded by the server's trim setting.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileTrimStart {
    pub plan: Uuid,
    pub reason: String,
    pub batch: u64,
}

/// The counted versions an approval keeps until its lead decides.
#[derive(Clone, Debug, Serialize, serde::Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TrimCandidates {
    pub ids: Vec<Uuid>,
    pub bytes: i64,
    #[serde(default)]
    pub newest: i64,
    #[serde(default)]
    pub protected: i64,
    pub more: bool,
}

/// An expiring worker claim; subsequent steps must still own it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TrimClaim {
    pub id: Uuid,
    pub claim: Uuid,
    batch: u64,
}

/// Counts a lead's superseded, unheld versions without deleting their contents.
pub async fn plan_file_trim(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    _reason: &str,
) -> Result<TrimPlan, AgentFileError> {
    let (caller, space_id, name) = authorize(write, caller, space, false).await?;
    let repo = TrimPlanRepository::builder()
        .connection(write.transaction())
        .build();
    let old = repo
        .lock_unstarted(space_id, require_stored_id(&caller.person_id)?)
        .await?;
    refuse_running(write, space_id, &name).await?;
    if let Some(old) = old {
        let id = old.id;
        let mut old = old.into_active_model();
        old.state = Set("replaced".into());
        repo.update(old).await?;
        TrimPlanVersionRepository::builder()
            .connection(write.transaction())
            .build()
            .delete(id)
            .await?;
    }
    let tenant = require_stored_id(&caller.tenant_id)?;
    let counted = count_candidates(write, tenant, space_id).await?;
    let row = insert_plan(write, &caller, space_id, counted, "unstarted").await?;
    write.finish_without_record();
    Ok(plan_response(row))
}

/// Reads a space's running trim, or the most recent finished or stopped run.
pub async fn read_file_trim(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<TrimStatus, AgentFileError> {
    if !state.settings().released.contains(TRIM_SURFACE) {
        return Err(AgentFileError::TrimUnsupported);
    }
    state
        .run_read(
            caller,
            "read_file_trim",
            CallTarget::Space(space),
            async |handle| {
                caller.person()?;
                let access =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let space = access.space;
                if let Some(token) = &caller.token {
                    return Err(CallerError::Refused(token.control()).into());
                }
                if !matches!(access.role, SpaceRole::Owner | SpaceRole::Admin) {
                    return Err(AgentFileError::TrimRoleRequired { space: space.name });
                }
                if space.state == "archived" && access.role != SpaceRole::Owner {
                    return Err(SpaceAccessError::Archived { space: space.name }.into());
                }
                let connection = handle.transaction();
                let runs = TrimRunRepository { connection };
                let plans = TrimPlanRepository { connection };
                let run = match runs.latest_for_space(space.tenant_id, space.id).await? {
                    Some(run) => {
                        let plan = plans
                            .by_id(space.tenant_id, run.plan_id)
                            .await?
                            .ok_or(AgentFileError::NotFound)?;
                        Some(run_response(run, plan))
                    }
                    None => None,
                };
                Ok(TrimStatus {
                    space_id: space.id,
                    run,
                })
            },
        )
        .await
}

/// Starts exactly the counted IDs, or reads the caller's existing run on a repeated start.
pub async fn start_file_trim(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: FileTrimStart,
) -> Result<TrimRun, AgentFileError> {
    let (caller, space_id, name) = authorize(write, caller, space, true).await?;
    let reason = trim_reason(write, input.reason)?;
    let plans = TrimPlanRepository::builder()
        .connection(write.transaction())
        .build();
    let plan = plans
        .lock(input.plan)
        .await?
        .filter(|row| {
            row.space_id == space_id
                && row.tenant_id.to_string() == caller.tenant_id
                && row.lead_person_id.to_string() == caller.person_id
        })
        .ok_or(AgentFileError::NotFound)?;
    let runs = TrimRunRepository::builder()
        .connection(write.transaction())
        .build();
    if plan.state == "started" {
        let run = runs
            .by_plan(plan.id)
            .await?
            .ok_or(AgentFileError::NotFound)?;
        write.finish_without_record();
        return Ok(run_response(run, plan));
    }
    if plan.state == "replaced" || plan.expires_at <= write.clock_time() {
        return Err(AgentFileError::TrimPlanExpired);
    }
    refuse_running(write, space_id, &name).await?;
    let run = insert_run(write, &caller, &plan, reason, (None, None)).await?;
    let batch = input
        .batch
        .clamp(1, write.state().settings().core.files.trim.batch);
    let run = step_versions(write, &caller, (run, &plan), batch).await?;
    if write.record_count() == 0 {
        write.finish_without_record();
    }
    Ok(run_response(run, plan))
}

/// Claims one run without keeping locks while a worker is between steps.
pub async fn claim_file_trim(state: &LibraryState) -> Result<Option<TrimClaim>, AgentFileError> {
    state
        .run_write(async |write| {
            write.begin_server_operation_as(WriteOperation::DeleteFile)?;
            let now: DateTime<FixedOffset> = write.clock_time().into();
            let until = claim_until(write);
            let repo = TrimRunRepository::builder()
                .connection(write.transaction())
                .build();
            let mut result = None;
            if write.state().settings().released.contains(TRIM_SURFACE)
                && let Some(run) = repo.available(now).await?
            {
                let claim = Uuid::now_v7();
                if repo.claim(run.id, claim, (now, until)).await? {
                    result = Some(TrimClaim {
                        id: run.id,
                        claim,
                        batch: write.state().settings().core.files.trim.batch,
                    });
                }
            }
            write.finish_without_record();
            Ok(result)
        })
        .await
}

/// Advances a claimed run with the lead's current authority; refusals stop it before any deletion.
pub async fn step_file_trim(
    state: &LibraryState,
    claim: &mut TrimClaim,
) -> Result<bool, AgentFileError> {
    let batch = claim.batch;
    match state
        .run_write(async |write| step_claim(write, claim, batch).await)
        .await
    {
        Err(error) if batch > 1 && is_database_timeout(&error) => {
            claim.batch /= 2;
            Ok(true)
        }
        result => result,
    }
}

pub(super) fn require_trim(write: &Write<'_>) -> Result<(), AgentFileError> {
    if write.state().settings().released.contains(TRIM_SURFACE) {
        Ok(())
    } else {
        Err(AgentFileError::TrimUnsupported)
    }
}

pub(super) fn trim_reason(write: &Write<'_>, reason: String) -> Result<String, AgentFileError> {
    deletion_reason(reason, write.state().settings().core.texts.reason).map_err(|error| match error
    {
        AgentFileError::InvalidReason(None) => AgentFileError::TrimReasonRequired,
        error => error,
    })
}

pub(super) async fn refuse_running(
    write: &Write<'_>,
    space: Uuid,
    name: &str,
) -> Result<(), AgentFileError> {
    if TrimRunRepository::builder()
        .connection(write.transaction())
        .build()
        .running(space)
        .await?
    {
        return Err(AgentFileError::TrimRunning {
            space: name.to_owned(),
        });
    }
    Ok(())
}

pub(super) async fn count_candidates(
    write: &Write<'_>,
    tenant: Uuid,
    space: Uuid,
) -> Result<TrimCandidates, AgentFileError> {
    let settings = write.state().settings().core.files.trim;
    let repo = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build();
    let (newest, protected) = repo.trim_stay_counts(tenant, space).await?;
    let mut counted = TrimCandidates {
        ids: Vec::new(),
        bytes: 0,
        newest,
        protected,
        more: false,
    };
    let mut after = None;
    loop {
        let page = repo.trim_candidates(space, after, settings.page).await?;
        if page.is_empty() {
            break;
        }
        for row in page {
            if counted.ids.len() == settings.candidates {
                counted.more = true;
                return Ok(counted);
            }
            counted.ids.push(row.0);
            counted.bytes += row.1;
            after = Some(row.0);
        }
    }
    Ok(counted)
}

pub(super) async fn insert_plan(
    write: &Write<'_>,
    caller: &Caller,
    space: Uuid,
    counted: TrimCandidates,
    state: &str,
) -> Result<plan::Model, AgentFileError> {
    let now = write.clock_time();
    let expires = now + write.state().settings().core.files.trim.plan_lasts;
    let plan = TrimPlanRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(plan::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(require_stored_id(&caller.tenant_id)?),
            space_id: Set(space),
            lead_person_id: Set(require_stored_id(&caller.person_id)?),
            lead_account_id: Set(require_stored_id(
                caller
                    .account_id
                    .as_deref()
                    .ok_or(AgentFileError::NotFound)?,
            )?),
            state: Set(state.into()),
            count: Set(counted.ids.len() as i64),
            bytes: Set(counted.bytes),
            newest: Set(counted.newest),
            protected: Set(counted.protected),
            more: Set(counted.more),
            created_at: Set(now.into()),
            expires_at: Set(expires.into()),
            discard_at: Set((state == "unstarted").then_some(expires.into())),
        })
        .await
        .map_err(|error| trim_insert_error(write, error))?;
    let rows = counted
        .ids
        .into_iter()
        .enumerate()
        .map(|(position, id)| candidate::ActiveModel {
            tenant_id: Set(plan.tenant_id),
            plan_id: Set(plan.id),
            position: Set(position as i64),
            version_id: Set(id),
        })
        .collect();
    TrimPlanVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(rows)
        .await?;
    Ok(plan)
}

pub(super) async fn insert_run(
    write: &Write<'_>,
    caller: &Caller,
    plan: &plan::Model,
    reason: String,
    approval: (Option<Uuid>, Option<Uuid>),
) -> Result<run::Model, AgentFileError> {
    let mut started = plan.clone().into_active_model();
    started.state = Set("started".into());
    started.discard_at = Set(None);
    TrimPlanRepository::builder()
        .connection(write.transaction())
        .build()
        .update(started)
        .await?;
    TrimRunRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(run::ActiveModel {
            id: Set(Uuid::now_v7()),
            plan_id: Set(plan.id),
            tenant_id: Set(plan.tenant_id),
            space_id: Set(plan.space_id),
            lead_person_id: Set(require_stored_id(&caller.person_id)?),
            lead_account_id: Set(plan.lead_account_id),
            reason: Set(reason),
            request_id: Set(approval.0),
            asked_by: Set(approval.1),
            state: Set("running".into()),
            stop_code: Set(None),
            cursor: Set(0),
            versions_deleted: Set(0),
            bytes_deleted: Set(0),
            versions_kept: Set(0),
            claim_id: Set(None),
            claimed_until: Set(None),
            started_at: Set(write.clock_time().into()),
            ended_at: Set(None),
        })
        .await
        .map_err(|error| trim_insert_error(write, error))
}

async fn authorize(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    pins: bool,
) -> Result<(Caller, Uuid, String), AgentFileError> {
    write
        .begin_operation(caller, WriteOperation::DeleteFile, CallTarget::Space(space))
        .await??;
    require_trim(write)?;
    caller.person()?;
    let caller = write
        .state()
        .refresh_caller(write.transaction(), caller)
        .await
        .map_err(trim_caller_error)?
        .ok_or(AgentFileError::NotFound)?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (observed, _) =
        super::space_access::tenant_space(write.transaction(), &caller, space).await?;
    if pins {
        PinLockRepository(write.transaction())
            .lock(observed.tenant_id, observed.id)
            .await?;
    }
    // Hold the lead's space membership through commit so a concurrent demotion waits or is seen.
    let member = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_person(observed.id, caller.person_id())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    if !matches!(role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(AgentFileError::TrimRoleRequired {
            space: observed.name,
        });
    }
    let space = open_space(write, observed.id, SpaceEntry::Target(role)).await?;
    Ok((caller, space.id, space.name))
}

async fn step_versions(
    write: &mut Write<'_>,
    caller: &Caller,
    (mut run, plan): (run::Model, &plan::Model),
    batch: u64,
) -> Result<run::Model, AgentFileError> {
    let page = TrimPlanVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .page(plan.id, run.cursor, batch)
        .await?;
    let ids: Vec<_> = page.iter().map(|row| row.version_id).collect();
    let rows = lock_candidates(write, &ids).await?;
    let versions = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build();
    let live = versions.trim_live_ids(run.space_id, &ids).await?.len();
    let eligible = versions.trim_eligible(run.space_id, &ids).await?;
    let rows: Vec<_> = eligible
        .into_iter()
        .filter_map(|row| rows.get(&row.file_id).cloned().map(|file| (file, row)))
        .collect();
    let before = write.record_count();
    delete_versions_locked(write, caller, &rows, &run.reason).await?;
    if let (Some(request), Some(agent)) = (run.request_id, run.asked_by) {
        write.add_record_metadata(
            before,
            &BTreeMap::from([
                ("request".into(), json!(request)),
                ("asked_by".into(), json!(agent)),
            ]),
        );
    }
    run.versions_deleted += rows.len() as i64;
    run.bytes_deleted += rows.iter().filter_map(|(_, row)| row.size).sum::<i64>();
    run.versions_kept += live as i64 - rows.len() as i64;
    run.cursor = page.last().map_or(run.cursor, |row| row.position + 1);
    if run.cursor >= plan.count {
        end_run(write, &mut run, None).await?;
    } else if run.claim_id.is_some() {
        run.claimed_until = Some(claim_until(write));
    }
    Ok(TrimRunRepository::builder()
        .connection(write.transaction())
        .build()
        .update(run.into_active_model().reset_all())
        .await?)
}

fn claim_until(write: &Write<'_>) -> DateTime<FixedOffset> {
    let settings = &write.state().settings().core;
    let attempts = settings.files.trim.batch.ilog2() + 1;
    (write.clock_time() + settings.files.trim.claim_lasts + settings.write_time * attempts).into()
}

async fn lock_candidates(
    write: &Write<'_>,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, file::Model>, AgentFileError> {
    let versions = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build();
    let observed = versions.by_ids(ids).await?;
    for task in observed
        .iter()
        .filter_map(|row| row.task_id)
        .collect::<BTreeSet<_>>()
    {
        lock_comments(write.transaction(), observed[0].tenant_id, task).await?;
    }
    let repo = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let file_ids: Vec<_> = observed
        .iter()
        .map(|row| row.file_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let files = repo.lock_by_ids_asc(&file_ids).await?;
    let mut locked_ids: Vec<_> = ids.to_vec();
    // Refreshing current state may update the kept version, so take its lock with the batch.
    locked_ids.extend(
        versions
            .latest_live_for_files(&files)
            .await?
            .into_values()
            .map(|row| row.id),
    );
    versions.lock_ids(locked_ids).await?;
    Ok(files.into_iter().map(|file| (file.id, file)).collect())
}

async fn end_run(
    write: &Write<'_>,
    run: &mut run::Model,
    code: Option<String>,
) -> Result<(), AgentFileError> {
    let now = write.clock_time();
    run.state = if code.is_some() { "stopped" } else { "done" }.into();
    run.stop_code = code;
    run.ended_at = Some(now.into());
    run.claim_id = None;
    run.claimed_until = None;
    if let Some(plan) = TrimPlanRepository::builder()
        .connection(write.transaction())
        .build()
        .lock(run.plan_id)
        .await?
    {
        let mut plan = plan.into_active_model();
        plan.discard_at = Set(Some(
            (now + write.state().settings().core.files.trim.record_kept).into(),
        ));
        TrimPlanRepository::builder()
            .connection(write.transaction())
            .build()
            .update(plan)
            .await?;
    }
    Ok(())
}

fn plan_response(row: plan::Model) -> TrimPlan {
    TrimPlan {
        plan: row.id,
        space_id: row.space_id,
        versions: row.count,
        bytes: row.bytes,
        newest: row.newest,
        protected: row.protected,
        more: row.more,
        expires_at: ApiTime(row.expires_at.to_utc()),
    }
}

fn run_response(row: run::Model, plan: plan::Model) -> TrimRun {
    TrimRun {
        id: row.id,
        space_id: row.space_id,
        plan: plan_response(plan),
        state: row.state,
        stop_code: row.stop_code,
        versions_deleted: row.versions_deleted,
        bytes_deleted: row.bytes_deleted,
        versions_kept: row.versions_kept,
        started_at: ApiTime(row.started_at.to_utc()),
        ended_at: row.ended_at.map(|at| ApiTime(at.to_utc())),
    }
}

async fn step_claim(
    write: &mut Write<'_>,
    claim: &TrimClaim,
    batch: u64,
) -> Result<bool, AgentFileError> {
    let observed = TrimRunRepository::builder()
        .connection(write.transaction())
        .build()
        .by_claim(claim.id, claim.claim)
        .await?;
    let Some(observed) = observed else {
        write.begin_server_operation_as(WriteOperation::DeleteFile)?;
        write.finish_without_record();
        return Ok(false);
    };
    let authorized = step_authority(write, &observed).await;
    let runs = TrimRunRepository::builder()
        .connection(write.transaction())
        .build();
    let Some(mut run) = runs.lock(claim.id).await?.filter(|row| {
        row.state == "running"
            && row.claim_id == Some(claim.claim)
            && row
                .claimed_until
                .is_some_and(|until| until > write.clock_time())
    }) else {
        write.finish_without_record();
        return Ok(false);
    };
    match authorized {
        Ok((caller, _, _)) => {
            let plan = TrimPlanRepository::builder()
                .connection(write.transaction())
                .build()
                .lock(run.plan_id)
                .await?
                .ok_or(AgentFileError::NotFound)?;
            run = step_versions(write, &caller, (run, &plan), batch).await?;
        }
        Err(error) if !error.is_server_fault() => {
            end_run(write, &mut run, Some(error.code().to_owned())).await?;
            run = runs.update(run.into_active_model().reset_all()).await?;
        }
        Err(error) => return Err(error),
    }
    if write.record_count() == 0 {
        write.finish_without_record();
    }
    Ok(run.state == "running")
}

async fn step_authority(
    write: &mut Write<'_>,
    observed: &run::Model,
) -> Result<(Caller, Uuid, String), AgentFileError> {
    let identities = write
        .state()
        .display_accounts()
        .person_identities_in_transaction(
            write.transaction(),
            observed.tenant_id,
            &[observed.lead_person_id],
        )
        .await?;
    let personal = identities
        .get(&observed.lead_person_id)
        .is_some_and(|(_, role)| role.is_none());
    let caller = Caller::builder()
        .person_id(observed.lead_person_id.to_string())
        .account_id(Some(observed.lead_account_id.to_string()))
        .tenant_id(observed.tenant_id.to_string())
        .tenant_kind(if personal {
            TenantKind::Personal
        } else {
            TenantKind::Org
        })
        .org_role(None)
        .agent(None)
        .agent_sign_in_id(None)
        .build();
    let space = observed.space_id.to_string();
    match write
        .state()
        .refresh_caller(write.transaction(), &caller)
        .await
        .map_err(trim_caller_error)
    {
        Ok(Some(caller)) => authorize(write, &caller, &space, true).await,
        Ok(None) => {
            write.begin_server_operation_as(WriteOperation::DeleteFile)?;
            Err(AgentFileError::NotFound)
        }
        Err(error) => {
            write.begin_server_operation_as(WriteOperation::DeleteFile)?;
            Err(error)
        }
    }
}

fn trim_insert_error(write: &Write<'_>, error: DbErr) -> AgentFileError {
    if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) {
        write.mark_stale_plan();
        return SpaceAccessError::StalePlan.into();
    }
    error.into()
}

fn trim_caller_error(error: anyhow::Error) -> AgentFileError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(error) => error.into(),
            Err(error) => error.into(),
        },
    }
}
