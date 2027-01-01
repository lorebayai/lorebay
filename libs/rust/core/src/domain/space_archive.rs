use chrono::DateTime;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_messages::message;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_departure::SpaceDeparture;
use super::change_reading::{ChangeReading, ReadingLine};
use super::confirmation::{
    ArchiveFacts, Confirmation, ConfirmationFacts, ConfirmationOperation, ConfirmationTarget,
};
use super::control_operations::{
    ControlOperation, ControlRequest, NoArguments, ResolveAsk, ResolvedAsk, Verdict,
    lock_request_and_space, parse, row_space,
};
use super::person_request_input::PersonRequestError;
use super::request_routing::lock_control_caller;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_space, check_space_membership,
};
use super::spaces::{Space, SpaceError, build_space, person_for};
use super::stored::{require_stored_id, stored_time};
use crate::messages;
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{MemberRepository, SpaceRepository};
use crate::{
    CallTarget, Caller, LibraryState, PersonRequestEntry, RemovalConfirmation, TenantKind,
    TextSanitizer, Write, WriteOperation, lock_tenant_for_space_state,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArchivedAgent {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FrozenGoal {
    pub goal_id: String,
    pub key: String,
    pub title: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArchivePreview {
    pub agents_disconnected: u64,
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
    pub goals_frozen: u64,
    pub agents: Vec<ArchivedAgent>,
    pub goals: Vec<FrozenGoal>,
    #[builder(default = String::new())]
    pub confirmation: String,
}

/// Previews an archive or ends the space's agents, work, and open requests in one write.
pub async fn archive_space(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
    confirmation: RemovalConfirmation,
) -> Result<Space, SpaceError> {
    state
        .run_retrying_write(async |write| {
            archive_space_in(write, caller, target, confirmation.clone()).await
        })
        .await
}

pub async fn archive_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
    confirmation: RemovalConfirmation,
) -> Result<Space, SpaceError> {
    let authorized = lock_space_state(write, caller, target, WriteOperation::ArchiveSpace).await?;
    let id = authorized.space.id;
    if authorized.space.state == "archived" {
        write.finish_without_record();
        return read_result(write, caller, authorized).await;
    }
    let reason_limit = write.state().settings().core.texts.reason;
    let mut plan = SpaceDeparture::read(write.transaction(), id, reason_limit)
        .await
        .map_err(anyhow::Error::from)?;
    let authorized = match confirmation {
        RemovalConfirmation::Preview => {
            let preview = archive_preview(write, caller, &plan, id).await?;
            return Err(SpaceError::ArchiveConfirm(preview));
        }
        RemovalConfirmation::Confirmed(token) => {
            plan.lock(write.transaction(), reason_limit).await?;
            let preview = archive_preview(write, caller, &plan, id).await?;
            let expected = archive_confirmation(id, &preview)?;
            if !Confirmation::verify(&token, &expected) {
                return Err(SpaceError::PreviewChanged(Box::new(preview)));
            }
            archive_locked_with_plan(write, caller, authorized, plan).await?
        }
        RemovalConfirmation::Approved => archive_locked(write, caller, authorized, plan).await?,
    };
    read_result(write, caller, authorized).await
}

async fn archive_preview(
    write: &Write<'_>,
    caller: &Caller,
    plan: &SpaceDeparture,
    space: Uuid,
) -> anyhow::Result<ArchivePreview> {
    let mut preview = plan.preview(write, caller, space).await?;
    preview.confirmation = archive_confirmation(space, &preview)?.encode()?;
    Ok(preview)
}

fn archive_confirmation(space: Uuid, preview: &ArchivePreview) -> anyhow::Result<Confirmation> {
    Ok(Confirmation {
        operation: ConfirmationOperation::ArchiveSpace,
        target: ConfirmationTarget::Space(space),
        facts: ConfirmationFacts::Archive(ArchiveFacts::capture(preview)?),
    })
}

/// Restores writes with a fresh join code while preserving ended work and memberships.
pub async fn restore_space(
    state: &LibraryState,
    caller: &Caller,
    target: &str,
) -> Result<Space, SpaceError> {
    state
        .run_retrying_write(async |write| restore_space_in(write, caller, target).await)
        .await
}

pub async fn restore_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
) -> Result<Space, SpaceError> {
    let mut authorized =
        lock_space_state(write, caller, target, WriteOperation::RestoreSpace).await?;
    if authorized.space.state == "active" {
        write.finish_without_record();
        return read_result(write, caller, authorized).await;
    }
    let id = authorized.space.id;
    write.allow_space_restore(caller, &id.to_string()).await??;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .clear_archive_cause(id)
        .await?;
    let mut model = authorized.space.into_active_model();
    model.state = Set("active".into());
    model.archived_by = Set(None);
    model.archived_at = Set(None);
    model.join_code = Set(Uuid::now_v7().simple().to_string());
    model.updated_at = Set(stored_time(write.now_millis()?)?);
    authorized.space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    write.record(
        WriteOperation::RestoreSpace,
        &caller.tenant_id,
        vec![object_refs("space", id, Some(id))],
    );
    read_result(write, caller, authorized).await
}

/// Refuses an agent's archive ask where its person isn't an Owner by their own role, naming who may.
pub async fn check_archive_asker(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<(), SpaceError> {
    state
        .run_read(
            caller,
            WriteOperation::AskApproval,
            CallTarget::Space(space),
            async |handle| {
                refuse_other_than_owner(OperationAccess::Read(handle), caller, space)
                    .await
                    .map_err(SpaceError::from)
            },
        )
        .await
}

/// The catalog's `archive_space`, which an agent asks for and an Owner's approval makes.
pub(super) struct ArchiveControl;

impl ControlOperation for ArchiveControl {
    fn name(&self) -> &'static str {
        "archive_space"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::ArchiveSpace
    }

    fn asks(
        &self,
        space: &str,
        _target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> String {
        format!("archiving {space}")
    }

    fn refuse_asker<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        space: &'a str,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            refuse_other_than_owner(write.access(), caller, space).await?;
            Ok(())
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        resolve_archive(write, ask).boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        lock_archive(write, caller, observed).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            let space = space.ok_or(PersonRequestError::NotFound)?;
            let found =
                check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
            if found.role != SpaceRole::Owner {
                return Err(owner_required(found.space.name).into());
            }
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        // Archiving withdraws the space's open requests, so none is left to ask for it twice.
        ready(Ok(Verdict::Ready(None))).boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        approve_archive(write, approver, row).boxed()
    }

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let (space, kind) = (row_space(row)?, approver.tenant_kind);
            let lines = archive_lines(write, approver, space, kind, Some(row.id)).await?;
            let action = message!(messages, "request-archive-prompt").english();
            Ok(Some(
                ChangeReading::builder().action(action).lines(lines).build(),
            ))
        }
        .boxed()
    }
}

