use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_members::renew_join_code;
use super::agent_only;
use super::change_reading::{ChangeReading, ReadingLine, change_holds, check_read, closing};
use super::control_agents::RemoveAgent;
use super::control_files::DeleteFile;
use super::control_members::{LeaveSpace, MemberChange};
use super::key::{ItemRef, KeyKind};
use super::person_request_input::PersonRequestError;
use super::person_request_withdraw::PersonRequestTarget;
use super::person_requests::unknown_request;
use super::request_ask::{ApprovalValue, invalid};
use super::request_decide::{approval_metadata, lock_request, lock_request_in_tenant};
use super::request_routing::{caller_error, lock_control_caller};
use super::space_access::{
    READ_ROLES, SpaceAccessError, SpaceRole, WRITE_ROLES, check_space_membership, tenant_space,
};
use super::space_archive::ArchiveControl;
use super::space_layout::require_lead;
use super::spaces::{
    CHANGE_ROLES, SpaceAdders, SpaceChangeArguments, SpaceChanges, SpaceError, SpaceInputError,
    SpaceVisibility, apply_space_changes, lock_space, planned_change,
};
use super::stored::stored_id;
use crate::entity::{space, space_person_request};
use crate::messages;
use crate::repository::{
    MemberRepository, PersonRequestRepository, SpaceRepository, SpaceSlugRepository,
};
use crate::{
    ActorChannel, Allowance, CallContext, CallTarget, Caller, CallerError, LibrarySettings,
    LibraryState, PersonAddVia, PersonRequestEntry, RoleChange, TenantKind, TextSanitizer, Write,
    WriteOperation, WriteSubject, check_changed, space_of_target,
};

/// An operation an agent only asks for, which its person's approval makes.
pub trait ControlOperation: Send + Sync {
    /// The catalog name the ask carries and the request stores.
    fn name(&self) -> &'static str;

    fn operation(&self) -> WriteOperation;

    fn in_space(&self) -> bool {
        true
    }

    /// The record this change acts on, visible only to the request's parties.
    fn target<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _reader: Option<&'a Caller>,
        _request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<PersonRequestEntry>, PersonRequestError>> {
        ready(Ok(None)).boxed()
    }

    /// The words after "asks Sam to approve"; `member` names whom the change is about, if anyone.
    fn asks(&self, place: &str, target: Option<&PersonRequestEntry>, arguments: &Value) -> String;

