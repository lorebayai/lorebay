use std::collections::BTreeSet;

use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{member, space_agent_approval, space_person_request};
use crate::operation::object_refs;
use crate::repository::{AgentApprovalRepository, MemberRepository, PersonRequestRepository};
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
    let person = require_stored_id(person)?;
    let parents = locked_host_joins(write.transaction(), tenant, person).await?;
    for parent in parents {
        if parent.status != "pending" {
            continue;
        }
        let rows = AgentApprovalRepository::builder()
            .connection(write.transaction())
            .build()
            .in_request(parent.id)
            .await?;
        let Some(host) = rows
            .iter()
            .find(|row| row.person_id == person && row.origin == "host" && row.state == "pending")
        else {
            continue;
        };
        let member = MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(host.member_id)
            .await?
            .filter(|row| row.state == "pending");
        let Some(member) = member else {
            continue;
        };
        let now = super::time::now_millis()?;
        let actor = write
            .caller()
            .map(|caller| require_stored_id(caller.person_id()))
            .transpose()?;
        PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .withdraw(&[parent.id], actor, now, (cause, None))
            .await?;
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .end_agents(&[member.id], now)
            .await?;
        write.record_metadata(
            WriteOperation::WithdrawPersonRequest,
            tenant,
            vec![object_refs("request", parent.id, Some(parent.space_id))],
            [("cause".into(), json!(cause))].into(),
        );
    }
    Ok(())
}

pub(super) async fn pass_join_lead(
    transaction: &DatabaseTransaction,
    parent: &space_person_request::Model,
    person: Uuid,
    roster: &[member::Model],
) -> anyhow::Result<Option<(Option<Uuid>, Option<Uuid>)>> {
    let repo = AgentApprovalRepository::builder()
        .connection(transaction)
        .build();
    let rows = repo.in_request(parent.id).await?;
    let Some(plan) = plan_join_lead_pass(&rows, person, roster) else {
        return Ok(None);
    };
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
        let current = repo.in_request(parent.id).await?;
        finish_join(transaction, parent, &current).await?;
        return Ok(None);
    }
    Ok(Some((plan.recipient, plan.waiter)))
}

async fn finish_join(
    transaction: &DatabaseTransaction,
    parent: &space_person_request::Model,
    decisions: &[space_agent_approval::Model],
) -> anyhow::Result<()> {
    let decider = decisions
        .iter()
        .find_map(|row| row.decided_by)
        .ok_or_else(|| anyhow::anyhow!("an admitted join needs its actual approval"))?;
    let mut request = parent.clone().into_active_model();
    request.status = Set("resolved".into());
    request.waits_on = Set(None);
    request.decided_by = Set(Some(decider));
    let now = stored_time(super::time::now_millis()?)?;
    request.decided_at = Set(Some(now));
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .update(request)
        .await?;
    let member = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_id(decisions[0].member_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("join membership is missing"))?;
    let mut member = member.into_active_model();
    member.state = Set("active".into());
    member.admitted_at = Set(Some(now));
    member.updated_at = Set(now);
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .update(member)
        .await?;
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
    let candidates = repo.pending_agent_approvals(tenant, person).await?;
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_spaces(
            &candidates
                .iter()
                .map(|row| row.space_id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .await?;
    let parents = repo
        .locked_ids(&candidates.iter().map(|row| row.id).collect::<Vec<_>>())
        .await?;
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
