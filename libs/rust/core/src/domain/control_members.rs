use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use sea_orm::{DatabaseTransaction, DbErr};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure::lock_sponsor_work;
use super::agent_names::qualified_agent_name;
use super::control_operations::{
    ControlOperation, OwnSubject, ResolveAsk, ResolvedAsk, Verdict, current_space, parse, row_space,
};
use super::person_request_input::PersonRequestError;
use super::request_ask::{ApprovalValue, invalid};
use super::request_decide::lock_request;
use super::request_routing::lock_control_caller;
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, check_space_membership};
use crate::entity::{member, space_person, space_person_request};
use crate::repository::{
    GoalRepository, MemberRepository, PersonRepository, PersonalContextRepository, SpaceRepository,
};
use crate::{
    AgentMemberTarget, AgentMembershipEffect, Caller, MemberRemovalPreview, OperationHandle,
    RemovalConfirmation, SpaceMemberError, TextSanitizer, Write, WriteOperation,
    active_sponsor_role, add_member, change_agent_role, change_member_role, check_adder,
    check_agent_role_cap, eligible_addition, find_agent_member, keep_an_owner, may_change_role,
    removal_preview, remove_member,
};

pub(super) struct AddMember;

pub(super) struct ChangeMember;

pub(super) struct RemoveMember;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedAdd {
    person: String,
    #[serde(default, deserialize_with = "given_role")]
    role: Option<SpaceRole>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedChange {
    member: String,
    role: SpaceRole,
    /// Names the member as this person's agent.
    #[serde(default)]
    sponsor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedRemoval {
    member: String,
}

/// What a member change's request stores.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(super) struct StoredMember {
    /// The person the change is about, or the agent's sponsor.
    #[serde(rename = "person_id")]
    pub person: Uuid,
    #[serde(rename = "agent_id", default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<SpaceRole>,
}

impl StoredMember {
    fn role(&self) -> Result<SpaceRole, PersonRequestError> {
        self.role
            .ok_or_else(|| anyhow::anyhow!("Control Approval has no role").into())
    }
}

#[derive(Clone, Copy)]
enum Locks {
    /// The person and the roster: an addition ends no one's work.
    Addition,
    /// Also the person's private context in the space, and their work.
    Removal,
    /// Also the work a new role may pass on or end.
    Role,
}

impl ControlOperation for AddMember {
    fn name(&self) -> &'static str {
        "add_member"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::AddMember
    }

    fn asks(&self, space: &str, member: &str, arguments: &Value) -> String {
        let role = stored_value(arguments).ok().and_then(|stored| stored.role);
        match role {
            Some(role) => format!("adding {member} to {space} as {}", a_role(role)),
            None => format!("adding {member} to {space}"),
        }
    }

