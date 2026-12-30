use std::sync::Arc;

use anyhow::Context;
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_core::{
    ApprovalValue, CallTarget, Caller, CallerError, ChangeReading, ControlOperation,
    ControlRequest, OrgRole, OwnSubject, Person, PersonDeparturePreview, PersonError,
    PersonRequestEntry, PersonRequestError, Refusal, RefusalKind, ResolveAsk, ResolvedAsk,
    RoleChange, SpacePassingRequestsPreview, TenantError, TextSanitizer, Verdict, Write,
    WriteOperation, active_person_by_username, change_holds, lock_person_control_change,
    namespace_name, person_by_id, resolve_tenant,
};
use lorebay_http::present;
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{Clock, Parts, Reference, is_id_shaped};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::tenant_kind;
use super::control_operations::{gone, invalid_arguments, stored};
use super::people_admin::{
    OrgPersonChange, PeopleError, PersonRemovalPreview, WriteMode, approved_person_change,
    approved_person_removal, check_removal_source, checked_person_details, lock_person_control,
    person_control_preview, refuse_deleting_role_target, removal_fresh_ask, validate_person_name,
};
use super::stored::require_stored_id;
use crate::problem::{name_or_role_message, org_role_field_message};
use crate::repository::account_person::AccountPersonRepository;
use crate::{OrgPersonError, PeopleSource, messages};

/// The people operations auth owns, assembled before the library is opened.
pub fn person_control_operations(parts: &Parts) -> anyhow::Result<Vec<Arc<dyn ControlOperation>>> {
    let clock = parts.get::<Arc<dyn Clock>>().context("missing Clock")?;
    let source = parts.get::<PeopleSource>().unwrap_or_default();
    Ok([WriteMode::Change, WriteMode::Remove]
        .into_iter()
        .map(|mode| {
            Arc::new(PersonOperation {
                clock: clock.clone(),
                source,
                mode,
            }) as Arc<dyn ControlOperation>
        })
        .collect())
}

