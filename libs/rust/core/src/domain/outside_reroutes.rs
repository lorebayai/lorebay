use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel};
use serde_json::json;
use uuid::Uuid;

use super::agent_org_join::host_requests_with_pending_joins;
use super::people::people_names;
use super::request_arrivals::queue_withdrawal;
use super::request_decide::{
    HoldAction, event_parts, holds_by_deadline, pick_holder_accounts, settle_or_take_back_hold_with,
};
use super::request_routing::{
    assignment_model, commit_handoffs, handoff_record, lock_held_void_entries,
    push_handoff_arrivals, settle_passing_request,
};
use super::stored::{require_stored_id, stored_time};
use super::task_leases::reconcile_request;
use crate::entity::{space_person_request, space_request_hold};
use crate::events::REQUEST_WITHDRAWN;
use crate::repository::{
    OutsideParty, PersonRepository, PersonRequestRepository, RequestHoldRepository,
};
use crate::{REQUEST_PASSED_ON, RouteAsk, StoredReason, Write, WriteOperation, messages};

/// Pending Host requests outside spaces waiting on `person`, excluding held joins.
pub(crate) async fn open_outside_waiters(
    tx: &DatabaseTransaction,
    tenant: &str,
    person: Uuid,
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let mut rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_outside_spaces(require_stored_id(tenant)?, OutsideParty::WaitsOn(person))
        .await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    if !ids.is_empty() {
        let joins = host_requests_with_pending_joins(tx, &ids).await?;
        rows.retain(|row| !joins.contains(&row.id));
    }
    Ok(rows)
}

/// Re-asks routing for outside-space Host requests waiting on anyone changed or removed in this write.
pub(crate) async fn flush_outside_reroutes(write: &mut Write<'_>) -> anyhow::Result<()> {
    let reroutes = write.take_outside_reroutes();
    for (tenant, person, cause) in reroutes {
        reroute_person_outside_requests(write, &tenant, person, cause).await?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct RerouteTarget<'a> {
    tenant: &'a str,
    person: Uuid,
    cause: &'a str,
}

type RerouteState = (
    Vec<space_person_request::Model>,
    BTreeMap<Uuid, space_request_hold::Model>,
    HashMap<Uuid, Uuid>,
    DateTime<Utc>,
);

async fn reroute_person_outside_requests(
    write: &mut Write<'_>,
    tenant: &str,
    person: Uuid,
    cause: &str,
) -> anyhow::Result<()> {
    let Some((rows, mut holds, accounts, now)) = lock_and_settle_due(write, tenant, person).await?
    else {
        return Ok(());
    };
    let tenant_id = require_stored_id(tenant)?;
    let routed = route_requests(write, tenant_id, rows).await?;
    let active = active_candidates(write.transaction(), tenant, &routed).await?;
    let (passing, withdrawing) = partition_routed(routed, &active, person, cause);
    let target = RerouteTarget {
        tenant,
        person,
        cause,
    };
    if !passing.is_empty() {
        pass_outside_requests(write, target, passing, (&mut holds, &accounts, now)).await?;
    }
    if !withdrawing.is_empty() {
        withdraw_outside_unroutable(write, target, withdrawing, (&mut holds, &accounts, now))
            .await?;
    }
    Ok(())
}

async fn lock_and_settle_due(
    write: &mut Write<'_>,
    tenant: &str,
    person: Uuid,
) -> anyhow::Result<Option<RerouteState>> {
    let found = open_outside_waiters(write.transaction(), tenant, person).await?;
    if found.is_empty() {
        return Ok(None);
    }
    let ids: Vec<_> = found.iter().map(|row| row.id).collect();
    lock_held_void_entries(write.transaction(), &ids).await?;
    let mut rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&ids)
        .await?;
    let mut holds = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active_for_requests(&ids)
        .await?;
    let accounts = pick_holder_accounts(write, require_stored_id(tenant)?, &holds).await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    for (row, hold) in holds_by_deadline(&mut rows, &mut holds) {
        let settled = settle_or_take_back_hold_with(
            write,
            row,
            (now, HoldAction::Keep),
            (hold, Some(&accounts)),
        )
        .await?;
        if settled.state == "held" {
            holds.insert(row.id, settled);
        }
    }
    rows.retain(|row| row.status == "pending" && row.waits_on == Some(person));
    Ok((!rows.is_empty()).then_some((rows, holds, accounts, now)))
}

async fn route_requests(
    write: &Write<'_>,
    tenant_id: Uuid,
    rows: Vec<space_person_request::Model>,
) -> anyhow::Result<Vec<(space_person_request::Model, Option<Uuid>)>> {
    let mut routed = Vec::with_capacity(rows.len());
    for row in rows {
        let next = if let Some(kind) = row
            .host_kind
            .as_deref()
            .and_then(|name| write.state().settings().request_kinds.get(name))
        {
            let ask = RouteAsk {
                tenant_id,
                agent: row.requester_agent_id,
                sponsor: row.requested_by,
                space: None,
            };
            // Host routing is a per-request callback with no bulk form.
            kind.route(write.transaction(), &ask).await?
        } else {
            None
        };
        routed.push((row, next));
    }
    Ok(routed)
}