fn owner_required(space: String) -> SpaceAccessError {
    SpaceAccessError::MemberRoleRequired {
        role: SpaceRole::Owner,
        space,
    }
}

async fn refuse_other_than_owner(
    access: OperationAccess<'_>,
    caller: &Caller,
    space: &str,
) -> Result<(), SpaceAccessError> {
    // Opens nothing: a hold is judged later, by what the ask carries.
    let found = check_space_membership(access, caller, space, READ_ROLES, false).await?;
    let person = MemberRepository::builder()
        .connection(access.handle().transaction())
        .build()
        .by_space_and_account(&found.space.id.to_string(), caller.person_id())
        .await?;
    // An Owner capped below their own role keeps the general refusal, as an archived space does.
    if found.space.state != "archived" && person.is_some_and(|row| row.own_role != "owner") {
        return Err(owner_required(found.space.name));
    }
    Ok(())
}

/// Takes no departure rows: under the exclusive tenant lock the one pass after deciding is enough.
async fn lock_archive(
    write: &Write<'_>,
    caller: &Caller,
    observed: &ControlRequest,
) -> Result<(), PersonRequestError> {
    lock_control_caller(write, caller).await?;
    lock_request_and_space(write, row_space(observed)?, observed.id).await?;
    Ok(())
}

async fn resolve_archive(
    write: &Write<'_>,
    ask: ResolveAsk<'_>,
) -> Result<ResolvedAsk, PersonRequestError> {
    let space = ask.space()?;
    let NoArguments {} = parse(ask.arguments)?;
    let lines = archive_lines(write, ask.approver, space, ask.tenant_kind, None).await?;
    // Named by its target alone, so no stored or shown wording goes stale when the space is renamed.
    let prompt = message!(messages, "request-archive-prompt");
    Ok(ResolvedAsk::builder()
        .prompt(prompt.english())
        .values(lines.into_iter().map(|line| line.value).collect::<Vec<_>>())
        .subject(None)
        .arguments(json!({}))
        .removed(TextSanitizer::new())
        .build())
}