struct PersonOperation {
    clock: Arc<dyn Clock>,
    source: PeopleSource,
    mode: WriteMode,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedRemoval {
    person: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedChange {
    person: String,
    #[serde(default, deserialize_with = "present")]
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    role: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredPerson {
    person_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
}

impl StoredPerson {
    fn change(&self) -> Result<OrgPersonChange, PersonRequestError> {
        if self.name.is_none() && self.role.is_none() {
            return Err(invalid("body", name_or_role_message()));
        }
        if let Some(name) = &self.name {
            validate_person_name(name).map_err(org_error)?;
        }
        let role = self
            .role
            .as_deref()
            .map(|role| {
                OrgRole::parse(role).ok_or_else(|| invalid("role", org_role_field_message()))
            })
            .transpose()?;
        Ok(OrgPersonChange {
            name: self.name.clone(),
            role,
        })
    }
}

impl ControlOperation for PersonOperation {
    fn name(&self) -> &'static str {
        if self.mode == WriteMode::Remove {
            "remove_person"
        } else {
            "change_person"
        }
    }
    fn operation(&self) -> WriteOperation {
        self.mode.operation()
    }
    fn in_space(&self) -> bool {
        false
    }
    fn asks(&self, place: &str, target: Option<&PersonRequestEntry>, _: &Value) -> String {
        let name = target.map_or("the person", |target| target.title.as_str());
        if self.mode == WriteMode::Remove {
            format!("removing {name} from {place}")
        } else {
            format!("changing {name} in {place}")
        }
    }
    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        _: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            if approver.org_role == Some(OrgRole::Admin) {
                return Ok(CallTarget::None);
            }
            let target = arguments
                .get("person_id")
                .or_else(|| arguments.get("person"))
                .and_then(Value::as_str);
            if self.mode == WriteMode::Remove
                && let Some(target) = target
            {
                let own = person_by_id(
                    write.transaction(),
                    &approver.tenant_id,
                    &approver.person_id,
                )
                .await
                .map_err(tenant_error)?;
                if target == approver.person_id
                    || own.is_some_and(|person| target == person.username)
                {
                    return Ok(CallTarget::None);
                }
            }
            let tenant = resolve_tenant(write.transaction(), &approver.tenant_id)
                .await
                .map_err(tenant_error)?;
            Err(org_error(OrgPersonError::RoleNotAllowed {
                tenant_name: tenant.name,
            }))
        }
        .boxed()
    }
    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let (person, stored) = self
                .resolve_person(write, ask.approver, ask.arguments)
                .await?;
            let arguments = serde_json::to_value(&stored).map_err(anyhow::Error::from)?;
            let request = ControlRequest::builder()
                .id(Uuid::nil())
                .tenant_id(require_stored_id(&ask.approver.tenant_id)?)
                .space_id(None)
                .waits_on(Some(require_stored_id(&ask.approver.person_id)?))
                .arguments(Some(arguments.clone()))
                .build();
            let subject = match self.check(write.transaction(), &request).await? {
                Verdict::Refused(error) => return Err(error),
                Verdict::Gone { .. } => return Err(PersonRequestError::NotFound),
                Verdict::Ready(subject) => subject,
                Verdict::AlreadyHolds(_) => None,
            };
            let values = self.values(write, ask.approver, &person, &stored).await?;
            Ok(ResolvedAsk::builder()
                .arguments(arguments)
                .prompt(format!(
                    "{} {}",
                    if self.mode == WriteMode::Remove {
                        "Remove"
                    } else {
                        "Change"
                    },
                    person.name
                ))
                .values(values)
                .concerns_person(true)
                .subject(subject)
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }
    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let target: StoredPerson = stored(request)?;
            lock_person_control(write, caller, target.person_id, self.mode)
                .await
                .map_err(org_error)?;
            lock_person_control_change(
                write,
                &caller.tenant_id,
                target.person_id,
                (self.mode == WriteMode::Remove).then_some(request.id),
            )
            .await?;
            Ok(())
        }
        .boxed()
    }
    fn target<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        _: Option<&'a Caller>,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<PersonRequestEntry>, PersonRequestError>> {
        async move {
            Ok(read_person(tx, request)
                .await?
                .map(|person| PersonRequestEntry {
                    kind: "person".into(),
                    id: person.id,
                    title: person.name,
                    key: None,
                    short_link: None,
                    path: String::new(),
                    version: Some(1),
                }))
        }
        .boxed()
    }
    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        viewer: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        async move {
            let Some(person) = read_person(write.transaction(), request).await? else {
                return Ok(None);
            };
            let stored = stored(request)?;
            let lines = self.values(write, viewer, &person, &stored).await?;
            let action = format!(
                "{} {}",
                if self.mode == WriteMode::Remove {
                    "Remove"
                } else {
                    "Change"
                },
                person.name
            );
            Ok(Some(
                ChangeReading::builder().action(action).lines(lines).build(),
            ))
        }
        .boxed()
    }
    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let target = stored(request)?;
            let Some(person) = read_person(tx, request).await? else {
                return Ok(gone());
            };
            if self.mode == WriteMode::Remove {
                let tenant = resolve_tenant(tx, &request.tenant_id.to_string())
                    .await
                    .map_err(tenant_error)?;
                let named = namespace_name(
                    tenant_kind(tx, &request.tenant_id.to_string()).await?,
                    tenant.name,
                );
                if let Err(error) =
                    check_removal_source(self.source, &named.name, named.person_name.as_deref())
                {
                    return Ok(Verdict::Refused(people_error(error)));
                }
                if person.removed_at.is_some() {
                    return Ok(Verdict::AlreadyHolds(change_holds(
                        "person-removed",
                        "",
                        "",
                        "",
                    )));
                }
                return Ok(Verdict::Ready(Some(OwnSubject::Person(person.id))));
            }
            check_person_change(tx, request, &target, person).await
        }
        .boxed()
    }
    fn require_fresh_sign_in<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            if self.mode != WriteMode::Remove {
                return Ok(());
            }
            let person = read_person(write.transaction(), request)
                .await?
                .ok_or(PersonRequestError::NotFound)?;
            if !write
                .removal_needs_fresh_sign_in(approver, &person.id)
                .await?
            {
                return Ok(());
            }
            let tenant = resolve_tenant(write.transaction(), &approver.tenant_id)
                .await
                .map_err(tenant_error)?;
            if let Some(error) =
                removal_fresh_ask(write, approver, &person, &tenant.name, write.keyed_write())
                    .await
                    .map_err(people_error)?
            {
                return Err(people_error(error));
            }
            Ok(())
        }
        .boxed()
    }
    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        request: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let target: StoredPerson = stored(request)?;
            if self.mode == WriteMode::Remove {
                approved_person_removal(write, self.clock.as_ref(), approver, target.person_id)
                    .await
                    .map_err(people_error)
            } else {
                approved_person_change(write, approver, target.person_id, target.change()?)
                    .await
                    .map_err(org_error)
            }
        }
        .boxed()
    }
}