    /// Refuses an asking agent whose refusal must say more than the roles that ask do.
    fn refuse_asker<'a>(
        &'a self,
        _write: &'a Write<'_>,
        _caller: &'a Caller,
        _space: &'a str,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        ready(Ok(())).boxed()
    }

    /// Turns the references an ask carries into IDs, with the operation's refusals that need no lock.
    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>>;

    /// Takes the approval's locks, from the server's rows to the space row.
    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        lock_in_space(write, caller, observed).boxed()
    }

    /// Judges the role rules that need no one looked up, and gives the target the caller policy hears.
    /// The arguments are as asked or as stored.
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
            require_lead(&found)?;
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }

    /// Judges the role rules about whom the stored arguments name; only after `authorize`.
    fn target_rights<'a>(
        &'a self,
        _write: &'a Write<'_>,
        _approver: &'a Caller,
        _space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        ready(Ok(())).boxed()
    }

    /// Whether the approval needs `before_write` ahead of the decision's write.
    fn needs_before_write(&self, _row: &ControlRequest) -> bool {
        false
    }

    /// Judges `rights` without locks, ahead of `before_write`.
    fn check_rights_read<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _approver: &'a Caller,
        _row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        ready(Ok(())).boxed()
    }

    /// Commits, in its own write, what the change needs first; a repeat must succeed.
    fn before_write<'a>(
        &'a self,
        _state: &'a LibraryState,
        _approver: &'a Caller,
        _row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        ready(Ok(())).boxed()
    }

    /// What approving would do now; none keeps the words stored at the ask. `viewer` is who would
    /// approve, or the person reading a change with no space. Asked only of a change `check` finds
    /// ready, and takes no locks. Approving asks again, and is refused when the change does more
    /// than the approver read.
    fn reading<'a>(
        &'a self,
        _write: &'a Write<'_>,
        _viewer: &'a Caller,
        _row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        ready(Ok(None)).boxed()
    }

    /// Whether anything is left to change; takes no locks.
    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>>;

    /// Checks freshness after rights, a ready verdict and write allowance, before resolution.
    fn require_fresh_sign_in<'a>(
        &'a self,
        _write: &'a Write<'_>,
        _approver: &'a Caller,
        _request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        ready(Ok(())).boxed()
    }

    fn step_up_page_only(&self) -> bool {
        false
    }

    fn needs_fresh_sign_in(&self) -> bool {
        false
    }

    fn step_up_clause(
        &self,
        _target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> Option<String> {
        None
    }

    /// Makes the change in the current write.
    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolveAsk<'a> {
    pub tenant_kind: TenantKind,
    pub space: Option<Uuid>,
    pub space_name: &'a str,
    /// The asking agent, when an ask acts on a space the operation itself names.
    #[builder(default = None)]
    pub asker: Option<&'a Caller>,
    /// The person who would approve, whose own rules judge the references.
    pub approver: &'a Caller,
    pub arguments: Map<String, Value>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolvedAsk {
    /// What the request stores: IDs, the text the change creates and enum values.
    pub arguments: Value,
    pub prompt: String,
    pub values: Vec<ApprovalValue>,
    #[builder(default = false)]
    pub concerns_person: bool,
    pub subject: Option<OwnSubject>,
    /// False when the change's own call would ask the server's limits nothing.
    #[builder(default = true)]
    pub limited: bool,
    pub removed: TextSanitizer,
}

/// The subject the change's own call gives the server's limits.
#[derive(Clone, Debug)]
pub enum OwnSubject {
    Fixed(WriteSubject<'static>),
    Person(String),
    PersonChange { person_id: String, role: RoleChange },
}

impl OwnSubject {
    pub(super) fn subject(&self) -> WriteSubject<'_> {
        match self {
            Self::Fixed(subject) => *subject,
            Self::Person(person) => WriteSubject::Person(person),
            Self::PersonChange { person_id, role } => WriteSubject::PersonChange {
                person_id,
                role: *role,
            },
        }
    }
}

pub enum Verdict {
    /// Nothing is left to change. The words close the request, so they say no change was made.
    AlreadyHolds(crate::StoredReason),
    /// The change can never be made, so approving withdraws the request.
    Gone {
        cause: &'static str,
        words: crate::StoredReason,
    },
    Ready(Option<OwnSubject>),
    /// A refusal the change's own call makes before it asks the server's limits.
    Refused(PersonRequestError),
}

/// What approving a control Approval still has to do.
pub(super) enum Prepared {
    Change(Arc<dyn ControlOperation>, Box<Caller>),
    Nothing,
    Withdraw {
        cause: &'static str,
        words: crate::StoredReason,
    },
}

struct ChangeSpace;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NoArguments {}

struct RotateJoinCode;

impl ControlOperation for ChangeSpace {
    fn name(&self) -> &'static str {
        "change_space"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::ChangeSpace
    }

    fn asks(
        &self,
        space: &str,
        _target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> String {
        format!("changing {space}")
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        resolve_space_change(write, ask).boxed()
    }

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        _approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        settings_reading(write, row).boxed()
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let (space, slug) = current_space(transaction, row_space(row)?).await?;
            let changes = stored_changes(row)?;
            let subject = changes.limit_subject().map(OwnSubject::Fixed);
            Ok(match planned_change(&space, &slug, changes)? {
                Some(_) => Verdict::Ready(subject),
                None => Verdict::AlreadyHolds(change_holds("settings", &space.name, "", "")),
            })
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let space = row_space(row)?.to_string();
            let found =
                check_space_membership(write.access(), approver, &space, CHANGE_ROLES, false)
                    .await?;
            let locked = lock_space(write.transaction(), found).await?;
            apply_space_changes(write, approver, locked, stored_changes(row)?).await?;
            Ok(())
        }
        .boxed()
    }
}

