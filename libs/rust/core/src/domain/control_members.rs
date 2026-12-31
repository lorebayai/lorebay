use std::collections::{BTreeMap, BTreeSet, HashMap};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_http::present;
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure::preview_departure;
use super::agent_departure::{agent_work_reason, lock_sponsor_work};
use super::agent_names::{
    agent_name, agent_names_by_space, agent_names_for_reader, qualified_agent_name,
    stored_agent_names,
};
use super::agent_only;
use super::change_reading::{ChangeReading, ReadingLine, change_holds};
use super::control_operations::{
    ControlOperation, ControlRequest, OwnSubject, ResolveAsk, ResolvedAsk, Verdict, current_space,
    lock_request_and_space, parse, row_space,
};
use super::key::{KeyKind, format_key};
use super::person_request_input::PersonRequestError;
use super::person_request_list::{ApprovalWords, LeaveHandoffs};
use super::request_ask::{ApprovalValue, clean_control_words, invalid};
use super::request_routing::lock_control_caller;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, WRITE_ROLES, check_space_membership,
};
use super::space_state::space_hold_at;
use super::stored::require_stored_id;
use crate::entity::{member, space_goal, space_person, space_person_request};
use crate::messages;
use crate::repository::{
    GoalRepository, MemberRepository, PersonRepository, PersonRequestRepository,
    PersonalContextRepository,
};
use crate::{
    AgentDepartureInput, AgentMemberTarget, AgentMembershipEffect, AgentRemovalPreview, CallTarget,
    Caller, LeaveRecipients, MemberRemovalPreview, OperationAccess, OperationHandle,
    RemovalConfirmation, ResolvedRecipients, SpaceMemberError, TextSanitizer, Write,
    WriteOperation, active_sponsor_role, add_member, apply_leave_member, change_agent_role,
    change_member_role, check_adder, check_agent_role_cap, eligible_addition, find_agent_member,
    keep_an_owner, leave_preview, lock_and_validate_leave, may_change_role, removal_preview,
    remove_member, resolve_leave_recipients,
};

/// A person's own departure from a space, asked for by their agent.
pub(super) struct LeaveSpace;

/// The goal destinations, open-request counts and agent effects shown for a `leave_space` Approval.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct LeaveSnapshot {
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    goals: BTreeMap<Uuid, Uuid>,
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    requests: BTreeMap<Uuid, u64>,
    #[builder(default = 0)]
    #[serde(default, skip_serializing_if = "is_zero")]
    requests_withdrawn: u64,
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    agents: BTreeMap<Uuid, StoredAgentCounts>,
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// Destructive effect counts captured per sponsored agent, keyed by agent ID.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct StoredAgentCounts {
    goals_released: u64,
    tasks_canceled: u64,
    planned_tasks_returned: u64,
    requests_withdrawn: u64,
}

/// What a `leave_space` request stores: resolved IDs and the exact previewed effects.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct StoredLeave {
    #[builder(default = ResolvedRecipients::default())]
    #[serde(default)]
    recipients: ResolvedRecipients,
    snapshot: LeaveSnapshot,
}

/// Batched non-locking records needed to render pending `leave_space` Approvals with live names.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LeaveProjectionData {
    #[builder(default = HashMap::new())]
    people: HashMap<Uuid, space_person::Model>,
    #[builder(default = HashMap::new())]
    goals: HashMap<Uuid, space_goal::Model>,
    #[builder(default = HashMap::new())]
    agents: HashMap<(Uuid, Uuid), String>,
}

/// Loads live person, goal and agent rows (without locks) for any pending `leave_space` rows.
pub(super) async fn load_leave_projection(
    transaction: &DatabaseTransaction,
    tenant: &str,
    reader: Option<&Caller>,
    rows: &[space_person_request::Model],
) -> Result<LeaveProjectionData, PersonRequestError> {
    let (person_ids, goal_ids, agent_spaces) = collect_leave_ids(rows);
    if person_ids.is_empty() && goal_ids.is_empty() && agent_spaces.is_empty() {
        return Ok(LeaveProjectionData::default());
    }
    let id_strings: Vec<String> = person_ids.into_iter().map(|id| id.to_string()).collect();
    let people = if id_strings.is_empty() {
        HashMap::new()
    } else {
        PersonRepository::builder()
            .connection(transaction)
            .build()
            .by_ids(tenant, &id_strings)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect()
    };
    let goal_list: Vec<Uuid> = goal_ids.into_iter().collect();
    let goals = GoalRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&goal_list)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let spaces: Vec<Uuid> = agent_spaces.into_iter().collect();
    let agents = agent_names_by_space(transaction, tenant, &spaces, reader).await?;
    Ok(LeaveProjectionData {
        people,
        goals,
        agents,
    })
}