async fn resolve_person(
    tx: &DatabaseTransaction,
    tenant: &str,
    reference: &str,
) -> Result<Person, PersonRequestError> {
    let found = match Reference::parse(reference) {
        Reference::Id(id) => person_by_id(tx, tenant, &id.to_string())
            .await
            .map_err(tenant_error)?,
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => active_person_by_username(tx, tenant, name)
            .await
            .map_err(tenant_error)?,
    };
    found.ok_or(PersonRequestError::NotFound)
}
async fn read_person(
    tx: &DatabaseTransaction,
    request: &ControlRequest,
) -> Result<Option<Person>, PersonRequestError> {
    person_by_id(
        tx,
        &request.tenant_id.to_string(),
        &stored::<StoredPerson>(request)?.person_id.to_string(),
    )
    .await
    .map_err(tenant_error)
}
fn invalid(field: &'static str, detail: Message) -> PersonRequestError {
    PersonRequestError::Validation { field, detail }
}
fn org_error(error: OrgPersonError) -> PersonRequestError {
    match error {
        OrgPersonError::AccountDeleted => CallerError::AccountDeleted.into(),
        OrgPersonError::AccountStopped => CallerError::AccountStopped.into(),
        OrgPersonError::Caller(error) => error.into(),
        OrgPersonError::Person(error) => person_error(error),
        OrgPersonError::Database(error) => error.into(),
        OrgPersonError::Internal(error) => error.into(),
        OrgPersonError::NotFound => PersonRequestError::NotFound,
        OrgPersonError::InvalidChange { field, detail } => invalid(field, detail),
        OrgPersonError::PersonalNamespaceRole => invalid("role", error.message()),
        OrgPersonError::RoleNotAllowed { .. } => CallerError::Refused(
            Refusal::builder()
                .kind(RefusalKind::Rule)
                .code("access.role_not_allowed")
                .sentence(error.message())
                .build(),
        )
        .into(),
    }
}
fn people_error(error: PeopleError) -> PersonRequestError {
    match error {
        PeopleError::Caller(error) => error.into(),
        PeopleError::Change(error) => org_error(error),
        PeopleError::Person(error) => person_error(error),
        PeopleError::Database(error) => error.into(),
        PeopleError::Internal(error) => error.into(),
        PeopleError::NotFound => PersonRequestError::NotFound,
        PeopleError::MissingKey => invalid("Idempotency-Key", error.message()),
        PeopleError::PersonalNamespace { .. } | PeopleError::UsersFile { .. } => {
            let code = if matches!(error, PeopleError::UsersFile { .. }) {
                "person.users_file"
            } else {
                "tenant.personal_namespace"
            };
            CallerError::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Conflict)
                    .code(code)
                    .sentence(error.message())
                    .build(),
            )
            .into()
        }
        other => anyhow::Error::from(other).into(),
    }
}
fn value(name: impl Into<String>, text: impl Into<String>) -> ApprovalValue {
    ApprovalValue::builder().name(name).value(text).build()
}
fn removal_values(preview: PersonRemovalPreview) -> Vec<ApprovalValue> {
    let mut values = vec![value(
        message!(messages, "control-approval-label-access").english(),
        preview.access_line().english(),
    )];
    values.extend(removal_owner_values(&preview.departure));
    values.extend(removal_goal_values(&preview.departure));
    values.extend(removal_work_values(&preview.departure));
    values.extend(removal_request_values(&preview.departure));
    if preview.cli_sign_ins > 0 {
        values.push(value(
            message!(messages, "control-approval-label-cli").english(),
            message!(
                messages,
                "control-approval-ended",
                count = approval_count(preview.cli_sign_ins)
            )
            .english(),
        ));
    }
    values.extend(preview.server.lines.into_iter().map(|line| {
        value(
            message!(messages, "control-approval-label-server").english(),
            line.english(),
        )
    }));
    values
}

fn removal_work_values(preview: &PersonDeparturePreview) -> Vec<ApprovalValue> {
    let mut values = Vec::new();
    values.extend(preview.agents.iter().map(|agent| {
        value(
            message!(
                messages,
                "control-approval-label-agent",
                name = MessageValue::Text(agent.agent_name.clone())
            )
            .english(),
            message!(
                messages,
                "control-approval-agent-effects",
                goals = approval_count(agent.goals_released),
                tasks = approval_count(agent.tasks_canceled),
                planned = approval_count(agent.planned_tasks_returned),
                requests = approval_count(agent.requests_withdrawn)
            )
            .english(),
        )
    }));
    if let Some(work) = &preview.private_work {
        values.push(value(
            message!(messages, "control-approval-label-private-spaces").english(),
            message!(
                messages,
                "control-approval-private-effects",
                spaces = approval_count(work.spaces),
                goals = approval_count(work.goals_released),
                tasks = approval_count(work.tasks_canceled),
                planned = approval_count(work.planned_tasks_returned),
                requests = approval_count(work.requests_withdrawn)
            )
            .english(),
        ));
    }
    values
}