async fn active_candidates(
    tx: &DatabaseTransaction,
    tenant: &str,
    routed: &[(space_person_request::Model, Option<Uuid>)],
) -> anyhow::Result<HashSet<Uuid>> {
    let candidate_ids: Vec<String> = routed
        .iter()
        .filter_map(|(_, next)| next.map(|id| id.to_string()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if candidate_ids.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant, &candidate_ids)
        .await?
        .into_iter()
        .filter(|candidate| candidate.removed_at.is_none() && !candidate.left)
        .map(|candidate| candidate.id)
        .collect())
}

fn partition_routed(
    routed: Vec<(space_person_request::Model, Option<Uuid>)>,
    active: &HashSet<Uuid>,
    person: Uuid,
    cause: &str,
) -> (
    Vec<(space_person_request::Model, Uuid)>,
    Vec<space_person_request::Model>,
) {
    let departing = cause != "role_changed";
    let mut passing = Vec::new();
    let mut withdrawing = Vec::new();
    for (row, next) in routed {
        match next {
            Some(next_id) if active.contains(&next_id) && (!departing || next_id != person) => {
                if next_id != person {
                    passing.push((row, next_id));
                }
            }
            _ => withdrawing.push(row),
        }
    }
    (passing, withdrawing)
}

async fn pass_outside_requests(
    write: &mut Write<'_>,
    target: RerouteTarget<'_>,
    passing: Vec<(space_person_request::Model, Uuid)>,
    (holds, accounts, now): (
        &mut BTreeMap<Uuid, space_request_hold::Model>,
        &HashMap<Uuid, Uuid>,
        DateTime<Utc>,
    ),
) -> anyhow::Result<()> {
    let (mut changes, mut assignments, mut handoffs, mut arrivals) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (mut row, next_id) in passing {
        let hold = holds.remove(&row.id);
        settle_passing_request(
            write,
            &mut row,
            (hold, accounts),
            (now, target.cause, target.person),
        )
        .await?;
        if row.status != "pending" {
            continue;
        }
        let assignment = assignment_model(
            row.tenant_id,
            row.id,
            (row.waits_on, Some(next_id), None),
            (target.cause, None),
        )?;
        push_handoff_arrivals(&mut arrivals, &row, &assignment);
        assignments.push(assignment.into_active_model());
        changes.push((row.id, Some(next_id)));
        handoffs.push((
            REQUEST_PASSED_ON,
            handoff_record(&row, Some(next_id), target.cause),
        ));
    }
    commit_handoffs(
        write,
        target.tenant,
        WriteOperation::PassPersonRequest,
        &changes,
        (assignments, handoffs, arrivals),
    )
    .await
}

async fn withdraw_outside_unroutable(
    write: &mut Write<'_>,
    target: RerouteTarget<'_>,
    rows: Vec<space_person_request::Model>,
    (holds, accounts, now): (
        &mut BTreeMap<Uuid, space_request_hold::Model>,
        &HashMap<Uuid, Uuid>,
        DateTime<Utc>,
    ),
) -> anyhow::Result<()> {
    let mut pending = Vec::with_capacity(rows.len());
    for mut row in rows {
        if let Some(hold) = holds.remove(&row.id) {
            settle_or_take_back_hold_with(
                write,
                &mut row,
                (now, HoldAction::Cancel("withdrawn")),
                (hold, Some(accounts)),
            )
            .await?;
            reconcile_request(write, &row).await?;
        }
        if row.status == "pending" {
            pending.push(row);
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    record_no_decider_withdrawals(write, target, pending, now).await
}

async fn record_no_decider_withdrawals(
    write: &mut Write<'_>,
    target: RerouteTarget<'_>,
    pending: Vec<space_person_request::Model>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let key = target.person.to_string();
    let names = people_names(write.transaction(), target.tenant, from_ref(&key)).await?;
    let name = names
        .get(&key)
        .ok_or_else(|| anyhow::anyhow!("Decider name is missing"))?;
    let reason = StoredReason::coded(
        "request_withdrawn.no_decider",
        message!(
            messages,
            "request-withdrawn-no-decider",
            name = MessageValue::Text(name.clone())
        ),
    );
    let ids: Vec<_> = pending.iter().map(|row| row.id).collect();
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw_with_reasons(
            &BTreeMap::from([(&reason, ids)]),
            None,
            now.timestamp_millis(),
            target.cause,
        )
        .await?;
    for mut withdrawn in pending {
        queue_withdrawal(write, &withdrawn, now.fixed_offset());
        withdrawn.status = "withdrawn".into();
        withdrawn.cause = Some(target.cause.to_owned());
        StoredReason::set_request(&reason, &mut withdrawn);
        let (refs, mut metadata) = event_parts(&withdrawn, "pending");
        metadata.insert("cause".into(), json!(target.cause));
        metadata.insert("recipients".into(), json!([withdrawn.requested_by]));
        write.record_kind_metadata(
            WriteOperation::WithdrawRequest,
            REQUEST_WITHDRAWN,
            target.tenant,
            (refs, metadata),
        );
    }
    Ok(())
}
