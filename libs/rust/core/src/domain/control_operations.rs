use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use sea_orm::DatabaseTransaction;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_members::renew_join_code;
use super::key::{ItemRef, KeyKind};
use super::person_request_input::PersonRequestError;
use super::person_request_withdraw::PersonRequestTarget;
use super::person_requests::unknown_request;
use super::request_ask::{ApprovalValue, invalid};
use super::request_decide::{approval_metadata, lock_request};
use super::request_routing::{caller_error, lock_control_caller};
use super::space_access::{
    READ_ROLES, SpaceAccessError, SpaceRole, WRITE_ROLES, check_space_membership, tenant_space,
};
use super::space_layout::require_lead;
use super::spaces::{
    CHANGE_ROLES, SpaceAdders, SpaceChangeArguments, SpaceChanges, SpaceError, SpaceVisibility,
    apply_space_changes, lock_space, planned_change,
};
use super::stored::stored_id;
use crate::entity::{space, space_person_request};
use crate::repository::{
    MemberRepository, PersonRequestRepository, SpaceRepository, SpaceSlugRepository,
};
use crate::{
    ActorChannel, CallContext, CallTarget, Caller, CallerError, TenantKind, TextSanitizer, Write,
    WriteOperation, WriteSubject, space_of_target,
};

/// An operation an agent only asks for, which its person's approval makes.
pub(super) trait ControlOperation: Send + Sync {
    /// The catalog name the ask carries and the request stores.
    fn name(&self) -> &'static str;

    fn operation(&self) -> WriteOperation;

    /// The words after "asks Sam to approve".
    fn asks(&self, space: &str) -> String;

    /// Reads an ask's arguments, with the operation's refusals that need no lock.
    fn resolve(&self, ask: ResolveAsk<'_>) -> Result<ResolvedAsk, PersonRequestError>;

    /// Takes the approval's locks, from the server's rows to the space row.
    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<space_person_request::Model, PersonRequestError>> {
        lock_in_space(write, caller, observed).boxed()
    }

    /// Judges Core's role rules for the approver and gives the target the caller policy hears.
    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            let found =
                check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
            require_lead(&found)?;
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }

    /// Whether anything is left to change; takes no locks.
    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>>;

    /// Makes the change in the current write.
    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ResolveAsk<'a> {
    tenant_kind: TenantKind,
    space_name: &'a str,
    arguments: Map<String, Value>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ResolvedAsk {
    /// What the request stores: IDs, the text the change creates and enum values.
    pub arguments: Value,
    pub prompt: String,
    pub values: Vec<ApprovalValue>,
    pub subject: Option<WriteSubject<'static>>,
    pub removed: TextSanitizer,
}

pub(super) enum Verdict {
    AlreadyHolds(String),
    Ready(Option<WriteSubject<'static>>),
}

struct ChangeSpace;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

struct RotateJoinCode;

impl ControlOperation for ChangeSpace {
    fn name(&self) -> &'static str {
        "change_space"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::ChangeSpace
    }

    fn asks(&self, space: &str) -> String {
        format!("changing {space}")
    }

    fn resolve(&self, ask: ResolveAsk<'_>) -> Result<ResolvedAsk, PersonRequestError> {
        let mut arguments: SpaceChangeArguments = parse(ask.arguments)?;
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
        Ok(ResolvedAsk::builder()
            .prompt(format!("Change {}", ask.space_name))
            .values(space_preview(&arguments))
            .subject(changes.limit_subject())
            .arguments(serde_json::to_value(arguments).map_err(anyhow::Error::from)?)
            .removed(removed)
            .build())
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let (space, slug) = current_space(transaction, row_space(row)?).await?;
            let changes = stored_changes(row)?;
            let subject = changes.limit_subject();
            Ok(match planned_change(&space, &slug, changes)? {
                Some(_) => Verdict::Ready(subject),
                None => {
                    Verdict::AlreadyHolds(format!("{} already has these settings.", space.name))
                }
            })
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a space_person_request::Model,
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

impl ControlOperation for RotateJoinCode {
    fn name(&self) -> &'static str {
        "rotate_join_code"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::RotateJoinCode
    }

    fn asks(&self, space: &str) -> String {
        format!("making a new join code for {space}")
    }

    fn resolve(&self, ask: ResolveAsk<'_>) -> Result<ResolvedAsk, PersonRequestError> {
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

    fn check<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        ready(Ok(Verdict::Ready(None))).boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        _approver: &'a Caller,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            renew_join_code(write, row_space(row)?).await?;
            Ok(())
        }
        .boxed()
    }
}

static OPERATIONS: [&dyn ControlOperation; 2] = [&ChangeSpace, &RotateJoinCode];

/// The operation an ask names; one only a person makes, or an unknown one, raises nothing.
pub(super) fn asked(name: &str) -> Result<&'static dyn ControlOperation, PersonRequestError> {
    if matches!(name, "delete_space" | "restore_space") {
        return Err(CallerError::PersonRequired.into());
    }
    find(name).ok_or_else(|| {
        invalid(
            "operation",
            "Ask for change_space or rotate_join_code here.",
        )
    })
}

