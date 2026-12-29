use std::collections::BTreeSet;

use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::person_request_withdraw::JOIN_WITHDRAWN_CAUSE;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{agent_org_join, member, space_agent_approval, space_person_request};
use crate::repository::{
    AgentApprovalRepository, AgentOrgJoinRepository, MemberRepository, PersonRequestRepository,
};
use crate::{Write, WriteOperation};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct JoinLeadPass {
    pub(super) lead_id: Uuid,
    pub(super) duplicate_successor: bool,
    pub(super) successor: Option<Uuid>,
    pub(super) recipient: Option<Uuid>,
    pub(super) waiter: Option<Uuid>,
    pub(super) admits: bool,
}

pub(crate) async fn withdraw_host_joins(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    cause: &str,
) -> anyhow::Result<()> {
    let person_id = require_stored_id(person)?;
    let mut parents = locked_host_joins(write.transaction(), tenant, person_id).await?;
    parents.retain(|row| row.status == "pending" && row.waits_on == Some(person_id));
    let ids: Vec<_> = parents.iter().map(|row| row.id).collect();
    let repo = AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build();
    let org_requests: BTreeSet<_> = repo
        .pending_for_requests(&ids)
        .await?
        .iter()
        .filter_map(|row| row.request_id)
        .collect();
    repo.update_pending(
        &ids,
        agent_org_join::ActiveModel {
            state: Set("declined".into()),
            updated_at: Set(stored_time(super::time::now_millis()?)?),
            ..Default::default()
        },
    )
    .await?;
    for parent in parents {
        let has_org_join = org_requests.contains(&parent.id);
        withdraw_host_join_parent(write, tenant, &parent, (person_id, has_org_join), cause).await?;
    }
    Ok(())
}

async fn withdraw_host_join_parent(
    write: &mut Write<'_>,
    tenant: &str,
    parent: &space_person_request::Model,
    (person, has_org_join): (Uuid, bool),
    cause: &str,
) -> anyhow::Result<()> {
    if parent.status != "pending" || parent.waits_on != Some(person) {
        return Ok(());
    }
    let approvals = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .live_in_request(parent.id)
        .await?;
    let matching = matching_host_approvals(approvals, person, &BTreeSet::new());
    let pending_members = pending_host_members(write.transaction(), &matching).await?;
    if pending_members.is_empty() && !has_org_join {
        return Ok(());
    }
    let now = super::time::now_millis()?;
    let actor = write
        .caller()
        .map(|caller| require_stored_id(caller.person_id()))
        .transpose()?;
    withdraw_host_join_records(
        write,
        tenant,
        parent,
        (&matching, &pending_members),
        (actor, cause, now),
    )
    .await
}

fn matching_host_approvals(
    approvals: Vec<space_agent_approval::Model>,
    person: Uuid,
    ended_members: &BTreeSet<Uuid>,
) -> Vec<space_agent_approval::Model> {
    approvals
        .into_iter()
        .filter(|row| {
            row.person_id == person
                && row.origin == "host"
                && row.state == "pending"
                && !ended_members.contains(&row.member_id)
        })
        .collect()
}

async fn pending_host_members(
    transaction: &DatabaseTransaction,
    matching: &[space_agent_approval::Model],
) -> anyhow::Result<Vec<Uuid>> {
    let member_ids: Vec<_> = matching
        .iter()
        .map(|row| row.member_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&member_ids)
        .await?
        .into_iter()
        .filter(|row| row.state == "pending")
        .map(|row| row.id)
        .collect())
}