fn removal_request_values(preview: &PersonDeparturePreview) -> Vec<ApprovalValue> {
    let mut values = Vec::new();
    values.extend(preview.withdrawn_requests.iter().map(|group| {
        value(
            group.space_name.as_ref().map_or_else(
                || message!(messages, "control-approval-label-org-requests").english(),
                |space| {
                    message!(
                        messages,
                        "control-approval-label-requests",
                        space = MessageValue::Text(space.clone())
                    )
                    .english()
                },
            ),
            message!(
                messages,
                "control-approval-withdrawn",
                count = approval_count(group.count)
            )
            .english(),
        )
    }));
    values.extend(preview.passing_requests.iter().map(passing_requests_value));
    if let Some(group) = &preview.private_requests {
        values.push(value(
            message!(messages, "control-approval-label-private-requests").english(),
            message!(
                messages,
                "control-approval-private-requests",
                count = approval_count(group.count),
                unassigned = approval_count(group.unassigned),
                spaces = approval_count(group.spaces)
            )
            .english(),
        ));
    }
    values
}

fn passing_requests_value(group: &SpacePassingRequestsPreview) -> ApprovalValue {
    value(
        message!(
            messages,
            "control-approval-label-requests",
            space = MessageValue::Text(group.space_name.clone())
        )
        .english(),
        group.recipient.as_ref().map_or_else(
            || {
                message!(
                    messages,
                    "control-approval-unassigned",
                    count = approval_count(group.count)
                )
                .english()
            },
            |person| {
                message!(
                    messages,
                    "control-approval-passed",
                    count = approval_count(group.count),
                    name = MessageValue::Text(person.name.clone()),
                    username = MessageValue::Text(person.username.clone())
                )
                .english()
            },
        ),
    )
}

fn approval_count(value: u64) -> MessageValue {
    MessageValue::Count(i64::try_from(value).unwrap_or(i64::MAX))
}

fn removal_owner_values(preview: &PersonDeparturePreview) -> Vec<ApprovalValue> {
    let mut values = Vec::<ApprovalValue>::new();
    for space in &preview.space_owners {
        let name = message!(
            messages,
            "person-remove-space-owners-label",
            space = MessageValue::Text(space.space_name.clone())
        )
        .english();
        let owners = space
            .owners
            .iter()
            .map(|person| format!("{} (@{})", person.name, person.username))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(line) = values.iter_mut().find(|line| line.name == name) {
            line.value.push_str("; ");
            line.value.push_str(&owners);
        } else {
            values.push(value(name, owners));
        }
    }
    if let Some(private) = &preview.private_space_owners {
        values.push(value(
            message!(messages, "person-remove-private-owners-label").english(),
            private_owner_text(private.spaces, private.yours),
        ));
    }
    values
}

fn removal_goal_values(preview: &PersonDeparturePreview) -> Vec<ApprovalValue> {
    let mut values = Vec::<ApprovalValue>::new();
    for goal in &preview.passing_goals {
        let name = message!(
            messages,
            "person-remove-passing-goal-label",
            space = MessageValue::Text(goal.space_name.clone())
        )
        .english();
        let line_value = message!(
            messages,
            "person-remove-passing-goal-value",
            key = MessageValue::Text(goal.key.clone()),
            title = MessageValue::Text(goal.title.clone()),
            name = MessageValue::Text(goal.recipient.name.clone()),
            username = MessageValue::Text(goal.recipient.username.clone())
        )
        .english();
        if let Some(line) = values.iter_mut().find(|line| line.name == name) {
            line.value.push_str("; ");
            line.value.push_str(&line_value);
        } else {
            values.push(value(name, line_value));
        }
    }
    if let Some(private) = &preview.private_goals {
        values.push(value(
            message!(messages, "person-remove-private-goals-label").english(),
            message!(
                messages,
                "person-remove-private-goals-value",
                goals = approval_count(private.goals),
                spaces = approval_count(private.spaces)
            )
            .english(),
        ));
    }
    values
}

fn private_owner_text(spaces: u64, yours: u64) -> String {
    let mut lines = Vec::new();
    if yours > 0 {
        lines.push(
            message!(
                messages,
                "person-remove-private-owner-self",
                count = approval_count(yours)
            )
            .english(),
        );
    }
    let others = spaces.saturating_sub(yours);
    if others > 0 {
        lines.push(
            message!(
                messages,
                "person-remove-private-owner-other",
                count = approval_count(others)
            )
            .english(),
        );
    }
    lines.join(" · ")
}

