use std::collections::{BTreeMap, BTreeSet};

use lorebay_messages::{Catalogs, Message, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, Set, Unchanged};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_members::{
    check_agent_name, lock_held_request, lock_join_waiters, open_host_request, prepare_held_join,
};
use super::stored::{require_stored_id, stored_time};
use crate::entitlements::host_reason_values;
use crate::entity::{agent_org_join, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    AgentApprovalRepository, AgentOrgJoinRepository, PersonRepository, PersonRequestRepository,
};
use crate::{
    AGENT_JOINED, AgentIdentity, AgentMembershipError, Caller, HeldJoin, LibrarySettings,
    SpaceAccessError, Write, WriteOperation, lock_tenant_for_write, messages,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgAdmissionInput {
    pub agent: AgentIdentity,
    pub held: Option<HeldJoin>,
    pub graph_changed: bool,
    pub now: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgAdmission {
    /// This call stored a new admission, including a held one.
    #[builder(default = false)]
    pub created: bool,
    pub state: String,
    pub status: Option<String>,
    pub request: Option<String>,
    pub destination: Option<String>,
}

pub async fn admit_org_agent(
    write: &mut Write<'_>,
    caller: &Caller,
    input: OrgAdmissionInput,
) -> Result<OrgAdmission, AgentMembershipError> {
    check_agent_name(&input.agent.name).map_err(anyhow::Error::from)?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let agent = require_stored_id(&input.agent.id)?;
    let existing = AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build()
        .for_agents(tenant, &[agent])
        .await?
        .pop();
    if let Some(row) = existing.as_ref().filter(|row| row.state != "declined") {
        if input.graph_changed {
            write.record(
                WriteOperation::JoinOrg,
                &caller.tenant_id,
                vec![object_refs("agent", agent, None)],
            );
        } else {
            write.finish_without_record();
        }
        return org_admission(
            write.transaction(),
            write.state().settings(),
            row,
            &input.agent.name,
        )
        .await;
    }
    let prepared = prepare_held_join(write, caller, None, agent, input.held.as_ref()).await?;
    let waiters: Vec<_> = prepared
        .iter()
        .map(|(_, person, _)| person.to_string())
        .collect();
    lock_join_waiters(write.transaction(), caller, &waiters).await?;
    let held = lock_held_request(write, agent, prepared).await?;
    let name = input.agent.name.clone();
    let row = save_org_join(write, caller, input, (existing, held)).await?;
    let mut admission =
        org_admission(write.transaction(), write.state().settings(), &row, &name).await?;
    admission.created = true;
    Ok(admission)
}

pub async fn read_org_admission(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    tenant: &str,
    agent: &AgentIdentity,
) -> Result<Option<OrgAdmission>, AgentMembershipError> {
    let row = AgentOrgJoinRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(require_stored_id(tenant)?, &[require_stored_id(&agent.id)?])
        .await?
        .pop();
    match row {
        Some(row) => org_admission(transaction, settings, &row, &agent.name)
            .await
            .map(Some),
        None => Ok(None),
    }
}

pub(super) async fn org_join_for_caller(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<Option<agent_org_join::Model>> {
    let Some(agent) = caller.agent_id() else {
        return Ok(None);
    };
    Ok(AgentOrgJoinRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(require_stored_id(&caller.tenant_id)?, &[agent])
        .await?
        .pop())
}

pub(super) async fn org_waiting_line(
    transaction: &DatabaseTransaction,
    catalogs: &Catalogs,
    row: &agent_org_join::Model,
    agent: &str,
) -> Result<Message, AgentMembershipError> {
    if let Some((code, values)) = row.reason_code.as_deref().zip(
        row.reason_values
            .as_ref()
            .and_then(serde_json::Value::as_object),
    ) {
        return Ok(catalogs.stored(code, values));
    }
    let request = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&row.request_id.into_iter().collect::<Vec<_>>())
        .await?
        .pop()
        .ok_or(AgentMembershipError::NotFound)?;
    let waiter = match request.waits_on {
        Some(person) => PersonRepository::builder()
            .connection(transaction)
            .build()
            .by_id(&row.tenant_id.to_string(), &person.to_string())
            .await?
            .map(|row| row.name)
            .unwrap_or_default(),
        None => String::new(),
    };
    Ok(message!(
        messages,
        "agent-join-waiting",
        agent = Value::Text(agent.into()),
        waiters = Value::Text(waiter)
    ))
}

pub(super) async fn withdraw_org_joins(
    write: &mut Write<'_>,
    request: Uuid,
    now: DateTimeWithTimeZone,
) -> Result<bool, sea_orm::DbErr> {
    let repo = AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build();
    let rows = repo.pending_for_requests(&[request]).await?;
    let attached = !rows.is_empty();
    if attached {
        repo.update_pending(
            &[request],
            agent_org_join::ActiveModel {
                state: Set("declined".into()),
                updated_at: Set(now),
                ..Default::default()
            },
        )
        .await?;
    }
    Ok(attached)
}

pub(super) async fn host_requests_with_pending_joins(
    transaction: &DatabaseTransaction,
    requests: &[Uuid],
) -> Result<BTreeSet<Uuid>, sea_orm::DbErr> {
    let approvals = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .live_for_requests(requests)
        .await?;
    let org = AgentOrgJoinRepository::builder()
        .connection(transaction)
        .build()
        .pending_for_requests(requests)
        .await?;
    Ok(approvals
        .iter()
        .filter(|row| row.state == "pending")
        .map(|row| row.request_id)
        .chain(org.iter().filter_map(|row| row.request_id))
        .collect())
}
type PreparedHold = Option<(HeldJoin, Uuid, Option<space_person_request::Model>)>;

async fn save_org_join(
    write: &mut Write<'_>,
    caller: &Caller,
    input: OrgAdmissionInput,
    (existing, held): (Option<agent_org_join::Model>, PreparedHold),
) -> Result<agent_org_join::Model, AgentMembershipError> {
    let time = stored_time(input.now)?;
    let (request, reason_code, reason_values) =
        org_hold(write, caller, &input.agent, (held, time)).await?;
    let state = if request.is_some() {
        "pending"
    } else {
        "admitted"
    };
    let agent = require_stored_id(&input.agent.id)?;
    let row = agent_org_join::ActiveModel {
        id: existing
            .as_ref()
            .map_or_else(|| Set(Uuid::now_v7()), |row| Unchanged(row.id)),
        tenant_id: Set(require_stored_id(&caller.tenant_id)?),
        agent_id: Set(agent),
        state: Set(state.into()),
        request_id: Set(request),
        reason_code: Set(reason_code),
        reason_values: Set(reason_values),
        created_at: Set(existing.as_ref().map_or(time, |row| row.created_at)),
        updated_at: Set(time),
    };
    let repo = AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build();
    let saved = if existing.is_some() {
        repo.update(row).await?
    } else {
        repo.insert(row).await?
    };
    write.record_kind_metadata(
        WriteOperation::JoinOrg,
        AGENT_JOINED,
        &caller.tenant_id,
        (
            vec![object_refs("agent", agent, None)],
            BTreeMap::from([("state".into(), serde_json::json!(state))]),
        ),
    );
    Ok(saved)
}

async fn org_hold(
    write: &mut Write<'_>,
    caller: &Caller,
    agent: &AgentIdentity,
    (held, time): (PreparedHold, DateTimeWithTimeZone),
) -> Result<(Option<Uuid>, Option<String>, Option<serde_json::Value>), AgentMembershipError> {
    let Some((held, waiter, existing)) = held else {
        return Ok((None, None, None));
    };
    let request = match existing {
        Some(row) => row.id,
        None => {
            open_host_request(
                write,
                caller,
                agent,
                (require_stored_id(&agent.id)?, waiter),
                (held.kind.clone(), time),
            )
            .await?
        }
    };
    let values = host_reason_values(&write.state().settings().catalogs, held.code, &held.line);
    Ok((
        Some(request),
        Some(held.code.to_owned()),
        values.map(serde_json::Value::Object),
    ))
}

async fn org_admission(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    row: &agent_org_join::Model,
    agent: &str,
) -> Result<OrgAdmission, AgentMembershipError> {
    let pending = row.state == "pending";
    let status = if pending {
        Some(
            org_waiting_line(transaction, &settings.catalogs, row, agent)
                .await?
                .english()
                .to_owned(),
        )
    } else {
        None
    };
    let destination = if let Some(request) = row.request_id.filter(|_| pending) {
        Some(
            super::agent_members::agent_join_destination(
                transaction,
                &settings.web_base,
                &row.tenant_id.to_string(),
                &request.to_string(),
            )
            .await?,
        )
    } else {
        None
    };
    Ok(OrgAdmission {
        created: false,
        state: row.state.clone(),
        status,
        request: row.request_id.filter(|_| pending).map(|id| id.to_string()),
        destination,
    })
}
