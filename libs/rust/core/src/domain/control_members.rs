use std::collections::BTreeMap;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_http::present;
use lorebay_messages::message;
use sea_orm::{DatabaseTransaction, DbErr};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure::lock_sponsor_work;
use super::agent_names::{
    agent_name, agent_names_for_reader, qualified_agent_name, stored_agent_names,
};
use super::agent_only;
use super::control_operations::{
    ControlOperation, OwnSubject, ResolveAsk, ResolvedAsk, Verdict, current_space,
    lock_request_and_space, parse, row_space,
};
use super::person_request_input::PersonRequestError;
use super::request_ask::{ApprovalValue, invalid};
use super::request_routing::lock_control_caller;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_space_membership,
};
use super::stored::require_stored_id;
use crate::entity::{member, space_person, space_person_request};
use crate::messages;
use crate::repository::{
    GoalRepository, MemberRepository, PersonRepository, PersonalContextRepository,
};
use crate::{
    AgentMemberTarget, AgentMembershipEffect, CallTarget, Caller, LeaveRecipients,
    MemberRemovalPreview, OperationHandle, RemovalConfirmation, SpaceMemberError, TextSanitizer,
    Write, WriteOperation, active_sponsor_role, add_member, change_agent_role, change_member_role,
    check_adder, check_agent_role_cap, eligible_addition, find_agent_member, keep_an_owner,
    leave_member, leave_preview, may_change_role, removal_preview, remove_member,
    resolve_leave_recipients,
};

/// A person's own departure from a space, asked for by their agent.
pub(super) struct LeaveSpace;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedLeave {
    #[serde(default)]
    goals: BTreeMap<String, String>,
    #[serde(default)]
    requests: Option<String>,
}

/// What a `leave_space` request stores: goal and person IDs only.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredLeave {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    goals: BTreeMap<Uuid, Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requests: Option<Uuid>,
}

