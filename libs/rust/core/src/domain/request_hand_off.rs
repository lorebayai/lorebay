use std::slice::from_ref;

use chrono::Utc;
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::{member, space_agent_approval, space_person, space_person_request};
use crate::messages;
use crate::repository::{AgentApprovalRepository, MemberRepository, PersonRepository};
use crate::{
    Caller, EventKind, REQUEST_HANDED_OFF, REQUEST_REASSIGNED, TenantKind, TextSanitizer, Write,
    WriteOperation,
};

use super::DecidedRequest;
use super::PersonRequestError;
use super::person_request_withdraw::PersonRequestTarget;
use super::request_ask::{clean_text, format_listed_people, invalid};
use super::request_decide::{
    HoldAction, check_closed_request, decided_response, decision_target, lock_move_target,
    open_request_spaces, settle_or_take_back, settle_or_take_back_hold, validate_decider,
};
use super::request_routing::{
    assignment_model, commit_handoffs, eligible, handoff_record, pending_rule_requests,
    push_handoff_arrivals,
};
use super::space_access::{SpaceRole, WRITE_ROLES};
use super::space_state::SpaceEntry;
use super::stored::{require_stored_id, stored_time};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct HandOff {
    pub to: String,
    pub reason: String,
}

#[derive(Clone, Copy)]
enum Move {
    HandOff,
    Reassign,
}

impl Move {
    const fn operation(self) -> WriteOperation {
        match self {
            Self::HandOff => WriteOperation::HandOffRequest,
            Self::Reassign => WriteOperation::ReassignRequest,
        }
    }

    const fn event_kind(self) -> EventKind {
        match self {
            Self::HandOff => REQUEST_HANDED_OFF,
            Self::Reassign => REQUEST_REASSIGNED,
        }
    }

    const fn cause(self) -> &'static str {
        match self {
            Self::HandOff => "handed_off",
            Self::Reassign => "reassigned",
        }
    }

    const fn roles(self) -> &'static [SpaceRole] {
        match self {
            Self::HandOff => WRITE_ROLES,
            Self::Reassign => &[SpaceRole::Owner, SpaceRole::Admin],
        }
    }
}

/// Hands off an open request from the person it waits on to another eligible decider.
pub async fn hand_off_request(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    input: HandOff,
) -> Result<DecidedRequest, PersonRequestError> {
    move_request(write, caller, target, input, Move::HandOff).await
}

/// Reassigns any open request in a space as a space Owner or Admin to another eligible decider.
pub async fn reassign_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    request: &str,
    input: HandOff,
) -> Result<DecidedRequest, PersonRequestError> {
    move_request(
        write,
        caller,
        PersonRequestTarget::Space { space, request },
        input,
        Move::Reassign,
    )
    .await
}

async fn move_request(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    mut input: HandOff,
    kind: Move,
) -> Result<DecidedRequest, PersonRequestError> {
    let operation = kind.operation();
    write
        .begin_operation(caller, operation, decision_target(target))
        .await??;
    caller.person()?;
    let (mut row, role) = Box::pin(lock_move_target(
        write,
        caller,
        target,
        kind.roles(),
        operation,
    ))
    .await?;
    let entry = role.map_or(SpaceEntry::Other, SpaceEntry::Target);
    open_request_spaces(write, &row, entry, Some(caller)).await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    let hold = Box::pin(settle_or_take_back(write, &mut row, now, HoldAction::Keep)).await?;
    let refresh_goals = hold.is_some() || row.acknowledged_for.is_some();
    Box::pin(super::task_leases::reconcile_request(write, &row)).await?;
    check_closed_request(write, caller, &row).await?;
    if matches!(kind, Move::HandOff) {
        validate_decider(write, caller, &row, operation).await?;
    }
    let reason = clean_hand_off_reason(write, &mut input)?;
    let to = resolve_hand_off_recipient(write.transaction(), caller, &row, &input.to).await?;
    if let Some(hold) = hold.filter(|hold| hold.state == "held" && hold.kind == "pick") {
        let cancel = HoldAction::Cancel("no_longer_allowed");
        settle_or_take_back_hold(write, &mut row, now, cancel, hold).await?;
    }
    let actor = require_stored_id(caller.person_id())?;
    commit_move(write, caller, &mut row, (to, actor), (kind, reason)).await?;
    if refresh_goals {
        super::goals::refresh_request_goals(write, from_ref(&row)).await?;
    }
    decided_response(write, caller, &row, Vec::new()).await
}

/// Active members in the request's space eligible to decide it, excluding its current waiter.
pub(super) fn request_deciders(
    row: &space_person_request::Model,
    tenant_kind: TenantKind,
    roster: &[member::Model],
    approvals: &[space_agent_approval::Model],
    rule_change: bool,
) -> Vec<Uuid> {
    if row.status != "pending"
        || row.space_id.is_none()
        || row.operation.is_some()
        || tenant_kind == TenantKind::Personal
        || matches!(
            row.kind.as_str(),
            "goal_proposal" | "goal_change" | "achievement" | "ownership"
        )
    {
        return Vec::new();
    }
    if row.kind == "agent_join" {
        return join_deciders(row, roster, approvals);
    }
    roster
        .iter()
        .filter(|candidate| {
            candidate.agent_id.is_none()
                && candidate.state == "active"
                && Some(candidate.account_id) != row.waits_on
                && if row.take_option_id.is_some() {
                    candidate.role != "viewer" && candidate.account_id != row.requested_by
                } else {
                    let mut hypothetical = row.clone();
                    hypothetical.waits_on = Some(candidate.account_id);
                    eligible(&hypothetical, roster, rule_change)
                }
        })
        .map(|candidate| candidate.account_id)
        .collect()
}