fn collect_leave_ids(
    rows: &[space_person_request::Model],
) -> (BTreeSet<Uuid>, BTreeSet<Uuid>, BTreeSet<Uuid>) {
    let mut person_ids = BTreeSet::new();
    let mut goal_ids = BTreeSet::new();
    let mut agent_spaces = BTreeSet::new();
    for row in rows.iter().filter(is_pending_leave) {
        let Some(stored) = row
            .arguments
            .clone()
            .and_then(|raw| serde_json::from_value::<StoredLeave>(raw).ok())
        else {
            continue;
        };
        person_ids.extend(row.waits_on);
        person_ids.extend(stored.recipients.requests);
        person_ids.extend(stored.snapshot.goals.values().copied());
        person_ids.extend(stored.snapshot.requests.keys().copied());
        goal_ids.extend(stored.snapshot.goals.keys().copied());
        if !stored.snapshot.agents.is_empty() {
            agent_spaces.extend(row.space_id);
        }
    }
    (person_ids, goal_ids, agent_spaces)
}

fn is_pending_leave(row: &&space_person_request::Model) -> bool {
    row.status == "pending" && row.operation.as_deref() == Some("leave_space")
}

/// Renders live `ApprovalWords` for a pending `leave_space` Approval from stored IDs.
pub(super) fn pending_leave_words(
    row: &space_person_request::Model,
    space_name: &str,
    data: &LeaveProjectionData,
) -> Result<Option<ApprovalWords>, PersonRequestError> {
    let Some(raw) = row.arguments.clone() else {
        return Ok(None);
    };
    let stored: StoredLeave = serde_json::from_value(raw).map_err(anyhow::Error::from)?;
    let space_id = row_space(&ControlRequest::from(row))?;
    let person_id = row
        .waits_on
        .ok_or_else(|| anyhow::anyhow!("Control Approval has no person"))?;
    let Some(person) = data.people.get(&person_id) else {
        return Ok(None);
    };
    let mut values = render_leave_values((space_id, space_name, person), &stored, data)?;
    let mut action = leave_prompt(space_name);
    let mut sanitizer = TextSanitizer::new();
    clean_control_words(&mut sanitizer, &mut action, &mut values, "the approval");
    Ok(Some(ApprovalWords {
        gate: None,
        action,
        values,
        meanwhile: row.meanwhile.clone(),
        leave_handoffs: leave_handoffs(row),
        server_worded: true,
        server_acted: true,
    }))
}

/// The resolved goal and recipient IDs stored on a `leave_space` Approval.
pub(super) fn leave_handoffs(row: &space_person_request::Model) -> Option<LeaveHandoffs> {
    if row.operation.as_deref() != Some("leave_space") {
        return None;
    }
    let stored: StoredLeave = serde_json::from_value(row.arguments.clone()?).ok()?;
    Some(LeaveHandoffs {
        goals: stored
            .recipients
            .goals
            .into_iter()
            .map(|(goal, person)| (goal.to_string(), person.to_string()))
            .collect(),
        requests: stored.recipients.requests.map(|id| id.to_string()),
    })
}

impl ControlOperation for LeaveSpace {
    fn name(&self) -> &'static str {
        "leave_space"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::LeaveSpace
    }

    fn asks(
        &self,
        space: &str,
        _target: Option<&crate::PersonRequestEntry>,
        _arguments: &Value,
    ) -> String {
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
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        lock_leave_change(write, caller, observed).boxed()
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
            check_space_membership(write.access(), approver, space, WRITE_ROLES, false).await?;
            Ok(CallTarget::Space(space))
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
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        approve_leave(write, approver, row).boxed()
    }
}

async fn resolve_leave(
    write: &Write<'_>,
    ask: ResolveAsk<'_>,
) -> Result<ResolvedAsk, PersonRequestError> {
    let recipients: LeaveRecipients = parse(ask.arguments.clone())?;
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let person_id = require_stored_id(&ask.approver.person_id)?;
    let person = read_person(transaction, tenant, person_id).await?;
    let member = read_member(transaction, ask.space()?, person_id)
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    keep_an_owner(transaction, tenant, &member, None).await?;
    let resolved =
        resolve_leave_recipients(transaction, ask.approver, &member, &recipients).await?;
    let names = (person.name.clone(), ask.space_name.to_owned());
    let preview = leave_preview(write, ask.approver, &member, names, &resolved).await?;
    let snapshot = capture_leave_snapshot(&preview)?;
    let named_requests = match resolved.requests {
        Some(id) if !snapshot.requests.contains_key(&id) => {
            Some(read_person(transaction, tenant, id).await?)
        }
        _ => None,
    };
    let values = leave_approval_values(&person, preview, named_requests.as_ref());
    let stored = StoredLeave {
        recipients: resolved,
        snapshot,
    };
    Ok(ResolvedAsk::builder()
        .prompt(leave_prompt(ask.space_name))
        .values(values)
        .subject(None)
        .arguments(serde_json::to_value(stored).map_err(anyhow::Error::from)?)
        .removed(TextSanitizer::new())
        .build())
}