async fn resolve_space_change(
    write: &Write<'_>,
    ask: ResolveAsk<'_>,
) -> Result<ResolvedAsk, PersonRequestError> {
    let mut arguments: SpaceChangeArguments = parse(ask.arguments.clone())?;
    let mut removed = TextSanitizer::new();
    if let Some(name) = &mut arguments.name {
        removed.clean(name, "the new name");
    }
    if let Some(Some(about)) = &mut arguments.about {
        removed.clean(about, "the new About line");
    }
    let changes = SpaceChanges::try_from(arguments.clone()).map_err(SpaceError::from)?;
    changes
        .refuse_in_namespace(ask.tenant_kind)
        .map_err(SpaceError::from)?;
    let space_id = ask.space()?;
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .live_by_id(&space_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let texts = &write.state().settings().core.texts;
    if let Some(name) = &arguments.name {
        check_changed(name, Some(&space.name), texts.name)
            .map_err(|over| SpaceError::from(SpaceInputError::TooManyChars("name", over)))?;
    }
    if let Some(Some(about)) = &arguments.about {
        check_changed(about, space.about.as_deref(), texts.about)
            .map_err(|over| SpaceError::from(SpaceInputError::TooManyChars("about", over)))?;
    }
    Ok(ResolvedAsk::builder()
        .prompt(change_space_prompt(ask.space_name))
        .values(space_preview(&arguments))
        .subject(changes.limit_subject().map(OwnSubject::Fixed))
        .arguments(serde_json::to_value(arguments).map_err(anyhow::Error::from)?)
        .removed(removed)
        .build())
}

impl ControlOperation for RotateJoinCode {
    fn name(&self) -> &'static str {
        "rotate_join_code"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::RotateJoinCode
    }

    fn asks(
        &self,
        space: &str,
        _target: Option<&PersonRequestEntry>,
        _arguments: &Value,
    ) -> String {
        format!("making a new join code for {space}")
    }

    fn resolve<'a>(
        &'a self,
        _write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let NoArguments {} = parse(ask.arguments)?;
            let effect = ApprovalValue::builder()
                .name("Join code")
                .value("A new one. Prompts with the old code stop working; agents already joined keep working.")
                .build();
            Ok(ResolvedAsk::builder()
                .prompt(format!("Make a new join code for {}", ask.space_name))
                .values(vec![effect])
                .subject(None)
                .arguments(json!({}))
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        ready(Ok(Verdict::Ready(None))).boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        _approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            renew_join_code(write, row_space(row)?).await?;
            Ok(())
        }
        .boxed()
    }
}

/// The immutable request data callbacks may use inside the decision transaction.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ControlRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub space_id: Option<Uuid>,
    pub waits_on: Option<Uuid>,
    #[builder(default = None)]
    pub requester_agent_id: Option<Uuid>,
    pub arguments: Option<Value>,
}

impl From<&space_person_request::Model> for ControlRequest {
    fn from(row: &space_person_request::Model) -> Self {
        Self {
            id: row.id,
            tenant_id: row.tenant_id,
            space_id: row.space_id,
            waits_on: row.waits_on,
            requester_agent_id: row.requester_agent_id,
            arguments: row.arguments.clone(),
        }
    }
}

impl ResolveAsk<'_> {
    pub fn space(&self) -> Result<Uuid, PersonRequestError> {
        self.space.ok_or(PersonRequestError::NotFound)
    }
}

/// The Core operations plus the operations supplied by their owning libraries.
#[derive(Clone)]
pub struct ControlOperations(pub Vec<Arc<dyn ControlOperation>>);