impl ControlOperation for LeaveSpace {
    fn name(&self) -> &'static str {
        "leave_space"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::LeaveSpace
    }

    fn asker_roles(&self) -> &'static [SpaceRole] {
        READ_ROLES
    }

    fn asks(&self, space: &str, _member: &str, _arguments: &Value) -> String {
        format!("leaving {space}")
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        resolve_leave(write, ask).boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<space_person_request::Model, PersonRequestError>> {
        lock_leave_change(write, caller, observed).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
            Ok(CallTarget::Space(space))
        }
        .boxed()
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let space = row_space(row)?;
            let person = row
                .waits_on
                .ok_or_else(|| anyhow::anyhow!("Control Approval has no person"))?;
            if read_member(transaction, space, person).await?.is_some() {
                return Ok(Verdict::Ready(None));
            }
            let name = read_person(transaction, &row.tenant_id.to_string(), person)
                .await?
                .name;
            let space = current_space(transaction, space).await?.0.name;
            Ok(Verdict::AlreadyHolds(format!(
                "{name} is no longer a member of {space}."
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
        approve_leave(write, approver, row).boxed()
    }
}

async fn resolve_leave(
    write: &Write<'_>,
    ask: ResolveAsk<'_>,
) -> Result<ResolvedAsk, PersonRequestError> {
    let asked: AskedLeave = parse(ask.arguments)?;
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let person_id = require_stored_id(&ask.approver.person_id)?;
    let person = read_person(transaction, tenant, person_id).await?;
    let member = read_member(transaction, ask.space, person_id)
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    keep_an_owner(transaction, tenant, &member, None).await?;
    let recipients = LeaveRecipients {
        goals: asked.goals,
        requests: asked.requests,
    };
    let resolved =
        resolve_leave_recipients(transaction, ask.approver, &member, &recipients).await?;
    let names = (person.name.clone(), ask.space_name.to_owned());
    let preview = leave_preview(write, ask.approver, &member, names, &resolved).await?;
    let stored = StoredLeave {
        goals: resolved.goals,
        requests: resolved.requests,
    };
    Ok(ResolvedAsk::builder()
        .prompt(format!("Leave {}", ask.space_name))
        .values(departure_values(&person, preview))
        .subject(None)
        .arguments(serde_json::to_value(stored).map_err(anyhow::Error::from)?)
        .removed(TextSanitizer::new())
        .build())
}

async fn approve_leave(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let stored: StoredLeave = serde_json::from_value(row.arguments.clone().unwrap_or_default())
        .map_err(anyhow::Error::from)?;
    let recipients = LeaveRecipients {
        goals: stored
            .goals
            .into_iter()
            .map(|(goal, person)| (goal.to_string(), person.to_string()))
            .collect(),
        requests: stored.requests.map(|person| person.to_string()),
    };
    let space = row_space(row)?.to_string();
    leave_member(
        write,
        approver,
        &space,
        &recipients,
        RemovalConfirmation::Confirmed,
    )
    .await?;
    Ok(())
}

/// The three member changes; they differ only where an arm names one.
#[derive(Clone, Copy)]
pub(super) enum MemberChange {
    Add,
    Change,
    Remove,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct AskedAdd {
    person: String,
    /// A role left out takes the default; `null` is refused as the person's own call refuses it.
    #[serde(default, deserialize_with = "present")]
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

impl ControlOperation for MemberChange {
    fn name(&self) -> &'static str {
        match self {
            Self::Add => "add_member",
            Self::Change => "change_member",
            Self::Remove => "remove_member",
        }
    }

    fn operation(&self) -> WriteOperation {
        match self {
            Self::Add => WriteOperation::AddMember,
            Self::Change => WriteOperation::ChangeMember,
            Self::Remove => WriteOperation::RemoveMember,
        }
    }

    fn asks(&self, space: &str, member: &str, arguments: &Value) -> String {
        let role = stored_value(arguments).ok().and_then(|stored| stored.role);
        match (self, role.map(a_role)) {
            (Self::Add, Some(role)) => format!("adding {member} to {space} as {role}"),
            (Self::Add, None) => format!("adding {member} to {space}"),
            (Self::Change, Some(role)) => format!("making {member} {role} of {space}"),
            (Self::Change, None) => format!("changing {member}’s role in {space}"),
            (Self::Remove, _) => format!("removing {member} from {space}"),
        }
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        async move {
            let (person, stored) = match self {
                Self::Add => refer_addition(write, &ask).await?,
                Self::Change => refer_role_change(write, &ask).await?,
                Self::Remove => refer_removal(write, &ask).await?,
            };
            let space = ask.space.to_string();
            let arguments = serde_json::to_value(&stored).map_err(anyhow::Error::from)?;
            self.target_rights(write, ask.approver, &space, &arguments)
                .await?;
            let (prompt, values) = match self {
                Self::Add => addition_words(&ask, &person, stored.role()?),
                Self::Change => role_change_words(write, &ask, (&person, &stored)).await?,
                Self::Remove => removal_words(write, &ask, &person).await?,
            };
            let adds = matches!(self, Self::Add);
            // Adding someone already in the space asks the limits nothing, as the own call doesn't.
            let limited = !adds
                || read_member(write.transaction(), ask.space, person.id)
                    .await?
                    .is_none();
            Ok(ResolvedAsk::builder()
                .prompt(prompt)
                .values(values)
                .limited(limited)
                .subject(adds.then(|| OwnSubject::Person(person.id.to_string())))
                .arguments(arguments)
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
        lock_member_change(*self, write, caller, observed).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<crate::CallTarget<'a>, PersonRequestError>> {
        async move {
            match self {
                Self::Add => {
                    require_adder(write, approver, space, named_role(arguments)?).await?;
                }
                Self::Change | Self::Remove => {
                    require_manager(write, approver, space).await?;
                }
            }
            Ok(crate::CallTarget::Space(space))
        }
        .boxed()
    }

    fn target_rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: &'a str,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            match self {
                Self::Add => Ok(()),
                Self::Change | Self::Remove => {
                    require_over(write, approver, space, &stored_value(arguments)?).await
                }
            }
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
            if matches!(self, Self::Add) {
                let tenant = row.tenant_id.to_string();
                let person = read_person(transaction, &tenant, stored.person).await?;
                if person.removed_at.is_some() {
                    return Ok(Verdict::Refused(SpaceMemberError::UserNotFound.into()));
                }
            }
            let held = match stored.agent {
                Some(agent) => read_agent(transaction, space, (stored.person, agent)).await?,
                None => read_member(transaction, space, stored.person).await?,
            };
            match (self, &held) {
                (Self::Add, None) => {
                    let subject = OwnSubject::Person(stored.person.to_string());
                    return Ok(Verdict::Ready(Some(subject)));
                }
                (Self::Change, Some(member)) if member.own_role != stored.role()?.as_str() => {
                    return Ok(Verdict::Ready(None));
                }
                (Self::Remove, Some(_)) => return Ok(Verdict::Ready(None)),
                _ => {}
            }
            let gone = matches!(self, Self::Change) && held.is_none();
            // Named as stored, like the Approval's own words.
            let name = member_name(transaction, row, None).await?;
            let space = current_space(transaction, space).await?.0.name;
            let holds = match self {
                Self::Add => format!("{name} is already a member of {space}."),
                Self::Change if gone => {
                    return Ok(Verdict::Gone {
                        cause: SpaceMemberError::NotFound.code(),
                        words: format!("{name} is no longer a member of {space}."),
                    });
                }
                Self::Change => format!("{name} is already {} of {space}.", a_role(stored.role()?)),
                Self::Remove => format!("{name} is no longer a member of {space}."),
            };
            Ok(Verdict::AlreadyHolds(holds))
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a space_person_request::Model,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        // Each is boxed alone: one body for all three stacks their frames on the decision path.
        match self {
            Self::Add => approve_addition(write, approver, row).boxed(),
            Self::Change => approve_role_change(write, approver, row).boxed(),
            Self::Remove => approve_removal(write, approver, row).boxed(),
        }
    }
}

async fn approve_addition(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let stored = stored_row(row)?;
    let (space, person) = (row_space(row)?.to_string(), stored.person.to_string());
    add_member(write, approver, (&space, &person), stored.role()?).await?;
    Ok(())
}

async fn approve_role_change(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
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

async fn approve_removal(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let person = stored_row(row)?.person;
    let (space, id) = (row_space(row)?.to_string(), person.to_string());
    let target = (id.as_str(), Some(person));
    let confirmed = RemovalConfirmation::Confirmed;
    remove_member(write, approver, &space, target, confirmed).await?;
    Ok(())
}

async fn refer_addition(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
) -> Result<(space_person::Model, StoredMember), PersonRequestError> {
    let asked: AskedAdd = parse(ask.arguments.clone())?;
    let person = reference("person", &asked.person)?;
    let space = ask.space.to_string();
    let handle = OperationHandle::Read(write.transaction(), &write.state().settings().catalogs);
    let addition = eligible_addition(handle, ask.approver, (&space, person), asked.role).await?;
    // The person approves the role they read, whatever the space's default becomes.
    let stored = StoredMember {
        person: addition.person.id,
        agent: None,
        role: Some(addition.role),
    };
    Ok((addition.person, stored))
}

async fn refer_role_change(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
) -> Result<(space_person::Model, StoredMember), PersonRequestError> {
    let asked: AskedChange = parse(ask.arguments.clone())?;
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let (person, agent) = match &asked.sponsor {
        None => {
            let member = reference("member", &asked.member)?;
            (find_person(transaction, tenant, member).await?, None)
        }
        Some(sponsor) => {
            let target = AgentMemberTarget::builder()
                .agent(reference("member", &asked.member)?)
                .sponsor(reference("sponsor", sponsor)?)
                .build();
            let sponsor = find_person(transaction, tenant, target.sponsor).await?;
            let member = find_agent_member(transaction, ask.space, sponsor.id, target).await?;
            (sponsor, member.agent_id)
        }
    };
    let stored = StoredMember {
        person: person.id,
        agent,
        role: Some(asked.role),
    };
    Ok((person, stored))
}

async fn refer_removal(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
) -> Result<(space_person::Model, StoredMember), PersonRequestError> {
    let asked: AskedRemoval = parse(ask.arguments.clone())?;
    let member = reference("member", &asked.member)?;
    let tenant = &ask.approver.tenant_id;
    let person = find_person(write.transaction(), tenant, member).await?;
    let stored = StoredMember {
        person: person.id,
        agent: None,
        role: None,
    };
    Ok((person, stored))
}

fn addition_words(
    ask: &ResolveAsk<'_>,
    person: &space_person::Model,
    role: SpaceRole,
) -> (String, Vec<ApprovalValue>) {
    let (name, space) = (&person.name, ask.space_name);
    let prompt = format!("Add {name} to {space} as {}", a_role(role));
    let values = vec![
        value("Person", person_label(person)),
        value("Role", role.label()),
    ];
    (prompt, values)
}

async fn role_change_words(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    (person, stored): (&space_person::Model, &StoredMember),
) -> Result<(String, Vec<ApprovalValue>), PersonRequestError> {
    let role = stored.role()?;
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let (name, label, effects) = match stored.agent {
        Some(agent) => {
            let member = read_agent(transaction, ask.space, (person.id, agent))
                .await?
                .ok_or(SpaceMemberError::NotFound)?;
            let sponsor_role = active_sponsor_role(transaction, ask.space, person.id).await?;
            check_agent_role_cap(role, sponsor_role)?;
            let agent = member.agent_name.as_deref().unwrap_or_default();
            let name = qualified_agent_name(agent, Some(&person.name));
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
                    removal_preview(write, ask.approver, &member, names, membership).await?;
                effect_values(preview, "")
            } else {
                Vec::new()
            };
            let label = value("Person", person_label(person));
            (person.name.clone(), label, effects)
        }
    };
    let prompt = format!("Make {name} {} of {}", a_role(role), ask.space_name);
    let mut values = vec![label, value("New role", role.label())];
    values.extend(effects);
    Ok((prompt, values))
}

async fn removal_words(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    person: &space_person::Model,
) -> Result<(String, Vec<ApprovalValue>), PersonRequestError> {
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let member = read_member(transaction, ask.space, person.id)
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    keep_an_owner(transaction, tenant, &member, None).await?;
    let lead = (person.id.to_string() != ask.approver.person_id)
        .then(|| require_stored_id(&ask.approver.person_id))
        .transpose()?;
    let names = (person.name.clone(), ask.space_name.to_owned());
    let membership = (AgentMembershipEffect::Remove, lead);
    let preview = removal_preview(write, ask.approver, &member, names, membership).await?;
    let values = departure_values(person, preview);
    let prompt = format!("Remove {} from {}", person.name, ask.space_name);
    Ok((prompt, values))
}

fn departure_values(
    person: &space_person::Model,
    preview: MemberRemovalPreview,
) -> Vec<ApprovalValue> {
    let [access, work] = preview.departure_lines();
    let mut values = vec![
        value("Person", person_label(person)),
        value("Access", access.english()),
        value("Work", work.english()),
    ];
    values.extend(effect_values(preview, " leaves"));
    values
}

/// Whom the request's change is about; none where its operation names no member.
pub(super) fn stored_member(row: &space_person_request::Model) -> Option<StoredMember> {
    row.arguments
        .as_ref()
        .and_then(|arguments| stored_value(arguments).ok())
}

/// The member as the change's words name them: `reader` as this caller reads them, none as stored.
pub(super) async fn member_name(
    transaction: &DatabaseTransaction,
    row: &space_person_request::Model,
    reader: Option<&Caller>,
) -> Result<String, PersonRequestError> {
    let Some(stored) = stored_member(row) else {
        return Ok(String::new());
    };
    let tenant = row.tenant_id.to_string();
    let Some(agent) = stored.agent else {
        return Ok(read_person(transaction, &tenant, stored.person).await?.name);
    };
    let spaces = [row_space(row)?];
    let names = match reader {
        Some(_) => agent_names_for_reader(transaction, &spaces, reader).await?,
        None => stored_agent_names(transaction, &tenant, &spaces).await?,
    };
    Ok(agent_name(&names, agent)?)
}

async fn lock_leave_change(
    write: &Write<'_>,
    caller: &Caller,
    observed: &space_person_request::Model,
) -> Result<space_person_request::Model, PersonRequestError> {
    let person = observed
        .waits_on
        .ok_or_else(|| anyhow::anyhow!("Control Approval has no person"))?;
    let stored = StoredMember {
        person,
        agent: None,
        role: None,
    };
    lock_member_with(MemberChange::Remove, write, caller, observed, stored).await
}

/// Locks in the member change's own order, then every request it touches in one ascending pass.
async fn lock_member_change(
    change: MemberChange,
    write: &Write<'_>,
    caller: &Caller,
    observed: &space_person_request::Model,
) -> Result<space_person_request::Model, PersonRequestError> {
    let stored = stored_row(observed)?;
    lock_member_with(change, write, caller, observed, stored).await
}

async fn lock_member_with(
    change: MemberChange,
    write: &Write<'_>,
    caller: &Caller,
    observed: &space_person_request::Model,
    stored: StoredMember,
) -> Result<space_person_request::Model, PersonRequestError> {
    let space = row_space(observed)?;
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
    if matches!(change, MemberChange::Remove) {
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
    // An addition ends no one's work.
    if !matches!(change, MemberChange::Add) {
        lock_member_work(transaction, observed, (&stored, change)).await?;
    }
    lock_request_and_space(write, space, observed.id).await
}

async fn lock_member_work(
    transaction: &DatabaseTransaction,
    observed: &space_person_request::Model,
    (stored, change): (&StoredMember, MemberChange),
) -> Result<(), PersonRequestError> {
    let spaces = [row_space(observed)?];
    let removes = matches!(change, MemberChange::Remove);
    let ends_agents = removes || stored.role == Some(SpaceRole::Viewer);
    let (agents, ended): (Vec<Uuid>, Vec<Uuid>) = match stored.agent {
        Some(agent) => (
            ends_agents.then_some(agent).into_iter().collect(),
            Vec::new(),
        ),
        None if ends_agents => {
            let members = MemberRepository::builder()
                .connection(transaction)
                .build()
                .current_agents_in_spaces(&spaces, None, Some(stored.person))
                .await?;
            let agents = members.iter().filter_map(|row| row.agent_id).collect();
            let ended = members.iter().filter(|_| removes).map(|row| row.id);
            (agents, ended.collect())
        }
        None => (Vec::new(), Vec::new()),
    };
    // The person's own goals pass on too, so they lock in the same pass as the work's goals.
    let owned = match stored.agent {
        Some(_) => Vec::new(),
        None => {
            GoalRepository::builder()
                .connection(transaction)
                .build()
                .owned_ids_in_spaces(&spaces, &[stored.person])
                .await?
        }
    };
    let person = (stored.person, Some(observed.id), owned.as_slice());
    lock_sponsor_work(transaction, (&spaces, &agents), &ended, person, |_, _| true).await?;
    Ok(())
}

async fn require_adder(
    write: &Write<'_>,
    approver: &Caller,
    space: &str,
    role: Option<SpaceRole>,
) -> Result<(), PersonRequestError> {
    let handle = OperationHandle::Read(write.transaction(), &write.state().settings().catalogs);
    match check_adder(handle, approver, space, role).await {
        Err(SpaceMemberError::Access(
            SpaceAccessError::PermissionRequired | SpaceAccessError::ViewerOnly { .. },
        )) => {
            let (found, _) = current_space(write.transaction(), require_stored_id(space)?).await?;
            let owner = role.filter(|role| *role == SpaceRole::Owner);
            Err(role_required(owner.unwrap_or(SpaceRole::Admin), found.name))
        }
        checked => Ok(checked?),
    }
}

/// Only Owners and Admins change or remove a member.
async fn require_manager(
    write: &Write<'_>,
    approver: &Caller,
    space: &str,
) -> Result<AuthorizedSpace, PersonRequestError> {
    let found = check_space_membership(write.access(), approver, space, READ_ROLES, false).await?;
    if !matches!(found.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(role_required(SpaceRole::Admin, found.space.name));
    }
    Ok(found)
}

/// Core's Owner rule about whom the change names; an agent's row has none.
async fn require_over(
    write: &Write<'_>,
    approver: &Caller,
    space: &str,
    stored: &StoredMember,
) -> Result<(), PersonRequestError> {
    let found = require_manager(write, approver, space).await?;
    let held = match stored.agent {
        None => read_member(write.transaction(), found.space.id, stored.person)
            .await?
            .map(|member| SpaceRole::try_from(member.own_role.as_str()))
            .transpose()
            .map_err(anyhow::Error::from)?,
        Some(_) => None,
    };
    let wanted = stored.role.filter(|_| stored.agent.is_none());
    if !may_change_role(found.role, held, wanted) {
        return Err(role_required(SpaceRole::Owner, found.space.name));
    }
    Ok(())
}

fn role_required(role: SpaceRole, space: String) -> PersonRequestError {
    SpaceAccessError::MemberRoleRequired { role, space }.into()
}

/// The role the arguments name, as asked or as stored.
fn named_role(arguments: &Value) -> Result<Option<SpaceRole>, PersonRequestError> {
    let role = arguments.get("role").map(SpaceRole::deserialize);
    role.transpose()
        .map_err(|error| invalid("arguments", agent_only(error.to_string())))
}

fn reference<'a>(field: &'static str, value: &'a str) -> Result<&'a str, PersonRequestError> {
    if value.trim().is_empty() || value.contains('\0') {
        return Err(invalid(
            field,
            message!(messages, "core-validation-failed-nonblank-reference"),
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