async fn approve_leave(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let stored: StoredLeave = serde_json::from_value(row.arguments.clone().unwrap_or_default())
        .map_err(anyhow::Error::from)?;
    let space = row_space(row)?.to_string();
    let (target, account, space_name) =
        lock_and_validate_leave(write, approver, &space, &stored.recipients).await?;
    let names = (account.name.clone(), space_name.clone());
    let preview = leave_preview(write, approver, &target, names, &stored.recipients).await?;
    let actual = capture_leave_snapshot(&preview)?;
    if stored.snapshot != actual {
        let detail = message!(
            messages,
            "request-leave-preview-changed",
            space = MessageValue::Text(space_name)
        );
        return Err(PersonRequestError::LeavePreviewChanged {
            detail,
            preview: leave_preview_messages(&preview),
        });
    }
    let named_requests = match stored.recipients.requests {
        Some(id) if !actual.requests.contains_key(&id) => {
            Some(read_person(write.transaction(), &approver.tenant_id, id).await?)
        }
        _ => None,
    };
    let mut approved_values = leave_approval_values(&account, preview, named_requests.as_ref());
    let mut prompt = leave_prompt(&space_name);
    let mut sanitizer = TextSanitizer::new();
    clean_control_words(
        &mut sanitizer,
        &mut prompt,
        &mut approved_values,
        "the approval",
    );
    let stored_row = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&row.id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let mut active = stored_row.into_active_model();
    active.prompt = Set(Some(prompt));
    active.values = Set(Some(
        serde_json::to_value(approved_values).map_err(anyhow::Error::from)?,
    ));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    apply_leave_member(write, approver, target, stored.recipients).await?;
    Ok(())
}

fn render_leave_values(
    (space_id, space_name, person): (Uuid, &str, &space_person::Model),
    stored: &StoredLeave,
    data: &LeaveProjectionData,
) -> Result<Vec<ApprovalValue>, PersonRequestError> {
    let mut values = leave_base_values(person, space_name);
    for (goal_id, recipient_id) in &stored.snapshot.goals {
        let goal = data
            .goals
            .get(goal_id)
            .filter(|goal| goal.space_id == space_id);
        if let (Some(goal), Some(recipient)) = (goal, data.people.get(recipient_id)) {
            let key = format_key(KeyKind::Goal, goal.number);
            values.push(leave_goal_value(
                &key,
                &goal.title,
                &recipient.name,
                &recipient.username,
            ));
        }
    }
    for (agent_id, counts) in &stored.snapshot.agents {
        let name = data
            .agents
            .get(&(space_id, *agent_id))
            .cloned()
            .ok_or_else(|| DbErr::Type("Missing agent membership display name".into()))?;
        values.push(leave_agent_value(&name, counts));
    }
    for (recipient_id, count) in &stored.snapshot.requests {
        if let Some(recipient) = data.people.get(recipient_id) {
            values.push(leave_requests_value(
                *count,
                &recipient.name,
                &recipient.username,
            ));
        }
    }
    if let Some(explicit_id) = stored.recipients.requests
        && !stored.snapshot.requests.contains_key(&explicit_id)
        && let Some(recipient) = data.people.get(&explicit_id)
    {
        values.push(leave_requests_value(
            0,
            &recipient.name,
            &recipient.username,
        ));
    }
    if stored.snapshot.requests_withdrawn > 0 {
        values.push(leave_withdrawn_requests_value(
            stored.snapshot.requests_withdrawn,
        ));
    }
    Ok(values)
}

fn capture_leave_snapshot(
    preview: &MemberRemovalPreview,
) -> Result<LeaveSnapshot, PersonRequestError> {
    let mut goals = BTreeMap::new();
    for goal in &preview.goals {
        goals.insert(
            require_stored_id(&goal.goal_id)?,
            require_stored_id(&goal.recipient.id)?,
        );
    }
    let mut requests = BTreeMap::new();
    for group in &preview.requests {
        *requests
            .entry(require_stored_id(&group.recipient.id)?)
            .or_default() += group.count;
    }
    let mut agents = BTreeMap::new();
    for agent in &preview.agents {
        agents.insert(
            require_stored_id(&agent.agent_id)?,
            StoredAgentCounts {
                goals_released: agent.goals_released,
                tasks_canceled: agent.tasks_canceled,
                planned_tasks_returned: agent.planned_tasks_returned,
                requests_withdrawn: agent.requests_withdrawn,
            },
        );
    }
    Ok(LeaveSnapshot {
        goals,
        requests,
        requests_withdrawn: preview.requests_withdrawn,
        agents,
    })
}

fn leave_prompt(space: &str) -> String {
    message!(
        messages,
        "request-leave-prompt",
        space = MessageValue::Text(space.to_owned())
    )
    .english()
}

fn leave_base_values(person: &space_person::Model, space: &str) -> Vec<ApprovalValue> {
    let preview = MemberRemovalPreview::builder()
        .person_name(person.name.clone())
        .space_name(space.to_owned())
        .goals(Vec::new())
        .agents(Vec::new())
        .requests(Vec::new())
        .build();
    let [access, work] = preview.leave_lines();
    vec![
        value(
            message!(messages, "request-leave-label-person").english(),
            person_label(person),
        ),
        value(
            message!(messages, "request-leave-label-access").english(),
            access.english(),
        ),
        value(
            message!(messages, "request-leave-label-work").english(),
            work.english(),
        ),
    ]
}