impl Default for ControlOperations {
    fn default() -> Self {
        Self(vec![
            Arc::new(ChangeSpace),
            Arc::new(DeleteFile),
            Arc::new(super::control_knowledge::EraseKnowledge),
            Arc::new(RotateJoinCode),
            Arc::new(MemberChange::Add),
            Arc::new(MemberChange::Change),
            Arc::new(MemberChange::Remove),
            Arc::new(LeaveSpace),
            Arc::new(RemoveAgent),
            Arc::new(ArchiveControl),
        ])
    }
}

impl fmt::Debug for ControlOperations {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(|operation| operation.name()))
            .finish()
    }
}

impl ControlOperations {
    pub fn get(&self, name: &str) -> Option<Arc<dyn ControlOperation>> {
        self.0
            .iter()
            .find(|operation| operation.name() == name)
            .cloned()
    }

    pub fn check(&self) -> anyhow::Result<()> {
        let mut names = BTreeSet::new();
        for operation in &self.0 {
            anyhow::ensure!(
                names.insert(operation.name()),
                "Duplicate control operation: {}",
                operation.name()
            );
        }
        Ok(())
    }
}

/// Whether only a person asks for the named operation, so an agent's ask raises nothing.
pub(super) fn is_person_only(name: &str) -> bool {
    matches!(name, "delete_space" | "restore_space")
}

/// The operation an ask names; one only a person makes, or an unknown one, raises nothing.
pub(super) fn asked(
    settings: &LibrarySettings,
    name: &str,
) -> Result<Arc<dyn ControlOperation>, PersonRequestError> {
    if is_person_only(name) {
        return Err(CallerError::PersonRequired.into());
    }
    settings.control_operations.get(name).ok_or_else(|| {
        invalid(
            "operation",
            message!(messages, "core-validation-failed-control-operation"),
        )
    })
}

/// The operation this request's approval makes, if it is a control Approval.
pub(super) fn of(
    settings: &LibrarySettings,
    row: &space_person_request::Model,
) -> Result<Option<Arc<dyn ControlOperation>>, PersonRequestError> {
    row.operation
        .as_deref()
        .map(|name| {
            settings
                .control_operations
                .get(name)
                .ok_or_else(|| anyhow::anyhow!("Unknown control operation: {name}").into())
        })
        .transpose()
}

/// Judges a person's own right to make the change, and gives them as read now.
pub(super) async fn authorize(
    write: &Write<'_>,
    control: &dyn ControlOperation,
    person: &Caller,
    (space, arguments): (Option<Uuid>, &Value),
) -> Result<Caller, PersonRequestError> {
    let current = write
        .state()
        .read_caller(write.transaction(), person)
        .await
        .map_err(caller_error)?
        .ok_or(PersonRequestError::NotFound)?;
    let space = space.map(|id| id.to_string());
    let target = control
        .rights(write, &current, space.as_deref(), arguments)
        .await?;
    let named = space_of_target(write.transaction(), &current, target).await?;
    if control.operation() == WriteOperation::CreateToken {
        match write
            .state()
            .token_creation_allowance(write.transaction(), &current)
            .await?
        {
            Allowance::Allowed | Allowance::Hold(_) => {}
            Allowance::Refused(refusal) => return Err(CallerError::Refused(refusal).into()),
            Allowance::TokenHeld(reason) => {
                return Err(CallerError::TokenHeld {
                    name: current.token.as_ref().map(|token| token.name.clone()),
                    reason,
                }
                .into());
            }
        }
    } else {
        let call = CallContext::builder()
            .caller(&current)
            .operation(control.operation())
            .target(target)
            .space(named.as_ref())
            .person_add(person_add_via(control))
            .build();
        write
            .state()
            .allow_caller_policy(write.transaction(), &call)
            .await??;
    }
    Ok(current)
}

