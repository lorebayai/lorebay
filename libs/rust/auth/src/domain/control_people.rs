use std::collections::BTreeMap;
use std::iter::once;
use std::sync::Arc;

use anyhow::Context;
use chrono::{DateTime, Utc};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_core::{
    AgentRemovalPreview, ApprovalValue, CallTarget, Caller, CallerError, ChangeReading,
    ControlOperation, ControlRequest, KnowledgeProposalVendor, OrgRole, OwnSubject, Person,
    PersonControlLock, PersonDeparturePreview, PersonError, PersonRequestEntry, PersonRequestError,
    PrivateAgentWorkPreview, PrivateGoalsPreview, PrivateRequestsPreview,
    PrivateSpaceOwnersPreview, ReadingLine, Refusal, RefusalKind, ResolveAsk, ResolvedAsk,
    RoleChange, SpaceOwnersPreview, SpacePassingGoalPreview, SpacePassingRequestsPreview,
    SpaceWithdrawnRequestsPreview, TenantError, TextSanitizer, Verdict, Write, WriteOperation,
    active_person_by_username, change_holds, departing_agent_line, lock_person_control_change,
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
            let asked = (&person, request.id);
            let (values, _) = self.values(write, ask.approver, asked, &stored).await?;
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
                .values(
                    values
                        .into_iter()
                        .map(|line| line.value)
                        .collect::<Vec<_>>(),
                )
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
                if self.mode == WriteMode::Remove {
                    PersonControlLock::ApprovedDeparture(request.id)
                } else {
                    PersonControlLock::PersonOnly
                },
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
                    title_code: None,
                    title_values: None,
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
            let (lines, unseen) = self
                .values(write, viewer, (&person, request.id), &stored)
                .await?;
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
                ChangeReading::builder()
                    .action(action)
                    .lines(lines)
                    .unseen(unseen)
                    .build(),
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
fn removal_lines(preview: PersonRemovalPreview) -> Vec<ReadingLine> {
    let access = ReadingLine::stated(
        message!(messages, "control-approval-label-access").english(),
        preview.access_line().english(),
    );
    let PersonRemovalPreview {
        departure,
        vendors,
        cli_sign_ins,
        server,
        ..
    } = preview;
    let mut lines = vec![access];
    lines.extend(owner_lines(departure.space_owners));
    lines.extend(departure.private_space_owners.map(private_owners_line));
    lines.extend(goal_lines(departure.passing_goals));
    lines.extend(departure.private_goals.map(private_goals_line));
    lines.extend(
        departure
            .agents
            .into_iter()
            .map(|agent| agent_line(agent, &vendors)),
    );
    lines.extend(departure.private_work.map(private_work_line));
    let withdrawn = departure.withdrawn_requests.into_iter();
    lines.extend(withdrawn.map(withdrawn_line));
    lines.extend(departure.passing_requests.into_iter().map(passing_line));
    lines.extend(departure.private_requests.map(private_requests_line));
    if departure.outside_requests > 0 {
        let text = message!(
            messages,
            "control-approval-outside-requests",
            count = approval_count(departure.outside_requests)
        );
        let name = message!(messages, "control-approval-label-outside-requests").english();
        lines.push(ReadingLine::counted(
            name,
            text.english(),
            [("outside", departure.outside_requests)],
        ));
    }
    if cli_sign_ins > 0 {
        let ended = message!(
            messages,
            "control-approval-ended",
            count = approval_count(cli_sign_ins)
        );
        let sign_ins = [("", cli_sign_ins)];
        let name = message!(messages, "control-approval-label-cli").english();
        lines.push(ReadingLine::counted(name, ended.english(), sign_ins));
    }
    lines.extend(server.lines.into_iter().map(|line| {
        let name = message!(messages, "control-approval-label-server").english();
        ReadingLine::stated(name, line.english())
    }));
    lines
}

fn agent_line(
    agent: AgentRemovalPreview,
    vendors: &BTreeMap<String, KnowledgeProposalVendor>,
) -> ReadingLine {
    let vendor = vendors
        .get(&agent.agent_id)
        .map(|vendor| vendor.name.as_str())
        .filter(|name| !name.is_empty());
    let name = message!(
        messages,
        "control-approval-label-agent",
        name = MessageValue::Text(agent.agent_name.clone()),
        has_vendor = MessageValue::Text(if vendor.is_some() { "true" } else { "false" }.into()),
        vendor = MessageValue::Text(vendor.unwrap_or_default().to_owned())
    );
    let effects = message!(
        messages,
        "control-approval-agent-effects",
        goals = approval_count(agent.goals_released),
        tasks = approval_count(agent.tasks_canceled),
        planned = approval_count(agent.planned_tasks_returned),
        requests = approval_count(agent.requests_withdrawn)
    );
    let value = ApprovalValue::builder()
        .name(name.english())
        .value(effects.english())
        .build();
    ReadingLine {
        value,
        ..departing_agent_line(agent, "")
    }
}

fn private_work_line(work: PrivateAgentWorkPreview) -> ReadingLine {
    let effects = message!(
        messages,
        "control-approval-private-effects",
        spaces = approval_count(work.spaces),
        goals = approval_count(work.goals_released),
        tasks = approval_count(work.tasks_canceled),
        planned = approval_count(work.planned_tasks_returned),
        requests = approval_count(work.requests_withdrawn)
    );
    let counts = [
        ("spaces", work.spaces),
        ("goals", work.goals_released),
        ("tasks", work.tasks_canceled),
        ("planned", work.planned_tasks_returned),
        ("requests", work.requests_withdrawn),
    ];
    let name = message!(messages, "control-approval-label-private-spaces").english();
    ReadingLine::counted(name, effects.english(), counts)
}

fn withdrawn_line(group: SpaceWithdrawnRequestsPreview) -> ReadingLine {
    let name = group.space_name.map_or_else(
        || message!(messages, "control-approval-label-org-requests").english(),
        requests_label,
    );
    let text = message!(
        messages,
        "control-approval-withdrawn",
        count = approval_count(group.count)
    );
    let space = group.space_id.unwrap_or_default();
    let withdrawn = [(format!("withdrawn {space}"), group.count)];
    ReadingLine::counted(name, text.english(), withdrawn)
}

fn requests_label(space: String) -> String {
    message!(
        messages,
        "control-approval-label-requests",
        space = MessageValue::Text(space)
    )
    .english()
}

fn passing_line(group: SpacePassingRequestsPreview) -> ReadingLine {
    let (text, to) = group.recipient.map_or_else(
        || {
            let text = message!(
                messages,
                "control-approval-unassigned",
                count = approval_count(group.count)
            );
            (text, "unassigned".into())
        },
        |person| {
            let to = format!("{} {} (@{})", person.id, person.name, person.username);
            let text = message!(
                messages,
                "control-approval-passed",
                count = approval_count(group.count),
                name = MessageValue::Text(person.name),
                username = MessageValue::Text(person.username)
            );
            (text, to)
        },
    );
    let passing = [(format!("{} {to}", group.space_id), group.count)];
    ReadingLine::counted(requests_label(group.space_name), text.english(), passing)
}

fn private_requests_line(group: PrivateRequestsPreview) -> ReadingLine {
    let text = message!(
        messages,
        "control-approval-private-requests",
        count = approval_count(group.count),
        unassigned = approval_count(group.unassigned),
        spaces = approval_count(group.spaces)
    );
    let counts = [
        ("passing", group.count),
        ("unassigned", group.unassigned),
        ("spaces", group.spaces),
    ];
    let name = message!(messages, "control-approval-label-private-requests").english();
    ReadingLine::counted(name, text.english(), counts)
}

fn approval_count(value: u64) -> MessageValue {
    MessageValue::Count(i64::try_from(value).unwrap_or(i64::MAX))
}

// Spaces can share a name, so their lines merge; each owner is still claimed by space.
fn owner_lines(spaces: Vec<SpaceOwnersPreview>) -> Vec<ReadingLine> {
    let mut lines = Vec::<ReadingLine>::new();
    for space in spaces {
        let line = owner_line(space);
        match lines
            .iter_mut()
            .find(|seen| seen.value.name == line.value.name)
        {
            Some(seen) => {
                seen.value.value = format!("{}; {}", seen.value.value, line.value.value);
                seen.claims.extend(line.claims);
            }
            None => lines.push(line),
        }
    }
    lines
}

fn owner_line(space: SpaceOwnersPreview) -> ReadingLine {
    let name = message!(
        messages,
        "person-remove-space-owners-label",
        space = MessageValue::Text(space.space_name.clone())
    )
    .english();
    let (owners, claims): (Vec<_>, Vec<_>) = space
        .owners
        .iter()
        .map(|person| {
            let owner = format!("{} (@{})", person.name, person.username);
            let claim = format!("{} {} {owner}", space.space_id, person.id);
            (owner, (claim, 1))
        })
        .unzip();
    ReadingLine::counted(name, owners.join(", "), claims)
}

fn private_owners_line(private: PrivateSpaceOwnersPreview) -> ReadingLine {
    let counts = [
        ("yours", private.yours),
        ("others", private.spaces.saturating_sub(private.yours)),
    ];
    ReadingLine::counted(
        message!(messages, "person-remove-private-owners-label").english(),
        private_owner_text(private.spaces, private.yours),
        counts,
    )
}

fn goal_lines(goals: Vec<SpacePassingGoalPreview>) -> Vec<ReadingLine> {
    let mut lines = Vec::<ReadingLine>::new();
    for goal in goals {
        let name = message!(
            messages,
            "person-remove-passing-goal-label",
            space = MessageValue::Text(goal.space_name)
        )
        .english();
        let person = goal.recipient;
        let to = format!("{} {} (@{})", person.id, person.name, person.username);
        let claim = (format!("goal {} {to}", goal.goal_id), 1);
        let text = message!(
            messages,
            "person-remove-passing-goal-value",
            key = MessageValue::Text(goal.key),
            title = MessageValue::Text(goal.title),
            name = MessageValue::Text(person.name),
            username = MessageValue::Text(person.username)
        )
        .english();
        if let Some(line) = lines.iter_mut().find(|line| line.value.name == name) {
            line.value.value.push_str("; ");
            line.value.value.push_str(&text);
            line.claims.push(claim);
        } else {
            lines.push(ReadingLine::counted(name, text, [claim]));
        }
    }
    lines
}

/// The card only counts these, so digests say whether they are still the ones read.
fn handoffs_line(preview: &PersonDeparturePreview) -> ReadingLine {
    let name = message!(messages, "person-remove-private-handoffs-label").english();
    let value = message!(messages, "person-remove-private-handoffs-value").english();
    let claims = once((preview.private_handoffs.as_str(), 1)).chain(
        preview
            .private_request_handoffs
            .iter()
            .map(|(digest, count)| (digest.as_str(), *count)),
    );
    ReadingLine::counted(name, value, claims)
}

fn private_goals_line(private: PrivateGoalsPreview) -> ReadingLine {
    let text = message!(
        messages,
        "person-remove-private-goals-value",
        goals = approval_count(private.goals),
        spaces = approval_count(private.spaces)
    );
    let counts = [("goals", private.goals), ("spaces", private.spaces)];
    let name = message!(messages, "person-remove-private-goals-label").english();
    ReadingLine::counted(name, text.english(), counts)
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
        (person, approval): (&Person, Uuid),
        stored: &StoredPerson,
    ) -> Result<(Vec<ReadingLine>, Option<ReadingLine>), PersonRequestError> {
        let mut unseen = None;
        let mut values = vec![ReadingLine::stated(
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
            let now = DateTime::<Utc>::from(self.clock.now());
            let preview = person_control_preview(write, viewer, person, approval, now)
                .await
                .map_err(people_error)?;
            unseen = Some(handoffs_line(&preview.departure));
            values.extend(removal_lines(preview));
        } else {
            if let Some(name) = &stored.name {
                let label = message!(messages, "control-approval-label-name").english();
                values.push(ReadingLine::stated(label, name));
            }
            if let Some(role) = &stored.role {
                values.push(role_line(write, viewer, stored.person_id, role).await?);
            }
        }
        Ok((values, unseen))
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

async fn role_line(
    write: &Write<'_>,
    viewer: &Caller,
    person: Uuid,
    role: &str,
) -> Result<ReadingLine, PersonRequestError> {
    let link = AccountPersonRepository {
        connection: write.transaction(),
    }
    .by_person(require_stored_id(&viewer.tenant_id)?, person)
    .await?;
    let held = link.and_then(|link| link.role);
    let change = held.map_or_else(
        || role_words(role),
        |held| format!("{} → {}", role_words(&held), role_words(role)),
    );
    let label = message!(messages, "control-approval-label-role").english();
    Ok(ReadingLine::stated(label, change))
}

fn role_words(role: &str) -> String {
    message!(
        messages,
        "control-approval-role",
        role = MessageValue::Text(role.to_owned())
    )
    .english()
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