fn person_error(error: PersonError) -> PersonRequestError {
    match error {
        PersonError::Access(error) => error.into(),
        PersonError::Caller(error) => error.into(),
        PersonError::Database(error) => error.into(),
        PersonError::Internal(error) => error.into(),
        PersonError::Tenant(error) => tenant_error(error),
        PersonError::NotFound => PersonRequestError::NotFound,
        other => anyhow::Error::from(other).into(),
    }
}

fn tenant_error(error: TenantError) -> PersonRequestError {
    org_error(error.into())
}

impl PersonOperation {
    async fn values(
        &self,
        write: &Write<'_>,
        viewer: &Caller,
        person: &Person,
        stored: &StoredPerson,
    ) -> Result<Vec<ApprovalValue>, PersonRequestError> {
        let mut values = vec![value(
            message!(messages, "control-approval-label-person").english(),
            message!(
                messages,
                "control-approval-person",
                name = MessageValue::Text(person.name.clone()),
                username = MessageValue::Text(person.username.clone())
            )
            .english(),
        )];
        if self.mode == WriteMode::Remove {
            values.extend(removal_values(
                person_control_preview(write, viewer, person)
                    .await
                    .map_err(people_error)?,
            ));
        } else {
            if let Some(name) = &stored.name {
                values.push(value(
                    message!(messages, "control-approval-label-name").english(),
                    name,
                ));
            }
            if let Some(role) = &stored.role {
                values.push(value(
                    message!(messages, "control-approval-label-role").english(),
                    message!(
                        messages,
                        "control-approval-role",
                        role = MessageValue::Text(role.clone())
                    )
                    .english(),
                ));
            }
        }
        Ok(values)
    }

    async fn resolve_person(
        &self,
        write: &Write<'_>,
        approver: &Caller,
        arguments: Map<String, Value>,
    ) -> Result<(Person, StoredPerson), PersonRequestError> {
        let tx = write.transaction();
        let (reference, name, role) = if self.mode == WriteMode::Remove {
            let input: AskedRemoval =
                serde_json::from_value(Value::Object(arguments)).map_err(invalid_arguments)?;
            (input.person, None, None)
        } else {
            let input: AskedChange =
                serde_json::from_value(Value::Object(arguments)).map_err(invalid_arguments)?;
            (input.person, input.name, input.role)
        };
        let person = resolve_person(tx, &approver.tenant_id, &reference).await?;
        let stored = StoredPerson {
            person_id: require_stored_id(&person.id)?,
            name,
            role,
        };
        if self.mode != WriteMode::Remove {
            stored.change()?;
            checked_person_details(write, &person, stored.name.clone()).map_err(org_error)?;
        }
        Ok((person, stored))
    }
}

async fn check_person_change(
    tx: &DatabaseTransaction,
    request: &ControlRequest,
    target: &StoredPerson,
    person: Person,
) -> Result<Verdict, PersonRequestError> {
    if person.removed_at.is_some() {
        return Ok(gone());
    }
    let change = match target.change() {
        Ok(change) => change,
        Err(error) => return Ok(Verdict::Refused(error)),
    };
    let link = AccountPersonRepository { connection: tx }
        .by_person(request.tenant_id, target.person_id)
        .await?;
    let Some(link) = link else {
        return Ok(gone());
    };
    if let Err(error) = refuse_deleting_role_target(
        tx,
        request.waits_on.ok_or(PersonRequestError::NotFound)?,
        &link,
        change.role,
    )
    .await
    {
        return match error {
            OrgPersonError::NotFound => Ok(gone()),
            other => Err(org_error(other)),
        };
    }
    let role = link.role.as_deref().and_then(OrgRole::parse);
    if role.is_none() {
        return Ok(Verdict::Refused(org_error(
            OrgPersonError::PersonalNamespaceRole,
        )));
    }
    if change.name.as_ref().is_none_or(|name| *name == person.name)
        && change.role.is_none_or(|asked| Some(asked) == role)
    {
        return Ok(Verdict::AlreadyHolds(change_holds(
            "person-change",
            "",
            "",
            "",
        )));
    }
    Ok(Verdict::Ready(Some(OwnSubject::PersonChange {
        person_id: person.id,
        role: role.map_or(RoleChange::Unchanged, |role| {
            RoleChange::between(role, change.role)
        }),
    })))
}