/// An approved add is the caller adding a person, so a Host's policy judges it as one.
pub(super) fn person_add_via(control: &dyn ControlOperation) -> Option<PersonAddVia> {
    (control.operation() == WriteOperation::AddPerson).then_some(PersonAddVia::Caller)
}

/// Locks a control Approval its decider approves in a browser, whatever its status, and gives their role.
pub(super) async fn lock_for_click(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<Option<(space_person_request::Model, Option<SpaceRole>)>, PersonRequestError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Ok(None);
    }
    // Picks the lock path only; everything is judged on the locked row.
    let Some(observed) = observe(write.transaction(), caller, target).await? else {
        return Ok(None);
    };
    let Some(control) = of(write.state().settings(), &observed)?
        .filter(|_| observed.waits_on == stored_id(&caller.person_id))
    else {
        return Ok(None);
    };
    control
        .lock(write, caller, &ControlRequest::from(&observed))
        .await
        .map_err(unknown_request)?;
    let row = lock_request_in_tenant(write, &caller.tenant_id, &observed.id.to_string()).await?;
    let Some(space) = row.space_id else {
        return Ok(Some((row, None)));
    };
    write.check_planned_space(space)?;
    // A closed request still answers an approver whom its change made a Viewer.
    let allowed = if row.status == "pending" {
        WRITE_ROLES
    } else {
        READ_ROLES
    };
    let found = check_space_membership(write.access(), caller, &space.to_string(), allowed, true)
        .await
        .map_err(|error| unknown_request(error.into()))?;
    Ok(Some((row, Some(found.role))))
}

/// Judges an approval's change before its row resolves.
// Boxed where it is built: inline, its future grows the stack every other decision needs.
pub(super) fn prepare_change<'a>(
    write: &'a Write<'_>,
    caller: &'a Caller,
    row: &'a space_person_request::Model,
    read: Option<&'a str>,
) -> BoxFuture<'a, Result<Prepared, PersonRequestError>> {
    async move {
        let Some(control) = of(write.state().settings(), row)? else {
            return Ok(Prepared::Nothing);
        };
        let space = row.space_id;
        let arguments = row.arguments.clone().unwrap_or_default();
        let approver = authorize(write, control.as_ref(), caller, (space, &arguments)).await?;
        let space = space.map(|id| id.to_string());
        control
            .target_rights(write, &approver, space.as_deref(), &arguments)
            .await?;
        let request = ControlRequest::from(row);
        let subject = match control.check(write.transaction(), &request).await? {
            Verdict::Ready(subject) => subject,
            Verdict::Refused(refusal) => return Err(refusal),
            unneeded => {
                let (cause, words) = closing(unneeded)
                    .ok_or_else(|| anyhow::anyhow!("Unneeded change gives no reason"))?;
                return Ok(Prepared::Withdraw { cause, words });
            }
        };
        write
            .allow_write(
                &approver,
                control.operation(),
                space.as_deref(),
                subject.as_ref().map(OwnSubject::subject),
            )
            .await??;
        check_read((control.as_ref(), write), &approver, &request, read).await?;
        control
            .require_fresh_sign_in(write, &approver, &request)
            .await?;
        Ok(Prepared::Change(control, Box::new(approver)))
    }
    .boxed()
}

/// Makes the change as its own operation would, and names the request and agent on its events.
pub(super) fn make_change<'a>(
    write: &'a mut Write<'_>,
    (control, approver): (&'a dyn ControlOperation, Caller),
    row: &'a space_person_request::Model,
) -> BoxFuture<'a, Result<(), PersonRequestError>> {
    async move {
        let before = write.record_count();
        let outer = write.set_current_operation(Some(control.operation()));
        let made = control
            .change(write, &approver, &ControlRequest::from(row))
            .await;
        write.set_current_operation(outer);
        made?;
        write.add_record_metadata(before, &approval_metadata(row));
        Ok(())
    }
    .boxed()
}