fn join_deciders(
    row: &space_person_request::Model,
    roster: &[member::Model],
    approvals: &[space_agent_approval::Model],
) -> Vec<Uuid> {
    let Some(waiter) = row.waits_on else {
        return Vec::new();
    };
    let has_lead_row = approvals.iter().any(|approval| {
        approval.person_id == waiter && approval.origin == "lead" && approval.state == "pending"
    });
    if !has_lead_row {
        return Vec::new();
    }
    roster
        .iter()
        .filter(|candidate| {
            candidate.agent_id.is_none()
                && candidate.state == "active"
                && Some(candidate.account_id) != row.waits_on
                && matches!(candidate.role.as_str(), "owner" | "admin")
                && !approvals
                    .iter()
                    .any(|approval| approval.person_id == candidate.account_id)
        })
        .map(|candidate| candidate.account_id)
        .collect()
}

fn clean_hand_off_reason(
    write: &Write<'_>,
    input: &mut HandOff,
) -> Result<String, PersonRequestError> {
    let mut cleaner = TextSanitizer::new();
    let limit = write.state().settings().core.texts.reason;
    clean_text(&mut cleaner, &mut input.reason, "reason", "reason", limit)?;
    Ok(input.reason.clone())
}

async fn resolve_hand_off_recipient(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_person_request::Model,
    reference: &str,
) -> Result<Uuid, PersonRequestError> {
    let candidates = load_decider_people(tx, caller, row).await?;
    let trimmed = reference.trim();
    if !trimmed.is_empty() && !trimmed.contains('\0') {
        let found = match Reference::parse(trimmed) {
            Reference::Id(id) => candidates.iter().find(|person| person.id == id),
            Reference::Name(name) if is_id_shaped(name) => None,
            Reference::Name(name) => candidates.iter().find(|person| person.username == name),
        };
        if let Some(person) = found {
            return Ok(person.id);
        }
    }
    Err(invalid("to", decider_list_message(&candidates)))
}

async fn load_decider_people(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<Vec<space_person::Model>, PersonRequestError> {
    let Some(space_id) = row.space_id else {
        return Ok(Vec::new());
    };
    let roster = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_space(&caller.tenant_id, &space_id.to_string())
        .await?;
    let approvals = if row.kind == "agent_join" {
        AgentApprovalRepository::builder()
            .connection(tx)
            .build()
            .for_requests(&[row.id])
            .await?
    } else {
        Vec::new()
    };
    let rule_change = if row.kind == "knowledge" {
        pending_rule_requests(tx, from_ref(row))
            .await?
            .contains(&row.id)
    } else {
        false
    };
    let ids = request_deciders(row, caller.tenant_kind, &roster, &approvals, rule_change);
    load_people_sorted(tx, &caller.tenant_id, &ids)
        .await
        .map_err(Into::into)
}

pub(crate) async fn load_people_sorted(
    tx: &DatabaseTransaction,
    tenant: &str,
    ids: &[Uuid],
) -> Result<Vec<space_person::Model>, sea_orm::DbErr> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let id_strings: Vec<String> = ids.iter().map(ToString::to_string).collect();
    let mut people = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant, &id_strings)
        .await?;
    people.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    Ok(people)
}

pub(crate) fn decider_list_message(candidates: &[space_person::Model]) -> Message {
    if candidates.is_empty() {
        return message!(messages, "core-validation-failed-hand-off-no-deciders");
    }
    let entries = candidates
        .iter()
        .map(|person| (person.name.clone(), person.id.to_string()))
        .collect();
    let (people, remaining) = format_listed_people(entries);
    if let Some(count) = remaining {
        message!(
            messages,
            "core-validation-failed-hand-off-deciders-more",
            people = people,
            count = MessageValue::Count(count)
        )
    } else {
        message!(
            messages,
            "core-validation-failed-hand-off-deciders",
            people = people
        )
    }
}

async fn commit_move(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut space_person_request::Model,
    (to, actor): (Uuid, Uuid),
    (kind, reason): (Move, String),
) -> Result<(), PersonRequestError> {
    if row.kind == "agent_join"
        && let Some(from_waiter) = row.waits_on
    {
        move_join_lead(write, row.id, from_waiter, to).await?;
    }
    let cause = kind.cause();
    let assignment = assignment_model(
        row.tenant_id,
        row.id,
        (row.waits_on, Some(to), Some(actor)),
        (cause, Some(reason)),
    )?;
    let mut arrivals = Vec::new();
    push_handoff_arrivals(&mut arrivals, row, &assignment);
    let assignments = vec![assignment.into_active_model()];
    let changes = [(row.id, Some(to))];
    let handoffs = vec![(kind.event_kind(), handoff_record(row, Some(to), cause))];
    commit_handoffs(
        write,
        &caller.tenant_id,
        kind.operation(),
        &changes,
        (assignments, handoffs, arrivals),
    )
    .await?;
    row.waits_on = Some(to);
    row.acknowledged_for = None;
    row.acknowledged_decision_id = None;
    Ok(())
}

async fn move_join_lead(
    write: &Write<'_>,
    request_id: Uuid,
    from_waiter: Uuid,
    to: Uuid,
) -> Result<(), PersonRequestError> {
    let repo = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build();
    let approvals = repo.for_requests(&[request_id]).await?;
    if let Some(lead) = approvals.iter().find(|approval| {
        approval.person_id == from_waiter
            && approval.origin == "lead"
            && approval.state == "pending"
    }) {
        let mut active = lead.clone().into_active_model();
        active.person_id = Set(to);
        active.updated_at = Set(stored_time(write.now_millis()?)?);
        repo.update(active).await?;
    }
    Ok(())
}