    fn refer<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<Map<String, Value>, PersonRequestError>> {
        async move {
            let asked: AskedAdd = parse(ask.arguments)?;
            let person = reference("person", &asked.person)?;
            let space = ask.space.to_string();
            let handle = OperationHandle::Read(write.transaction());
            let addition = eligible_addition(handle, ask.approver, (&space, person), asked.role)
                .await
                .map_err(|error| who_may_add(error, ask.space_name, asked.role))?;
            // The person approves the role they read, whatever the space's default becomes.
            stored_map(StoredMember {
                person: addition.person.id,
                agent: None,
                role: Some(addition.role),
            })
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let stored: StoredMember = parse(ask.arguments.clone())?;
            let role = stored.role()?;
            let transaction = write.transaction();
            let person = read_person(transaction, &ask.approver.tenant_id, stored.person).await?;
            let member = read_member(transaction, ask.space, person.id).await?;
            Ok(ResolvedAsk::builder()
                .prompt(format!(
                    "Add {} to {} as {}",
                    person.name,
                    ask.space_name,
                    a_role(role)
                ))
                .values(vec![
                    value("Person", person_label(&person)),
                    value("Role", role.label()),
                ])
                .limited(member.is_none())
                .subject(Some(OwnSubject::Person(person.id.to_string())))
                .arguments(Value::Object(ask.arguments))
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<space_person_request::Model, PersonRequestError>> {
        lock_member_change(write, caller, observed, Locks::Addition).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<crate::CallTarget<'a>, PersonRequestError>> {
        async move {
            let role = stored_value(arguments)?.role()?;
            let handle = OperationHandle::Read(write.transaction());
            if let Err(error) = check_adder(handle, approver, space, role).await {
                let (name, _) = current_space(
                    write.transaction(),
                    super::stored::require_stored_id(space)?,
                )
                .await?;
                return Err(who_may_add(error, &name.name, Some(role)));
            }
            Ok(crate::CallTarget::Space(space))
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let stored = stored_row(row)?;
            let space = row_space(row)?;
            let person =
                read_person(transaction, &row.tenant_id.to_string(), stored.person).await?;
            if person.removed_at.is_some() {
                return Ok(Verdict::Refused(SpaceMemberError::UserNotFound.into()));
            }
            if read_member(transaction, space, person.id).await?.is_some() {
                let (space, _) = current_space(transaction, space).await?;
                return Ok(Verdict::AlreadyHolds(format!(
                    "{} is already a member of {}.",
                    person.name, space.name
                )));
            }
            let subject = OwnSubject::Person(person.id.to_string());
            Ok(Verdict::Ready(Some(subject)))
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
            let stored = stored_row(row)?;
            let (space, person) = (row_space(row)?.to_string(), stored.person.to_string());
            add_member(write, approver, (&space, &person), stored.role()?).await?;
            Ok(())
        }
        .boxed()
    }
}

impl ControlOperation for ChangeMember {
    fn name(&self) -> &'static str {
        "change_member"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::ChangeMember
    }

    fn asks(&self, space: &str, member: &str, arguments: &Value) -> String {
        let role = stored_value(arguments).ok().and_then(|stored| stored.role);
        match role {
            Some(role) => format!("making {member} {} of {space}", a_role(role)),
            None => format!("changing {member}’s role in {space}"),
        }
    }

    fn refer<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<Map<String, Value>, PersonRequestError>> {
        async move {
            let asked: AskedChange = parse(ask.arguments)?;
            let transaction = write.transaction();
            let tenant = &ask.approver.tenant_id;
            let (person, agent) = match &asked.sponsor {
                None => {
                    let member = reference("member", &asked.member)?;
                    (find_person(transaction, tenant, member).await?.id, None)
                }
                Some(sponsor) => {
                    let target = AgentMemberTarget::builder()
                        .agent(reference("member", &asked.member)?)
                        .sponsor(reference("sponsor", sponsor)?)
                        .build();
                    let sponsor = find_person(transaction, tenant, target.sponsor).await?;
                    let member =
                        find_agent_member(transaction, ask.space, sponsor.id, target).await?;
                    (sponsor.id, member.agent_id)
                }
            };
            stored_map(StoredMember {
                person,
                agent,
                role: Some(asked.role),
            })
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let stored: StoredMember = parse(ask.arguments.clone())?;
            let role = stored.role()?;
            let transaction = write.transaction();
            let tenant = &ask.approver.tenant_id;
            let person = read_person(transaction, tenant, stored.person).await?;
            let (name, label, effects) = match stored.agent {
                Some(agent) => {
                    let member = read_agent(transaction, ask.space, (person.id, agent))
                        .await?
                        .ok_or(SpaceMemberError::NotFound)?;
                    let sponsor_role =
                        active_sponsor_role(transaction, ask.space, person.id).await?;
                    check_agent_role_cap(role, sponsor_role)?;
                    let name = agent_label(&person, &member);
                    (name.clone(), value("Agent", name), Vec::new())
                }
                None => {
                    let member = read_member(transaction, ask.space, person.id)
                        .await?
                        .ok_or(SpaceMemberError::NotFound)?;
                    keep_an_owner(transaction, tenant, &member, Some(role)).await?;
                    let lowers = role == SpaceRole::Viewer && member.own_role != role.as_str();
                    let effects = if lowers {
                        let names = (person.name.clone(), ask.space_name.to_owned());
                        let membership = (AgentMembershipEffect::Keep, None);
                        let preview =
                            removal_preview(write, ask.approver, &member, names, membership)
                                .await?;
                        effect_values(preview, "")
                    } else {
                        Vec::new()
                    };
                    let label = value("Person", person_label(&person));
                    (person.name.clone(), label, effects)
                }
            };
            let mut values = vec![label, value("New role", role.label())];
            values.extend(effects);
            Ok(ResolvedAsk::builder()
                .prompt(format!(
                    "Make {name} {} of {}",
                    a_role(role),
                    ask.space_name
                ))
                .values(values)
                .subject(None)
                .arguments(Value::Object(ask.arguments))
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<space_person_request::Model, PersonRequestError>> {
        lock_member_change(write, caller, observed, Locks::Role).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<crate::CallTarget<'a>, PersonRequestError>> {
        async move {
            let stored = stored_value(arguments)?;
            let wanted = stored.role.filter(|_| stored.agent.is_none());
            let person = stored.agent.is_none().then_some(stored.person);
            require_manager(write, approver, space, (person, wanted)).await?;
            Ok(crate::CallTarget::Space(space))
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let stored = stored_row(row)?;
            let role = stored.role()?;
            let space = row_space(row)?;
            let person =
                read_person(transaction, &row.tenant_id.to_string(), stored.person).await?;
            let held = match stored.agent {
                Some(agent) => read_agent(transaction, space, (person.id, agent)).await?,
                None => read_member(transaction, space, person.id).await?,
            };
            if held
                .as_ref()
                .is_some_and(|member| member.own_role != role.as_str())
            {
                return Ok(Verdict::Ready(None));
            }
            let name = member_name(transaction, row).await?;
            let (space, _) = current_space(transaction, space).await?;
            Ok(match held {
                Some(_) => Verdict::AlreadyHolds(format!(
                    "{name} is already {} of {}.",
                    a_role(role),
                    space.name
                )),
                None => Verdict::Gone {
                    cause: SpaceMemberError::NotFound.code(),
                    words: format!("{name} is no longer a member of {}.", space.name),
                },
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
            let stored = stored_row(row)?;
            let role = stored.role()?;
            let (space, person) = (row_space(row)?.to_string(), stored.person.to_string());
            if let Some(agent) = stored.agent {
                let id = agent.to_string();
                let target = AgentMemberTarget::builder()
                    .agent(id.as_str())
                    .sponsor(person.as_str())
                    .resolved(Some((stored.person, agent)))
                    .build();
                change_agent_role(write, approver, &space, target, role).await?;
            } else {
                let target = (person.as_str(), Some(stored.person));
                change_member_role(write, approver, &space, target, (role, true)).await?;
            }
            Ok(())
        }
        .boxed()
    }
}

impl ControlOperation for RemoveMember {
    fn name(&self) -> &'static str {
        "remove_member"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::RemoveMember
    }

    fn asks(&self, space: &str, member: &str, _arguments: &Value) -> String {
        format!("removing {member} from {space}")
    }

    fn refer<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<Map<String, Value>, PersonRequestError>> {
        async move {
            let asked: AskedRemoval = parse(ask.arguments)?;
            let member = reference("member", &asked.member)?;
            let tenant = &ask.approver.tenant_id;
            let person = find_person(write.transaction(), tenant, member).await?;
            stored_map(StoredMember {
                person: person.id,
                agent: None,
                role: None,
            })
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let stored: StoredMember = parse(ask.arguments.clone())?;
            let transaction = write.transaction();
            let tenant = &ask.approver.tenant_id;
            let person = read_person(transaction, tenant, stored.person).await?;
            let member = read_member(transaction, ask.space, person.id)
                .await?
                .ok_or(SpaceMemberError::NotFound)?;
            keep_an_owner(transaction, tenant, &member, None).await?;
            let lead = (person.id.to_string() != ask.approver.person_id)
                .then(|| super::stored::require_stored_id(&ask.approver.person_id))
                .transpose()?;
            let names = (person.name.clone(), ask.space_name.to_owned());
            let membership = (AgentMembershipEffect::Remove, lead);
            let preview = removal_preview(write, ask.approver, &member, names, membership).await?;
            let [access, work] = preview.departure_lines();
            let mut values = vec![
                value("Person", person_label(&person)),
                value("Access", access),
                value("Work", work),
            ];
            values.extend(effect_values(preview, " leaves"));
            Ok(ResolvedAsk::builder()
                .prompt(format!("Remove {} from {}", person.name, ask.space_name))
                .values(values)
                .subject(None)
                .arguments(Value::Object(ask.arguments))
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<space_person_request::Model, PersonRequestError>> {
        lock_member_change(write, caller, observed, Locks::Removal).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<crate::CallTarget<'a>, PersonRequestError>> {
        async move {
            let person = stored_value(arguments)?.person;
            require_manager(write, approver, space, (Some(person), None)).await?;
            Ok(crate::CallTarget::Space(space))
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let person = stored_row(row)?.person;
            let space = row_space(row)?;
            if read_member(transaction, space, person).await?.is_some() {
                return Ok(Verdict::Ready(None));
            }
            let name = member_name(transaction, row).await?;
            let (space, _) = current_space(transaction, space).await?;
            Ok(Verdict::AlreadyHolds(format!(
                "{name} is no longer a member of {}.",
                space.name
            )))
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
            let person = stored_row(row)?.person;
            let (space, id) = (row_space(row)?.to_string(), person.to_string());
            let target = (id.as_str(), Some(person));
            let confirmed = RemovalConfirmation::Confirmed;
            remove_member(write, approver, &space, target, confirmed).await?;
            Ok(())
        }
        .boxed()
    }
}

/// Whom the request's change is about; none where its operation names no member.
pub(super) fn stored_member(row: &space_person_request::Model) -> Option<StoredMember> {
    row.arguments
        .as_ref()
        .and_then(|arguments| stored_value(arguments).ok())
}

/// The member as the change's words name them: a person, or their agent.
pub(super) async fn member_name(
    transaction: &DatabaseTransaction,
    row: &space_person_request::Model,
) -> Result<String, PersonRequestError> {
    let Some(stored) = stored_member(row) else {
        return Ok(String::new());
    };
    let person = read_person(transaction, &row.tenant_id.to_string(), stored.person).await?;
    let Some(agent) = stored.agent else {
        return Ok(person.name);
    };
    let member = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_agent(row_space(row)?, agent)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok(agent_label(&person, &member))
}

/// Locks in the member change's own order, then every request it touches in one ascending pass.
async fn lock_member_change(
    write: &Write<'_>,
    caller: &Caller,
    observed: &space_person_request::Model,
    locks: Locks,
) -> Result<space_person_request::Model, PersonRequestError> {
    let space = row_space(observed)?;
    let stored = stored_row(observed)?;
    lock_control_caller(write, caller).await?;
    let transaction = write.transaction();
    // Finds a person already removed from the organization too.
    PersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&caller.tenant_id, &stored.person.to_string())
        .await?;
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_space(&space.to_string())
        .await?;
    if matches!(locks, Locks::Removal) {
        let context = PersonalContextRepository::builder()
            .connection(transaction)
            .build();
        let tenant = observed.tenant_id;
        context
            .lock_doc_by_person(tenant, space, stored.person)
            .await?;
        context
            .lock_proposals_for_person(tenant, space, stored.person)
            .await?;
    }
    if !matches!(locks, Locks::Addition) {
        lock_member_work(transaction, observed, (&stored, locks)).await?;
    }
    let row = lock_request(write, &space.to_string(), &observed.id.to_string()).await?;
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&space.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok(row)
}

async fn lock_member_work(
    transaction: &DatabaseTransaction,
    observed: &space_person_request::Model,
    (stored, locks): (&StoredMember, Locks),
) -> Result<(), PersonRequestError> {
    let spaces = [row_space(observed)?];
    let ends_agents = matches!(locks, Locks::Removal) || stored.role == Some(SpaceRole::Viewer);
    let members = match stored.agent {
        None if ends_agents => {
            MemberRepository::builder()
                .connection(transaction)
                .build()
                .current_agents_in_spaces(&spaces, None, Some(stored.person))
                .await?
        }
        None | Some(_) => Vec::new(),
    };
    let agents: Vec<Uuid> = match stored.agent {
        Some(agent) if ends_agents => vec![agent],
        Some(_) => Vec::new(),
        None => members.iter().filter_map(|row| row.agent_id).collect(),
    };
    let ended: Vec<Uuid> = members
        .iter()
        .filter(|_| matches!(locks, Locks::Removal))
        .map(|row| row.id)
        .collect();
    if stored.agent.is_none() {
        // The person's own goals pass on first, as their own call takes them.
        GoalRepository::builder()
            .connection(transaction)
            .build()
            .owned_in_spaces(&spaces, &[stored.person])
            .await?;
    }
    let person = (stored.person, Some(observed.id));
    lock_sponsor_work(transaction, (&spaces, &agents), &ended, person, |_, _| true).await?;
    Ok(())
}

/// Core's role rules for changing or removing a member; `person` is none for an agent.
async fn require_manager(
    write: &Write<'_>,
    approver: &Caller,
    space: &str,
    (person, wanted): (Option<Uuid>, Option<SpaceRole>),
) -> Result<(), PersonRequestError> {
    let found = check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
    let required = |who| {
        SpaceAccessError::MemberRoleRequired {
            space: found.space.name.clone(),
            who,
        }
        .into()
    };
    if !matches!(found.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(required("Owners and Admins"));
    }
    let held = match person {
        Some(person) => read_member(write.transaction(), found.space.id, person)
            .await?
            .map(|member| SpaceRole::try_from(member.own_role.as_str()))
            .transpose()
            .map_err(anyhow::Error::from)?,
        None => None,
    };
    if !may_change_role(found.role, held, wanted) {
        return Err(required("Owners"));
    }
    Ok(())
}

fn who_may_add(
    error: SpaceMemberError,
    space: &str,
    role: Option<SpaceRole>,
) -> PersonRequestError {
    match error {
        SpaceMemberError::Access(SpaceAccessError::PermissionRequired) => {
            SpaceAccessError::MemberRoleRequired {
                space: space.to_owned(),
                who: if role == Some(SpaceRole::Owner) {
                    "Owners"
                } else {
                    "Owners and Admins"
                },
            }
            .into()
        }
        error => error.into(),
    }
}

/// A role left out takes the default; `null` is refused as the person's own call refuses it.
fn given_role<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<SpaceRole>, D::Error> {
    SpaceRole::deserialize(deserializer).map(Some)
}

fn reference<'a>(field: &'static str, value: &'a str) -> Result<&'a str, PersonRequestError> {
    if value.trim().is_empty() || value.contains('\0') {
        return Err(invalid(
            field,
            "Send a nonblank name or ID without NUL characters.",
        ));
    }
    Ok(value)
}

async fn find_person(
    transaction: &DatabaseTransaction,
    tenant: &str,
    reference: &str,
) -> Result<space_person::Model, PersonRequestError> {
    let people = PersonRepository::builder().connection(transaction).build();
    // An ID that finds nothing is not tried as a name.
    let found = match Uuid::parse_str(reference) {
        Ok(id) => people.by_id(tenant, &id.to_string()).await?,
        Err(_) => people.active_by_username(tenant, reference).await?,
    };
    Ok(found.ok_or(SpaceMemberError::NotFound)?)
}

async fn read_person(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: Uuid,
) -> Result<space_person::Model, PersonRequestError> {
    PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(tenant, &person.to_string())
        .await?
        .ok_or_else(|| SpaceMemberError::NotFound.into())
}

async fn read_member(
    transaction: &DatabaseTransaction,
    space: Uuid,
    person: Uuid,
) -> Result<Option<member::Model>, DbErr> {
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(&space.to_string(), &person.to_string())
        .await
}

/// The sponsor's agent while it is an active member of the space.
async fn read_agent(
    transaction: &DatabaseTransaction,
    space: Uuid,
    (sponsor, agent): (Uuid, Uuid),
) -> Result<Option<member::Model>, DbErr> {
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_agent(space, agent)
        .await?
        .filter(|row| row.account_id == sponsor && row.state == "active"))
}

fn stored_row(row: &space_person_request::Model) -> Result<StoredMember, PersonRequestError> {
    stored_value(row.arguments.as_ref().unwrap_or(&Value::Null))
}

fn stored_value(arguments: &Value) -> Result<StoredMember, PersonRequestError> {
    Ok(StoredMember::deserialize(arguments).map_err(anyhow::Error::from)?)
}

fn stored_map(stored: StoredMember) -> Result<Map<String, Value>, PersonRequestError> {
    let value = serde_json::to_value(stored).map_err(anyhow::Error::from)?;
    Ok(Map::deserialize(value).map_err(anyhow::Error::from)?)
}

fn value(name: impl Into<String>, value: impl Into<String>) -> ApprovalValue {
    ApprovalValue::builder().name(name).value(value).build()
}

fn a_role(role: SpaceRole) -> String {
    let article = match role {
        SpaceRole::Admin | SpaceRole::Owner => "an",
        SpaceRole::Contributor | SpaceRole::Viewer => "a",
    };
    format!("{article} {}", role.label())
}

fn person_label(person: &space_person::Model) -> String {
    format!("{} (@{})", person.name, person.username)
}

fn agent_label(person: &space_person::Model, agent: &member::Model) -> String {
    let name = agent.agent_name.as_deref().unwrap_or_default();
    qualified_agent_name(name, Some(&person.name))
}

/// The preview's records as lines; `agent_verb` follows each agent that leaves.
fn effect_values(preview: MemberRemovalPreview, agent_verb: &str) -> Vec<ApprovalValue> {
    let goals = preview.goals.into_iter().map(|goal| {
        let to = goal.recipient;
        value(
            format!("Goal {}", goal.key),
            format!("{} passes to {} (@{}).", goal.title, to.name, to.username),
        )
    });
    let agents = preview.agents.into_iter().map(|agent| {
        let effects = format!(
            "{} goals released, {} tasks canceled, {} planned tasks returned, {} requests withdrawn.",
            agent.goals_released,
            agent.tasks_canceled,
            agent.planned_tasks_returned,
            agent.requests_withdrawn
        );
        value(format!("Agent {}{agent_verb}", agent.agent_name), effects)
    });
    let requests = preview.requests.into_iter().map(|group| {
        let to = group.recipient;
        let line = format!("{} pass to {} (@{}).", group.count, to.name, to.username);
        value("Open requests", line)
    });
    goals.chain(agents).chain(requests).collect()
}