pub(super) async fn lock_in_space(
    write: &Write<'_>,
    caller: &Caller,
    observed: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let space = observed.space_id.ok_or(PersonRequestError::NotFound)?;
    lock_control_caller(write, caller).await?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space.to_string())
        .await?;
    lock_request_and_space(write, space, observed.id).await?;
    Ok(())
}

/// The last two locks of every control approval: the approved request's row, then its space's.
pub(super) async fn lock_request_and_space(
    write: &Write<'_>,
    space: Uuid,
    request: Uuid,
) -> Result<space_person_request::Model, PersonRequestError> {
    let space = space.to_string();
    let row = lock_request(write, &space, &request.to_string()).await?;
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&space)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok(row)
}

pub(super) async fn observe(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<Option<space_person_request::Model>, PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    Ok(match target {
        PersonRequestTarget::Id(request) => {
            requests.read_in_tenant(&caller.tenant_id, request).await?
        }
        PersonRequestTarget::Space { space, request } => {
            let (space, _) = tenant_space(transaction, caller, space)
                .await
                .map_err(|error| unknown_request(error.into()))?;
            requests
                .read(
                    &space.id.to_string(),
                    ItemRef::parse(KeyKind::Request, request),
                )
                .await?
        }
    })
}

pub(super) fn parse<T: DeserializeOwned>(
    arguments: Map<String, Value>,
) -> Result<T, PersonRequestError> {
    serde_json::from_value(Value::Object(arguments))
        .map_err(|error| invalid("arguments", agent_only(error.to_string())))
}

pub(super) fn row_space(row: &ControlRequest) -> Result<Uuid, PersonRequestError> {
    row.space_id
        .ok_or_else(|| anyhow::anyhow!("Control Approval has no space").into())
}

fn stored_changes(row: &ControlRequest) -> Result<SpaceChanges, PersonRequestError> {
    Ok(SpaceChanges::try_from(stored_settings(row)?).map_err(SpaceError::from)?)
}

fn stored_settings(row: &ControlRequest) -> Result<SpaceChangeArguments, PersonRequestError> {
    let stored = row.arguments.clone().unwrap_or_default();
    Ok(serde_json::from_value(stored).map_err(anyhow::Error::from)?)
}

/// Each setting the change would alter, as it is and as it would be, and whom that lets in.
async fn settings_reading(
    write: &Write<'_>,
    row: &ControlRequest,
) -> Result<Option<ChangeReading>, PersonRequestError> {
    let (space, slug) = current_space(write.transaction(), row_space(row)?).await?;
    let asked = stored_settings(row)?;
    let held = held_settings(&asked, &space, slug)?;
    // Every asked setting shows, so one that changes back before approval was still read.
    let mut lines: Vec<_> = space_preview(&held)
        .into_iter()
        .zip(space_preview(&asked))
        .map(|(held, asked)| {
            ReadingLine::stated(asked.name, format!("{} → {}", held.value, asked.value))
        })
        .collect();
    let reach = reach_line(&held, &asked, &space)?;
    lines.extend(reach.map(|line| ReadingLine::stated(line.name, line.value)));
    Ok(Some(
        ChangeReading::builder()
            .action(change_space_prompt(&space.name))
            .lines(lines)
            .build(),
    ))
}

/// The space's own values of just the settings asked.
fn held_settings(
    asked: &SpaceChangeArguments,
    space: &space::Model,
    slug: String,
) -> Result<SpaceChangeArguments, PersonRequestError> {
    let role = |held: &str| SpaceRole::try_from(held).map_err(anyhow::Error::from);
    let visibility = space.visibility.as_deref().map(SpaceVisibility::try_from);
    let visibility = visibility.transpose().map_err(anyhow::Error::from)?;
    let adders = SpaceAdders::try_from(space.adders.as_str()).map_err(anyhow::Error::from)?;
    Ok(SpaceChangeArguments {
        name: asked.name.as_ref().map(|_| space.name.clone()),
        about: asked.about.as_ref().map(|_| space.about.clone()),
        slug: asked.slug.as_ref().map(|_| slug),
        agent_ok: asked.agent_ok.map(|_| space.agent_ok),
        agent_role: asked
            .agent_role
            .map(|_| role(&space.agent_role))
            .transpose()?,
        visibility: asked
            .visibility
            .map(|_| visibility.unwrap_or(SpaceVisibility::Private)),
        joining_role: asked
            .joining_role
            .map(|_| role(&space.joining_role))
            .transpose()?,
        adders: asked.adders.map(|_| adders),
    })
}