fn leave_approval_values(
    person: &space_person::Model,
    preview: MemberRemovalPreview,
    named_requests: Option<&space_person::Model>,
) -> Vec<ApprovalValue> {
    let mut values = leave_base_values(person, &preview.space_name);
    for goal in &preview.goals {
        let to = &goal.recipient;
        values.push(leave_goal_value(
            &goal.key,
            &goal.title,
            &to.name,
            &to.username,
        ));
    }
    for agent in &preview.agents {
        let counts = StoredAgentCounts {
            goals_released: agent.goals_released,
            tasks_canceled: agent.tasks_canceled,
            planned_tasks_returned: agent.planned_tasks_returned,
            requests_withdrawn: agent.requests_withdrawn,
        };
        values.push(leave_agent_value(&agent.agent_name, &counts));
    }
    for group in &preview.requests {
        let to = &group.recipient;
        values.push(leave_requests_value(group.count, &to.name, &to.username));
    }
    if let Some(recipient) = named_requests {
        values.push(leave_requests_value(
            0,
            &recipient.name,
            &recipient.username,
        ));
    }
    if preview.requests_withdrawn > 0 {
        values.push(leave_withdrawn_requests_value(preview.requests_withdrawn));
    }
    values
}

fn message_count(value: u64) -> MessageValue {
    MessageValue::Count(i64::try_from(value).unwrap_or(i64::MAX))
}

fn leave_preview_messages(preview: &MemberRemovalPreview) -> Vec<Message> {
    let mut lines = preview.leave_lines().to_vec();
    for goal in &preview.goals {
        let to = &goal.recipient;
        lines.push(message!(
            messages,
            "request-leave-goal-passes",
            title = MessageValue::Text(goal.title.clone()),
            name = MessageValue::Text(to.name.clone()),
            username = MessageValue::Text(to.username.clone())
        ));
    }
    for agent in &preview.agents {
        lines.push(message!(
            messages,
            "request-leave-agent-preview",
            name = MessageValue::Text(agent.agent_name.clone()),
            goals = message_count(agent.goals_released),
            tasks = message_count(agent.tasks_canceled),
            planned = message_count(agent.planned_tasks_returned),
            requests = message_count(agent.requests_withdrawn)
        ));
    }
    for group in &preview.requests {
        let to = &group.recipient;
        lines.push(message!(
            messages,
            "request-leave-requests-pass",
            count = message_count(group.count),
            name = MessageValue::Text(to.name.clone()),
            username = MessageValue::Text(to.username.clone())
        ));
    }
    if preview.requests_withdrawn > 0 {
        lines.push(message!(
            messages,
            "request-leave-requests-withdrawn",
            count = message_count(preview.requests_withdrawn)
        ));
    }
    lines
}

fn leave_goal_value(key: &str, title: &str, name: &str, username: &str) -> ApprovalValue {
    let label = message!(
        messages,
        "request-leave-label-goal",
        key = MessageValue::Text(key.to_owned())
    );
    let text = message!(
        messages,
        "request-leave-goal-passes",
        title = MessageValue::Text(title.to_owned()),
        name = MessageValue::Text(name.to_owned()),
        username = MessageValue::Text(username.to_owned())
    );
    value(label.english(), text.english())
}

fn leave_agent_value(name: &str, counts: &StoredAgentCounts) -> ApprovalValue {
    let label = message!(
        messages,
        "request-leave-label-agent",
        name = MessageValue::Text(name.to_owned())
    );
    let text = message!(
        messages,
        "request-leave-agent-effects",
        goals = message_count(counts.goals_released),
        tasks = message_count(counts.tasks_canceled),
        planned = message_count(counts.planned_tasks_returned),
        requests = message_count(counts.requests_withdrawn)
    );
    value(label.english(), text.english())
}

fn leave_requests_value(count: u64, name: &str, username: &str) -> ApprovalValue {
    let label = message!(messages, "request-leave-label-requests");
    let text = if count > 0 {
        message!(
            messages,
            "request-leave-requests-pass",
            count = message_count(count),
            name = MessageValue::Text(name.to_owned()),
            username = MessageValue::Text(username.to_owned())
        )
    } else {
        message!(
            messages,
            "request-leave-requests-named",
            name = MessageValue::Text(name.to_owned()),
            username = MessageValue::Text(username.to_owned())
        )
    };
    value(label.english(), text.english())
}