/// The operation this request's approval makes, if it is a control Approval.
pub(super) fn of(
    row: &space_person_request::Model,
) -> Result<Option<&'static dyn ControlOperation>, PersonRequestError> {
    // An unknown stored name must never be approved as an Approval that changes nothing.
    row.operation
        .as_deref()
        .map(|name| {
            find(name).ok_or_else(|| anyhow::anyhow!("Unknown control operation: {name}").into())
        })
        .transpose()
}

/// Judges a person's own right to make the change, and gives them as read now.
pub(super) async fn authorize(
    write: &Write<'_>,
    control: &dyn ControlOperation,
    person: &Caller,
    space: Uuid,
) -> Result<Caller, PersonRequestError> {
    let current = write
        .state()
        .read_caller(write.transaction(), person)
        .await
        .map_err(caller_error)?
        .ok_or(PersonRequestError::NotFound)?;
    let space = space.to_string();
    let target = control.rights(write, &current, &space).await?;
    let named = space_of_target(write.transaction(), &current, target).await?;
    let call = CallContext::builder()
        .caller(&current)
        .operation(control.operation())
        .target(target)
        .space(named.as_ref())
        .build();
    write
        .state()
        .allow_caller_policy(write.transaction(), &call)
        .await??;
    Ok(current)
}

/// Locks a control Approval its decider approves in a browser, whatever its status, and gives their role.
pub(super) async fn lock_for_click(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<Option<(space_person_request::Model, SpaceRole)>, PersonRequestError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Ok(None);
    }
    // Picks the lock path only; everything is judged on the locked row.
    let Some(observed) = observe(write, caller, target).await? else {
        return Ok(None);
    };
    let Some(control) =
        of(&observed)?.filter(|_| observed.waits_on == stored_id(&caller.person_id))
    else {
        return Ok(None);
    };
    let row = control
        .lock(write, caller, &observed)
        .await
        .map_err(unknown_request)?;
    let space = row_space(&row)?;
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
    Ok(Some((row, found.role)))
}

/// Judges an approval's change before its row resolves; none where there is nothing to change.
pub(super) async fn prepare_change(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<Option<(&'static dyn ControlOperation, Caller)>, PersonRequestError> {
    let Some(control) = of(row)? else {
        return Ok(None);
    };
    let space = row_space(row)?;
    let approver = authorize(write, control, caller, space).await?;
    let Verdict::Ready(subject) = control.check(write.transaction(), row).await? else {
        return Ok(None);
    };
    write
        .allow_write(
            &approver,
            control.operation(),
            Some(&space.to_string()),
            subject,
        )
        .await??;
    Ok(Some((control, approver)))
}

/// Makes the change as its own operation would, and names the request and agent on its events.
pub(super) async fn make_change(
    write: &mut Write<'_>,
    (control, approver): (&dyn ControlOperation, Caller),
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let before = write.record_count();
    let outer = write.set_current_operation(Some(control.operation()));
    let made = control.change(write, &approver, row).await;
    write.set_current_operation(outer);
    made?;
    write.add_record_metadata(before, &approval_metadata(row));
    Ok(())
}

async fn lock_in_space(
    write: &Write<'_>,
    caller: &Caller,
    observed: &space_person_request::Model,
) -> Result<space_person_request::Model, PersonRequestError> {
    let space = observed
        .space_id
        .ok_or(PersonRequestError::NotFound)?
        .to_string();
    lock_control_caller(write, caller).await?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space)
        .await?;
    let row = lock_request(write, &space, &observed.id.to_string()).await?;
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&space)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok(row)
}

async fn observe(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<Option<space_person_request::Model>, PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    Ok(match target {
        PersonRequestTarget::Id(request) => {
            requests.read_in_tenant(&caller.tenant_id, request).await?
        }
        PersonRequestTarget::Space { space, request } => {
            let (space, _) = tenant_space(write.transaction(), caller, space)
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

fn find(name: &str) -> Option<&'static dyn ControlOperation> {
    OPERATIONS
        .iter()
        .copied()
        .find(|control| control.name() == name)
}

fn parse<T: DeserializeOwned>(arguments: Map<String, Value>) -> Result<T, PersonRequestError> {
    serde_json::from_value(Value::Object(arguments))
        .map_err(|error| invalid("arguments", &error.to_string()))
}

fn row_space(row: &space_person_request::Model) -> Result<Uuid, PersonRequestError> {
    row.space_id
        .ok_or_else(|| anyhow::anyhow!("Control Approval has no space").into())
}

fn stored_changes(row: &space_person_request::Model) -> Result<SpaceChanges, PersonRequestError> {
    let arguments: SpaceChangeArguments =
        serde_json::from_value(row.arguments.clone().unwrap_or_default())
            .map_err(anyhow::Error::from)?;
    Ok(SpaceChanges::try_from(arguments).map_err(SpaceError::from)?)
}

async fn current_space(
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
    let about = change
        .about
        .as_ref()
        .map(|about| about.as_deref().unwrap_or("Cleared"));
    [
        ("Name", change.name.as_deref()),
        ("Address", change.slug.as_deref()),
        ("About", about),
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