/// What archiving would end now, then what it means for the space and who hears of it.
async fn archive_lines(
    write: &Write<'_>,
    caller: &Caller,
    space: Uuid,
    tenant_kind: TenantKind,
    approval: Option<Uuid>,
) -> Result<Vec<ReadingLine>, PersonRequestError> {
    let mut departure = SpaceDeparture::read(
        write.transaction(),
        space,
        write.state().settings().core.texts.reason,
    )
    .await
    .map_err(anyhow::Error::from)?;
    if let Some(approval) = approval {
        departure.leave_out(approval);
    }
    let preview = departure.preview(write, caller, space).await?;
    let mut lines = [
        (
            message!(messages, "request-archive-label-agents"),
            preview.agents_disconnected,
        ),
        (
            message!(messages, "request-archive-label-tasks"),
            preview.tasks_canceled,
        ),
        (
            message!(messages, "request-archive-label-planned"),
            preview.planned_tasks_returned,
        ),
        (
            message!(messages, "request-archive-label-requests"),
            preview.requests_withdrawn,
        ),
        (
            message!(messages, "request-archive-label-goals"),
            preview.goals_frozen,
        ),
    ]
    .into_iter()
    .map(|(label, count)| ReadingLine::counted(label.english(), count.to_string(), [("", count)]))
    .collect::<Vec<_>>();
    push_archive_named_lines(&preview, &mut lines);
    lines.push(ReadingLine::stated(
        message!(messages, "request-archive-label-effect").english(),
        message!(messages, "request-archive-effect").english(),
    ));
    if tenant_kind == TenantKind::Org {
        lines.push(ReadingLine::stated(
            message!(messages, "request-archive-label-told").english(),
            message!(messages, "request-archive-told").english(),
        ));
    }
    Ok(lines)
}

fn push_archive_named_lines(preview: &ArchivePreview, lines: &mut Vec<ReadingLine>) {
    if !preview.agents.is_empty() {
        let names = preview
            .agents
            .iter()
            .map(|agent| agent.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let claims = preview.agents.iter().map(|agent| (agent.id.clone(), 1));
        lines.push(ReadingLine::counted(
            message!(messages, "request-archive-label-named-agents").english(),
            names,
            claims,
        ));
    }
    if !preview.goals.is_empty() {
        let items = preview
            .goals
            .iter()
            .map(|goal| format!("{} {}", goal.key, goal.title))
            .collect::<Vec<_>>()
            .join(", ");
        let claims = preview.goals.iter().map(|goal| (goal.goal_id.clone(), 1));
        lines.push(ReadingLine::counted(
            message!(messages, "request-archive-label-named-goals").english(),
            items,
            claims,
        ));
    }
}

async fn approve_archive(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let space = row_space(row)?;
    let authorized = check_space(
        write.access(),
        approver,
        &space.to_string(),
        &[SpaceRole::Owner],
    )
    .await?;
    let plan = SpaceDeparture::read(
        write.transaction(),
        space,
        write.state().settings().core.texts.reason,
    )
    .await
    .map_err(anyhow::Error::from)?;
    archive_locked(write, approver, authorized, plan).await?;
    Ok(())
}

/// Ends what the space holds and marks it archived, under the tenant's space-state lock.
async fn archive_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    authorized: AuthorizedSpace,
    mut plan: SpaceDeparture,
) -> Result<AuthorizedSpace, SpaceError> {
    plan.lock(
        write.transaction(),
        write.state().settings().core.texts.reason,
    )
    .await?;
    archive_locked_with_plan(write, caller, authorized, plan).await
}

async fn archive_locked_with_plan(
    write: &mut Write<'_>,
    caller: &Caller,
    mut authorized: AuthorizedSpace,
    plan: SpaceDeparture,
) -> Result<AuthorizedSpace, SpaceError> {
    let id = authorized.space.id;
    let now = write.now_millis()?;
    let at = DateTime::from_timestamp_millis(now)
        .ok_or_else(|| anyhow::anyhow!("Invalid archive time"))?;
    let effects = plan.end(write, caller, at, &authorized.space.name).await?;
    let mut model = authorized.space.into_active_model();
    model.state = Set("archived".into());
    model.archived_by = Set(Some(require_stored_id(caller.person_id())?));
    model.archived_at = Set(Some(stored_time(now)?));
    model.updated_at = Set(stored_time(now)?);
    authorized.space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    write.record(
        WriteOperation::ArchiveSpace,
        &caller.tenant_id,
        vec![object_refs("space", id, Some(id))],
    );
    write.record_departure(&effects)?;
    Ok(authorized)
}

async fn lock_space_state(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &str,
    operation: WriteOperation,
) -> Result<AuthorizedSpace, SpaceError> {
    write
        .begin_operation(caller, operation, CallTarget::Space(target))
        .await??;
    caller.person()?;
    lock_tenant_for_space_state(write.transaction(), &caller.tenant_id).await?;
    Ok(check_space(write.access(), caller, target, &[SpaceRole::Owner]).await?)
}

async fn read_result(
    write: &Write<'_>,
    caller: &Caller,
    space: AuthorizedSpace,
) -> Result<Space, SpaceError> {
    let person = person_for(write.handle(), caller).await?;
    build_space(
        write.transaction(),
        write.state().settings(),
        &caller.tenant_id,
        space,
        person,
    )
    .await
}