pub(crate) async fn plan_host_join_withdrawals(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: Uuid,
    (ended_members, already_withdrawn): (&BTreeSet<Uuid>, &BTreeSet<Uuid>),
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let mut parents = host_join_candidates(transaction, tenant, person).await?;
    parents.retain(|row| !already_withdrawn.contains(&row.id));
    if parents.is_empty() {
        return Ok(parents);
    }
    let approvals = AgentApprovalRepository::builder()
        .connection(transaction)
        .build();
    let parent_ids: Vec<_> = parents.iter().map(|row| row.id).collect();
    let matching = matching_host_approvals(
        approvals.live_for_requests(&parent_ids).await?,
        person,
        ended_members,
    );
    let members = pending_host_members(transaction, &matching).await?;
    let org_rows = crate::repository::AgentOrgJoinRepository::builder()
        .connection(transaction)
        .build()
        .pending_for_requests(&parent_ids)
        .await?;
    if members.is_empty() && org_rows.is_empty() {
        return Ok(Vec::new());
    }
    let pending_members: BTreeSet<_> = members.iter().copied().collect();
    let selected_parents: BTreeSet<_> = matching
        .iter()
        .filter(|row| pending_members.contains(&row.member_id))
        .map(|row| row.request_id)
        .chain(org_rows.iter().filter_map(|row| row.request_id))
        .collect();
    parents.retain(|row| selected_parents.contains(&row.id));
    let sibling_ids: Vec<_> = approvals
        .for_members(&members)
        .await?
        .into_iter()
        .filter(|row| row.state == "pending")
        .map(|row| row.request_id)
        .filter(|id| !selected_parents.contains(id) && !already_withdrawn.contains(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    parents.extend(
        requests
            .by_ids(&sibling_ids)
            .await?
            .into_iter()
            .filter(|row| row.status == "pending" && row.kind == "agent_join"),
    );
    Ok(parents)
}

async fn withdraw_host_join_records(
    write: &mut Write<'_>,
    tenant: &str,
    parent: &space_person_request::Model,
    (matching, pending_members): (&[space_agent_approval::Model], &[Uuid]),
    (actor, cause, now): (Option<Uuid>, &str, i64),
) -> anyhow::Result<()> {
    let fixed_now = stored_time(now)?;
    for row in matching {
        let mut active = row.clone().into_active_model();
        active.state = Set("withdrawn".into());
        active.decided_by = Set(actor);
        active.decided_at = Set(Some(fixed_now));
        active.updated_at = Set(fixed_now);
        AgentApprovalRepository::builder()
            .connection(write.transaction())
            .build()
            .update(active)
            .await?;
    }
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw(&[parent.id], actor, now, (cause, None))
        .await?;
    if !pending_members.is_empty() {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .end_agents_with_cause(pending_members, (JOIN_WITHDRAWN_CAUSE, false), None, now)
            .await?;
    }
    let mut closed = parent.clone();
    closed.status = "withdrawn".into();
    closed.cause = Some(cause.into());
    let (refs, mut metadata) = super::request_decide::event_parts(&closed, "pending");
    metadata.insert("cause".into(), json!(cause));
    metadata.insert("recipients".into(), json!([]));
    write.record_kind_metadata(
        WriteOperation::WithdrawPersonRequest,
        crate::REQUEST_WITHDRAWN,
        tenant,
        (refs, metadata),
    );
    let now_utc = chrono::DateTime::from_timestamp_millis(now)
        .ok_or_else(|| anyhow::anyhow!("Invalid departure timestamp"))?;
    super::request_decide::close_sibling_join_requests(
        write,
        (tenant, actor, Some(cause)),
        parent.id,
        pending_members,
        now_utc,
    )
    .await?;
    Ok(())
}

pub(super) async fn pass_join_lead(
    write: &mut Write<'_>,
    parent: &space_person_request::Model,
    person: Uuid,
    roster: &[member::Model],
    rows: &[space_agent_approval::Model],
) -> anyhow::Result<Option<(Option<Uuid>, Option<Uuid>)>> {
    let Some(plan) = plan_join_lead_pass(rows, person, roster) else {
        return Ok(None);
    };
    let repo = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build();
    let lead = rows
        .iter()
        .find(|row| row.id == plan.lead_id)
        .ok_or_else(|| anyhow::anyhow!("Lead approval is missing"))?;
    if plan.duplicate_successor {
        repo.delete(lead.id).await?;
    } else if let Some(successor) = plan.successor {
        let mut row = lead.clone().into_active_model();
        row.person_id = Set(successor);
        row.updated_at = Set(stored_time(super::time::now_millis()?)?);
        repo.update(row).await?;
    }
    if plan.admits {
        let current: Vec<_> = rows
            .iter()
            .filter(|row| row.id != plan.lead_id)
            .cloned()
            .collect();
        finish_join(write, parent, &current).await?;
        return Ok(None);
    }
    Ok(Some((plan.recipient, plan.waiter)))
}

async fn finish_join(
    write: &mut Write<'_>,
    parent: &space_person_request::Model,
    decisions: &[space_agent_approval::Model],
) -> anyhow::Result<()> {
    let decider = decisions
        .iter()
        .find_map(|row| row.decided_by)
        .ok_or_else(|| anyhow::anyhow!("an admitted join needs its actual approval"))?;
    let decision_id = Uuid::now_v7();
    let now = stored_time(super::time::now_millis()?)?;
    let mut request = parent.clone().into_active_model();
    request.status = Set("resolved".into());
    request.waits_on = Set(None);
    request.decided_by = Set(Some(decider));
    request.decided_at = Set(Some(now));
    request.decision_id = Set(Some(decision_id));
    request.resolution_decision = Set(Some("ok_agent".into()));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(request)
        .await?;
    let approval_repo = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build();
    let approvals = approval_repo.for_members(&[decisions[0].member_id]).await?;
    if !approvals.iter().any(|row| row.state == "pending") {
        let member = MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(decisions[0].member_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("join membership is missing"))?;
        super::agent_members::apply_agent_join_outcome(write.transaction(), &member, true, now)
            .await?;
    }
    if let Some(agent_id) = parent.requester_agent_id {
        write.queue_arrival(
            parent.tenant_id,
            super::request_arrivals::NewArrival::answer(
                (parent.space_id, agent_id),
                (parent.id, parent.from_task_id),
                Some(decision_id),
                Some(decider),
                (now, None),
            ),
        );
    }
    Ok(())
}

async fn locked_host_joins(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: Uuid,
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let repo = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let candidates = host_join_candidates(transaction, tenant, person).await?;
    let request_ids: Vec<Uuid> = candidates.iter().map(|row| row.id).collect();
    let mut space_ids: BTreeSet<Uuid> = candidates.iter().filter_map(|row| row.space_id).collect();
    if !request_ids.is_empty() {
        let rows = AgentApprovalRepository::builder()
            .connection(transaction)
            .build()
            .for_requests(&request_ids)
            .await?;
        let member_ids: Vec<Uuid> = rows.iter().map(|row| row.member_id).collect();
        for member in MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_ids(&member_ids)
            .await?
        {
            space_ids.insert(member.space_id);
        }
    }
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_spaces(&space_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let parents = repo.locked_ids(&request_ids).await?;
    Ok(parents)
}

pub(super) fn plan_join_lead_pass(
    rows: &[space_agent_approval::Model],
    person: Uuid,
    roster: &[member::Model],
) -> Option<JoinLeadPass> {
    let lead = rows
        .iter()
        .find(|row| row.person_id == person && row.origin == "lead" && row.state == "pending")?;
    if roster.iter().any(|member| {
        member.account_id == person && matches!(member.role.as_str(), "owner" | "admin")
    }) {
        return None;
    }
    let successor = roster
        .iter()
        .find(|member| member.account_id != person && member.role == "owner")
        .map(|member| member.account_id);
    let existing = successor.and_then(|owner| {
        rows.iter()
            .find(|row| row.id != lead.id && row.person_id == owner)
    });
    let duplicate_successor = existing.is_some();
    let admits = duplicate_successor
        && rows
            .iter()
            .all(|row| row.id == lead.id || row.state == "approved");
    let waiter = rows
        .iter()
        .filter_map(|row| {
            if row.id == lead.id {
                (!duplicate_successor).then_some(successor).flatten()
            } else {
                (row.state == "pending"
                    && Some(row.person_id) != (successor.is_none().then_some(person)))
                .then_some(row.person_id)
            }
        })
        .next();
    let recipient = if admits {
        None
    } else if existing.is_some_and(|row| row.state != "pending") {
        waiter
    } else {
        successor
    };
    Some(
        JoinLeadPass::builder()
            .lead_id(lead.id)
            .duplicate_successor(duplicate_successor)
            .successor(successor)
            .recipient(recipient)
            .waiter(waiter)
            .admits(admits)
            .build(),
    )
}

async fn host_join_candidates(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: Uuid,
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let repo = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let mut rows = repo.pending_agent_approvals(tenant, person).await?;
    let org = crate::repository::AgentOrgJoinRepository::builder()
        .connection(transaction)
        .build()
        .pending_waiting_on(require_stored_id(tenant)?, person)
        .await?;
    let ids: Vec<_> = org
        .iter()
        .filter_map(|row| row.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    rows.extend(repo.by_ids(&ids).await?);
    rows.sort_by_key(|row| row.id);
    rows.dedup_by_key(|row| row.id);
    Ok(rows)
}