/// Who may join after the change, or can no longer find the space, where that differs.
fn reach_line(
    held: &SpaceChangeArguments,
    asked: &SpaceChangeArguments,
    space: &space::Model,
) -> Result<Option<ApprovalValue>, PersonRequestError> {
    let opens = asked.visibility.is_some() && held.visibility != asked.visibility;
    if !opens && held.joining_role == asked.joining_role {
        return Ok(None);
    }
    let open = asked.visibility.map_or_else(
        || space.visibility.as_deref() == Some(SpaceVisibility::Open.as_str()),
        |visibility| visibility == SpaceVisibility::Open,
    );
    if open {
        let words = |role: SpaceRole| MessageValue::Text(role.label().into());
        let line = match asked.joining_role {
            Some(role) => message!(
                messages,
                "request-change-open-to-organization",
                role = words(role)
            ),
            // A role the change doesn't set can change before the approval, so none is promised.
            None => {
                let held = SpaceRole::try_from(space.joining_role.as_str())
                    .map_err(anyhow::Error::from)?;
                message!(
                    messages,
                    "request-change-open-space-role",
                    role = words(held)
                )
            }
        };
        let name = message!(messages, "request-change-label-joins").english();
        return Ok(Some(reach_value(name, line.english())));
    }
    Ok(opens.then(|| {
        let name = message!(messages, "request-change-label-finds").english();
        reach_value(name, message!(messages, "request-change-private").english())
    }))
}

fn change_space_prompt(space: &str) -> String {
    let space = MessageValue::Text(space.to_owned());
    message!(messages, "request-change-space-prompt", space = space).english()
}

fn reach_value(name: String, line: String) -> ApprovalValue {
    ApprovalValue::builder().name(name).value(line).build()
}

pub(super) async fn current_space(
    transaction: &DatabaseTransaction,
    id: Uuid,
) -> Result<(space::Model, String), PersonRequestError> {
    let id = id.to_string();
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let slug = SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .current(&id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .slug;
    Ok((space, slug))
}

/// Each asked setting under the name the space's settings page gives it.
fn space_preview(change: &SpaceChangeArguments) -> Vec<ApprovalValue> {
    let visibility = change.visibility.map(|visibility| match visibility {
        SpaceVisibility::Open => "Open",
        SpaceVisibility::Private => "Private",
    });
    let adders = change.adders.map(|adders| match adders {
        SpaceAdders::Contributors => "Contributors too",
        SpaceAdders::Leads => "Owners and Admins",
    });
    let new_agent = change.agent_ok.map(|waits| {
        if waits {
            "Waits for a lead’s OK"
        } else {
            "Joins at once"
        }
    });
    // Quoted, so a description reading "None" differs from none at all.
    let about = change.about.as_ref().map(|about| match about {
        Some(about) => format!("“{about}”"),
        None => "None".to_owned(),
    });
    [
        ("Name", change.name.as_deref()),
        ("Address", change.slug.as_deref()),
        ("About", about.as_deref()),
        ("Who can find the space", visibility),
        ("People who join", change.joining_role.map(SpaceRole::label)),
        ("Who adds people", adders),
        ("Agents join as", change.agent_role.map(SpaceRole::label)),
        ("A new agent", new_agent),
    ]
    .into_iter()
    .filter_map(|(name, value)| {
        value.map(|value| ApprovalValue::builder().name(name).value(value).build())
    })
    .collect()
}