fn leave_withdrawn_requests_value(count: u64) -> ApprovalValue {
    let label = message!(messages, "request-leave-label-withdrawn");
    let text = message!(
        messages,
        "request-leave-requests-withdrawn",
        count = message_count(count)
    );
    value(label.english(), text.english())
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

    fn target<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        reader: Option<&'a Caller>,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<crate::PersonRequestEntry>, PersonRequestError>> {
        async move {
            let Some(stored) = stored_member(row) else {
                return Ok(None);
            };
            let (kind, id) = stored
                .agent
                .map_or(("person", stored.person), |id| ("agent", id));
            Ok(Some(crate::PersonRequestEntry {
                kind: kind.into(),
                id: id.to_string(),
                key: None,
                short_link: None,
                path: String::new(),
                title: member_name(transaction, row, reader).await?,
                version: Some(1),
            }))
        }
        .boxed()
    }

    fn operation(&self) -> WriteOperation {
        match self {
            Self::Add => WriteOperation::AddMember,
            Self::Change => WriteOperation::ChangeMember,
            Self::Remove => WriteOperation::RemoveMember,
        }
    }

    fn asks(
        &self,
        space: &str,
        target: Option<&crate::PersonRequestEntry>,
        arguments: &Value,
    ) -> String {
        let member = target.map_or("", |entry| entry.title.as_str());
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
            let space = ask.space()?.to_string();
            let arguments = serde_json::to_value(&stored).map_err(anyhow::Error::from)?;
            self.target_rights(write, ask.approver, Some(&space), &arguments)
                .await?;
            let asked = (&person, &stored, None);
            let (prompt, lines) = self.words(write, &ask, asked).await?;
            let values = lines.into_iter().map(|line| line.value).collect::<Vec<_>>();
            let adds = matches!(self, Self::Add);
            // Adding someone already in the space asks the limits nothing, as the own call doesn't.
            let limited = !adds
                || read_member(write.transaction(), ask.space()?, person.id)
                    .await?
                    .is_none();
            Ok(ResolvedAsk::builder()
                .prompt(prompt)
                .values(values)
                .concerns_person(true)
                .limited(limited)
                .subject(adds.then(|| OwnSubject::Person(person.id.to_string())))
                .arguments(arguments)
                .removed(TextSanitizer::new())
                .build())
        }
        .boxed()
    }

    fn reading<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Option<ChangeReading>, PersonRequestError>> {
        member_reading(*self, write, approver, row).boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        lock_member_change(*self, write, caller, observed).boxed()
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        space: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<crate::CallTarget<'a>, PersonRequestError>> {
        async move {
            let space = space.ok_or(PersonRequestError::NotFound)?;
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
        space: Option<&'a str>,
        arguments: &'a Value,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        async move {
            let space = space.ok_or(PersonRequestError::NotFound)?;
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
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let stored = stored_row(row)?;
            let space = row_space(row)?;
            if matches!(self, Self::Add) {
                let tenant = row.tenant_id.to_string();
                let person = read_person(transaction, &tenant, stored.person).await?;
                if person.removed_at.is_some() {
                    let name = MessageValue::Text(person.name);
                    let words = message!(messages, "work-end-person-left", name = name);
                    return Ok(Verdict::Gone {
                        cause: "request.no_longer_needed",
                        words: crate::StoredReason::coded("work_end.person_left", words),
                    });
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
            if matches!(self, Self::Change) && held.is_none() {
                return Ok(Verdict::Gone {
                    cause: SpaceMemberError::NotFound.code(),
                    words: crate::StoredReason::coded(
                        "work_end.target_gone",
                        message!(messages, "work-end-target-gone"),
                    ),
                });
            }
            // Named as stored, like the Approval's own words.
            let name = member_name(transaction, row, None).await?;
            let space = current_space(transaction, space).await?.0.name;
            let holds = match self {
                Self::Add => change_holds("member", &name, &space, ""),
                Self::Change => change_holds("role", &name, &space, stored.role()?.label()),
                Self::Remove => change_holds("not-member", &name, &space, ""),
            };
            Ok(Verdict::AlreadyHolds(holds))
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        // Each is boxed alone: one body for all three stacks their frames on the decision path.
        match self {
            Self::Add => approve_addition(write, approver, row).boxed(),
            Self::Change => approve_role_change(write, approver, row).boxed(),
            Self::Remove => approve_removal(write, approver, row).boxed(),
        }
    }
}

impl MemberChange {
    /// The change as its Approval words it now; `approval` is that request once it exists.
    async fn words(
        self,
        write: &Write<'_>,
        ask: &ResolveAsk<'_>,
        (person, stored, approval): (&space_person::Model, &StoredMember, Option<Uuid>),
    ) -> Result<(String, Vec<ReadingLine>), PersonRequestError> {
        match self {
            Self::Add => Ok(addition_words(ask, person, stored.role()?)),
            Self::Change => role_change_words(write, ask, (person, stored, approval)).await,
            Self::Remove => removal_words(write, ask, (person, approval)).await,
        }
    }

    fn title(self, (name, space): (&str, &str), role: Option<SpaceRole>) -> String {
        let role = role.map(a_role).unwrap_or_default();
        match self {
            Self::Add => format!("Add {name} to {space} as {role}"),
            Self::Change => format!("Make {name} {role} of {space}"),
            Self::Remove => format!("Remove {name} from {space}"),
        }
    }
}

/// Words the change as it would be made now; a stored name may since be another's.
async fn member_reading(
    change: MemberChange,
    write: &Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
) -> Result<Option<ChangeReading>, PersonRequestError> {
    let stored = stored_row(row)?;
    let space = row_space(row)?;
    let transaction = write.transaction();
    let space_name = current_space(transaction, space).await?.0.name;
    let person = read_person(transaction, &approver.tenant_id, stored.person).await?;
    let ask = ResolveAsk::builder()
        .tenant_kind(approver.tenant_kind)
        .space(Some(space))
        .space_name(space_name.as_str())
        .approver(approver)
        .arguments(serde_json::Map::new())
        .build();
    let asked = (&person, &stored, Some(row.id));
    let (action, lines) = change.words(write, &ask, asked).await?;
    Ok(Some(
        ChangeReading::builder().action(action).lines(lines).build(),
    ))
}

async fn approve_addition(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let stored = stored_row(row)?;
    let (space, person) = (row_space(row)?.to_string(), stored.person.to_string());
    add_member(write, approver, (&space, &person), stored.role()?).await?;
    Ok(())
}

async fn approve_role_change(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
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
        change_agent_role(write, approver, &space, target, (role, true)).await?;
    } else {
        let target = (person.as_str(), Some(stored.person));
        let empty = BTreeMap::new();
        change_member_role(write, approver, &space, target, (role, true, &empty)).await?;
    }
    Ok(())
}

async fn approve_removal(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let person = stored_row(row)?.person;
    let (space, id) = (row_space(row)?.to_string(), person.to_string());
    let target = (id.as_str(), Some(person));
    let confirmed = RemovalConfirmation::Confirmed;
    let recipients = LeaveRecipients::default();
    remove_member(write, approver, &space, target, (confirmed, &recipients)).await?;
    Ok(())
}

async fn refer_addition(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
) -> Result<(space_person::Model, StoredMember), PersonRequestError> {
    let asked: AskedAdd = parse(ask.arguments.clone())?;
    let person = reference("person", &asked.person)?;
    let space = ask.space()?.to_string();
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

pub(super) async fn resolve_member_ids(
    handle: OperationHandle<'_>,
    approver: &Caller,
    space: Uuid,
    operation: &str,
    arguments: serde_json::Map<String, Value>,
) -> Result<(Uuid, Option<Uuid>), PersonRequestError> {
    let space_str = space.to_string();
    let found = check_space_membership(
        OperationAccess::Read(handle),
        approver,
        &space_str,
        READ_ROLES,
        false,
    )
    .await?;
    if !matches!(found.role, SpaceRole::Owner | SpaceRole::Admin) {
        return Err(role_required(SpaceRole::Admin, found.space.name));
    }
    let tx = handle.transaction();
    let tenant = &approver.tenant_id;
    let stored = match operation {
        "change_member" => {
            let asked: AskedChange = parse(arguments)?;
            let (person, agent) = match &asked.sponsor {
                None => (
                    find_person(tx, tenant, reference("member", &asked.member)?)
                        .await?
                        .id,
                    None,
                ),
                Some(sponsor) => {
                    let target = AgentMemberTarget::builder()
                        .agent(reference("member", &asked.member)?)
                        .sponsor(reference("sponsor", sponsor)?)
                        .build();
                    let sponsor = find_person(tx, tenant, target.sponsor).await?;
                    let member = find_agent_member(tx, space, sponsor.id, target).await?;
                    (sponsor.id, member.agent_id)
                }
            };
            StoredMember {
                person,
                agent,
                role: Some(asked.role),
            }
        }
        "remove_member" => {
            let asked: AskedRemoval = parse(arguments)?;
            StoredMember {
                person: find_person(tx, tenant, reference("member", &asked.member)?)
                    .await?
                    .id,
                agent: None,
                role: None,
            }
        }
        _ => return Err(anyhow::anyhow!("Not a member-change approval: {operation}").into()),
    };
    check_over(tx, &found, &stored).await?;
    Ok((stored.person, stored.agent))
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
            let member = find_agent_member(transaction, ask.space()?, sponsor.id, target).await?;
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
    if person.id.to_string() == ask.approver.person_id {
        refuse_leaving_held(write, ask.space()?).await?;
    }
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
) -> (String, Vec<ReadingLine>) {
    let (name, space) = (&person.name, ask.space_name);
    let prompt = MemberChange::Add.title((name, space), Some(role));
    let values = vec![
        ReadingLine::stated("Person", person_label(person)),
        ReadingLine::stated("Role", role.label()),
    ];
    (prompt, values)
}

async fn role_change_words(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    (person, stored, approval): (&space_person::Model, &StoredMember, Option<Uuid>),
) -> Result<(String, Vec<ReadingLine>), PersonRequestError> {
    let role = stored.role()?;
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let (name, label, held, effects) = match stored.agent {
        Some(agent) => {
            let member = read_agent(transaction, ask.space()?, (person.id, agent))
                .await?
                .ok_or(SpaceMemberError::NotFound)?;
            let sponsor_role = active_sponsor_role(transaction, ask.space()?, person.id).await?;
            check_agent_role_cap(role, sponsor_role)?;
            let agent_name = member.agent_name.as_deref().unwrap_or_default();
            let effects = if role == SpaceRole::Viewer && member.own_role != role.as_str() {
                vec![lowered_agent_line(write, ask, (agent, agent_name, approval)).await?]
            } else {
                Vec::new()
            };
            let name = qualified_agent_name(agent_name, Some(&person.name));
            let label = ReadingLine::stated("Agent", name.clone());
            (name, label, member.own_role, effects)
        }
        None => {
            let member = read_member(transaction, ask.space()?, person.id)
                .await?
                .ok_or(SpaceMemberError::NotFound)?;
            keep_an_owner(transaction, tenant, &member, Some(role)).await?;
            let lowers = role == SpaceRole::Viewer && member.own_role != role.as_str();
            let effects = if lowers {
                let names = (person.name.clone(), ask.space_name.to_owned());
                let membership = (AgentMembershipEffect::Keep, None, approval);
                let preview =
                    removal_preview(write, ask.approver, &member, names, membership).await?;
                effect_lines(preview, "")
            } else {
                Vec::new()
            };
            let label = ReadingLine::stated("Person", person_label(person));
            (person.name.clone(), label, member.own_role, effects)
        }
    };
    let prompt = MemberChange::Change.title((&name, ask.space_name), Some(role));
    let held = SpaceRole::try_from(held.as_str()).map_err(anyhow::Error::from)?;
    let change = format!("{} → {}", held.label(), role.label());
    let mut lines = vec![label, ReadingLine::stated("Role", change)];
    lines.extend(effects);
    Ok((prompt, lines))
}

/// What making an agent a Viewer takes from it in the space, counted as `change_agent_role` ends it.
async fn lowered_agent_line(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    (agent, name, approval): (Uuid, &str, Option<Uuid>),
) -> Result<ReadingLine, PersonRequestError> {
    let limit = write.state().settings().core.texts.reason;
    let input = AgentDepartureInput::builder()
        .agent_id(agent.to_string())
        .space_id(Some(ask.space()?.to_string()))
        .cause("agent_role_changed")
        .reason(agent_work_reason(name, Some(ask.space_name), limit))
        .actor_id(Some(ask.approver.person_id.clone()))
        .now(write.now_millis()?)
        .membership(AgentMembershipEffect::Keep)
        .build();
    let tenant = &ask.approver.tenant_id;
    let now = write.pick_now().await?;
    let effects = preview_departure(write.transaction(), tenant, &input, (approval, now))
        .await
        .map_err(anyhow::Error::from)?;
    let preview = AgentRemovalPreview {
        agent_id: input.agent_id,
        agent_name: name.to_owned(),
        goals_released: effects.released_goals,
        tasks_canceled: effects.working_tasks,
        planned_tasks_returned: effects.planned_assignments,
        requests_withdrawn: effects.requests,
        canceled_tasks: Vec::new(),
        returned_tasks: Vec::new(),
        withdrawn_requests: Vec::new(),
    };
    Ok(departing_agent_line(preview, ""))
}

/// Removing yourself is leaving, which a hold refuses though it lets a removal through.
async fn refuse_leaving_held(write: &Write<'_>, space: Uuid) -> Result<(), PersonRequestError> {
    let transaction = write.transaction();
    let (space, _) = current_space(transaction, space).await?;
    if let Some(hold) = space_hold_at(transaction, &space).await? {
        return Err(hold.refusal(&write.state().settings().catalogs).into());
    }
    Ok(())
}

async fn removal_words(
    write: &Write<'_>,
    ask: &ResolveAsk<'_>,
    (person, approval): (&space_person::Model, Option<Uuid>),
) -> Result<(String, Vec<ReadingLine>), PersonRequestError> {
    let transaction = write.transaction();
    let tenant = &ask.approver.tenant_id;
    let member = read_member(transaction, ask.space()?, person.id)
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    keep_an_owner(transaction, tenant, &member, None).await?;
    let lead = (person.id.to_string() != ask.approver.person_id)
        .then(|| require_stored_id(&ask.approver.person_id))
        .transpose()?;
    let names = (person.name.clone(), ask.space_name.to_owned());
    let membership = (AgentMembershipEffect::Remove, lead, approval);
    let preview = removal_preview(write, ask.approver, &member, names, membership).await?;
    let lines = departure_reading(person, preview);
    let prompt = MemberChange::Remove.title((&person.name, ask.space_name), None);
    Ok((prompt, lines))
}

fn departure_reading(
    person: &space_person::Model,
    preview: MemberRemovalPreview,
) -> Vec<ReadingLine> {
    let [access, work] = preview.departure_lines();
    let mut lines = vec![
        ReadingLine::stated("Person", person_label(person)),
        ReadingLine::stated("Access", access.english()),
        ReadingLine::stated("Work", work.english()),
    ];
    lines.extend(effect_lines(preview, " leaves"));
    lines
}

/// Whom the request's change is about; none where its operation names no member.
pub(super) fn stored_member(row: &ControlRequest) -> Option<StoredMember> {
    row.arguments
        .as_ref()
        .and_then(|arguments| stored_value(arguments).ok())
}

/// The member as the change's words name them: `reader` as this caller reads them, none as stored.
pub(super) async fn member_name(
    transaction: &DatabaseTransaction,
    row: &ControlRequest,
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
    observed: &ControlRequest,
) -> Result<(), PersonRequestError> {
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
    observed: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let stored = stored_row(observed)?;
    lock_member_with(change, write, caller, observed, stored).await
}

async fn lock_member_with(
    change: MemberChange,
    write: &Write<'_>,
    caller: &Caller,
    observed: &ControlRequest,
    stored: StoredMember,
) -> Result<(), PersonRequestError> {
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
        lock_member_work(write, observed, (&stored, change)).await?;
    }
    lock_request_and_space(write, space, observed.id).await?;
    Ok(())
}

async fn lock_member_work(
    write: &Write<'_>,
    observed: &ControlRequest,
    (stored, change): (&StoredMember, MemberChange),
) -> Result<(), PersonRequestError> {
    let transaction = write.transaction();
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
    let person = (stored.person, &[observed.id][..], owned.as_slice());
    lock_sponsor_work(write, (&spaces, &agents), &ended, person, |_, _| true).await?;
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
    check_over(write.transaction(), &found, stored).await
}

async fn check_over(
    tx: &DatabaseTransaction,
    found: &AuthorizedSpace,
    stored: &StoredMember,
) -> Result<(), PersonRequestError> {
    let held = match stored.agent {
        None => read_member(tx, found.space.id, stored.person)
            .await?
            .map(|member| SpaceRole::try_from(member.own_role.as_str()))
            .transpose()
            .map_err(anyhow::Error::from)?,
        Some(_) => None,
    };
    let wanted = stored.role.filter(|_| stored.agent.is_none());
    if !may_change_role(found.role, held, wanted) {
        return Err(role_required(SpaceRole::Owner, found.space.name.clone()));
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

pub(super) async fn find_person(
    transaction: &DatabaseTransaction,
    tenant: &str,
    reference: &str,
) -> Result<space_person::Model, PersonRequestError> {
    let people = PersonRepository::builder().connection(transaction).build();
    // An ID that finds nothing is not tried as a name.
    let found = match Reference::parse(reference) {
        Reference::Id(id) => people.by_id(tenant, &id.to_string()).await?,
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => people.active_by_username(tenant, name).await?,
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

fn stored_row(row: &ControlRequest) -> Result<StoredMember, PersonRequestError> {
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
fn effect_lines(preview: MemberRemovalPreview, agent_verb: &str) -> Vec<ReadingLine> {
    let goals = preview.goals.into_iter().map(|goal| {
        let to = goal.recipient;
        let line = format!("{} passes to {} (@{}).", goal.title, to.name, to.username);
        // Who takes the Goal is agreed to; its title may be edited meanwhile.
        let takes = format!("{} {} {} (@{})", goal.goal_id, to.id, to.name, to.username);
        ReadingLine::counted(format!("Goal {}", goal.key), line, [(takes, 1)])
    });
    let agents = preview
        .agents
        .into_iter()
        .map(|agent| departing_agent_line(agent, agent_verb));
    let requests = preview.requests.into_iter().map(|group| {
        let to = group.recipient;
        let line = format!("{} pass to {} (@{}).", group.count, to.name, to.username);
        let passing = [(
            format!("{} {} (@{})", to.id, to.name, to.username),
            group.count,
        )];
        ReadingLine::counted("Open requests", line, passing)
    });
    let withdrawn = (preview.requests_withdrawn > 0).then(|| {
        let value = leave_withdrawn_requests_value(preview.requests_withdrawn);
        let count = [("withdrawn", preview.requests_withdrawn)];
        ReadingLine::counted(value.name, value.value, count)
    });
    goals
        .chain(agents)
        .chain(requests)
        .chain(withdrawn)
        .collect()
}

/// A departing agent's counts as a line; `verb` follows its name.
pub fn departing_agent_line(agent: AgentRemovalPreview, verb: &str) -> ReadingLine {
    let mut effects = format!(
        "{} goals released, {} tasks canceled, {} planned tasks returned, {} requests withdrawn.",
        agent.goals_released,
        agent.tasks_canceled,
        agent.planned_tasks_returned,
        agent.requests_withdrawn
    );
    for (label, keys) in [
        ("Canceled", &agent.canceled_tasks),
        ("Returned", &agent.returned_tasks),
        ("Withdrawn", &agent.withdrawn_requests),
    ] {
        for key in keys {
            effects.push_str(&format!("\n{label}: {}", key.key));
            if !key.title.is_empty() {
                effects.push_str(&format!(" {}", key.title));
            }
        }
    }
    let counts = [
        ("", 1),
        ("goals", agent.goals_released),
        ("tasks", agent.tasks_canceled),
        ("planned", agent.planned_tasks_returned),
        ("requests", agent.requests_withdrawn),
    ]
    .map(|(what, count)| (format!("{} {what}", agent.agent_id), count));
    let name = format!("Agent {}{verb}", agent.agent_name);
    ReadingLine::counted(name, effects, counts)
}
