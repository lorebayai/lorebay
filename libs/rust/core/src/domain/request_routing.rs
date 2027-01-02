use chrono::{DateTime, Utc};
use lorebay_messages::Catalogs;
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use uuid::Uuid;

use super::stored::stored_time;
use crate::entity::space_goal;
use crate::entity::{
    member, space_agent_approval, space_person_request, space_request_assignment,
    space_request_hold, space_request_rotation,
};
use crate::events::REQUEST_ASKER_AGENT;
use crate::operation::object_refs;
use crate::repository::{
    AgentApprovalRepository, GoalRepository, KnowledgeProposalRepository, KnowledgeRepository,
    MemberRepository, PersonRepository, PersonRequestRepository, RequestAssignmentRepository,
    RequestHoldRepository, RequestRotationRepository, TaskRepository,
};
use crate::{
    Caller, CallerError, EventKind, LibraryState, Refs, SpaceMemberError, TenantError, TenantKind,
    Write, WriteOperation,
};

use super::id::primary_key;
use super::key::{KeyKind, format_key};
use super::knowledge::SpaceWriteLock;
use super::people::people_names;
use super::request_arrivals::NewArrival;
use super::request_decide::{
    HoldAction, effectively_pending_ids, pick_holder_accounts, settle_held_voids,
    settle_or_take_back_hold_with, withdraw_offer_rows,
};
use super::request_hand_off::{decider_list_message, load_people_sorted, request_deciders};
use super::request_not_me::{apply_due_void, closing_voids};
use super::space_access::{
    AuthorizedSpace, SpaceAccessError, SpaceRole, check_space_membership, tenant_space,
};
use super::stored::{require_stored_id, stored_id};
use super::task_leases::reconcile_request;
use super::task_offers::end_lost_keeping;
use super::time::now_millis;
use super::{
    PersonRequestError, lock_tenant_for_person_change, lock_tenant_for_space_state,
    lock_tenant_for_write,
};
use crate::messages;
use lorebay_messages::{Value as MessageValue, message};

pub(super) async fn lock_request_space(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, PersonRequestError> {
    lock_request_space_with_lock(write, caller, space, allowed, SpaceWriteLock::Share).await
}

pub(super) async fn lock_request_space_with_lock(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    allowed: &[SpaceRole],
    lock: SpaceWriteLock,
) -> Result<AuthorizedSpace, PersonRequestError> {
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (observed, _) = tenant_space(write.transaction(), caller, space).await?;
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    match lock {
        SpaceWriteLock::Exclusive | SpaceWriteLock::ExclusivePins => {
            members.lock_space(&observed.id.to_string()).await?
        }
        SpaceWriteLock::Share | SpaceWriteLock::SharePins => {
            members.share_space(&observed.id.to_string()).await?;
        }
    }
    check_space_membership(
        write.access(),
        caller,
        &observed.id.to_string(),
        allowed,
        true,
    )
    .await
    .map_err(Into::into)
}

/// Locks the caller's account, tenant and link, so a removal or disconnect waits for this write.
pub(super) async fn lock_caller(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<Caller, PersonRequestError> {
    write
        .state()
        .refresh_caller(write.transaction(), caller)
        .await
        .map_err(caller_error)?
        .ok_or(PersonRequestError::NotFound)
}

/// Keeps a caller resolver's refusal from reading as a server error.
pub(super) fn caller_error(error: anyhow::Error) -> PersonRequestError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => match error.downcast::<TenantError>() {
            Ok(error) => SpaceAccessError::from(error).into(),
            Err(error) => error.into(),
        },
    }
}

/// As `lock_caller`, taking the tenant for a change to people before any weaker lock holds it.
pub(super) async fn lock_caller_for_people_change(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<Caller, PersonRequestError> {
    lock_caller_account(write, caller).await?;
    lock_tenant_for_person_change(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    lock_caller(write, caller).await
}

/// As `lock_caller`, taking the tenant as strongly as any control operation's change needs it.
pub(super) async fn lock_control_caller(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<Caller, PersonRequestError> {
    lock_caller_account(write, caller).await?;
    lock_tenant_for_space_state(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    lock_caller(write, caller).await
}

pub(super) async fn lock_caller_account(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<(), PersonRequestError> {
    if let Some(account) = &caller.account_id {
        write
            .state()
            .display_accounts()
            .lock_display_account_in_transaction(write.transaction(), require_stored_id(account)?)
            .await??;
    }
    Ok(())
}

pub(super) async fn next_leads(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space: Uuid,
    count: usize,
) -> Result<Vec<Option<Uuid>>, PersonRequestError> {
    next_leads_excluding(transaction, tenant, space, count, None).await
}

pub(super) async fn next_leads_excluding(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space: Uuid,
    count: usize,
    exclude_person: Option<Uuid>,
) -> Result<Vec<Option<Uuid>>, PersonRequestError> {
    let mut leads = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(tenant, &space.to_string())
        .await?;
    leads.retain(|member| {
        matches!(member.role.as_str(), "owner" | "admin")
            && exclude_person != Some(member.account_id)
    });
    let Some(previous) = leads.last() else {
        return Ok(vec![None; count]);
    };
    let now = stored_time(now_millis()?)?;
    let rotation = RequestRotationRepository::builder()
        .connection(transaction)
        .build();
    // The first row starts immediately before the first candidate; only a committed opening advances it.
    rotation
        .establish(space_request_rotation::ActiveModel {
            space_id: Set(space),
            tenant_id: Set(require_stored_id(tenant)?),
            last_joined_at: Set(previous.created_at),
            last_person_id: Set(previous.account_id),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .await?;
    let cursor = rotation
        .locked(space)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Request rotation is missing"))?;
    let start = leads
        .iter()
        .position(|member| {
            (member.created_at, member.account_id) > (cursor.last_joined_at, cursor.last_person_id)
        })
        .unwrap_or(0);
    let selected: Vec<_> = leads.iter().cycle().skip(start).take(count).collect();
    let last = selected
        .last()
        .ok_or_else(|| anyhow::anyhow!("A request opening is missing"))?;
    let mut cursor = cursor.into_active_model();
    cursor.last_joined_at = Set(last.created_at);
    cursor.last_person_id = Set(last.account_id);
    cursor.updated_at = Set(now);
    rotation.update(cursor).await?;
    Ok(selected
        .iter()
        .map(|member| Some(member.account_id))
        .collect())
}

pub(super) fn assignment_model(
    tenant_id: Uuid,
    request: Uuid,
    (from, to, by): (Option<Uuid>, Option<Uuid>, Option<Uuid>),
    (cause, reason): (&str, Option<String>),
) -> Result<space_request_assignment::Model, PersonRequestError> {
    Ok(space_request_assignment::Model {
        id: primary_key(),
        tenant_id,
        request_id: request,
        from_person_id: from,
        to_person_id: to,
        by_person_id: by,
        cause: cause.to_owned(),
        reason,
        created_at: stored_time(now_millis()?)?,
    })
}

pub(crate) enum PassingPlan<'a> {
    Automatic {
        cause: &'a str,
        preferred: Option<Uuid>,
    },
    NamedRemoval {
        lead: Uuid,
        recipient: Uuid,
    },
}

/// The caller opens the affected spaces under the tenant lock before changing the roster.
pub(crate) async fn pass_ineligible_requests(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
    (cause, removing_lead): (&str, Option<Uuid>),
) -> anyhow::Result<BTreeMap<(Uuid, Uuid), u64>> {
    pass_member_requests(
        write,
        tenant,
        spaces,
        person,
        PassingPlan::Automatic {
            cause,
            preferred: removing_lead,
        },
    )
    .await
    .map_err(|error| match error {
        SpaceMemberError::Internal(err) => err,
        SpaceMemberError::Database(err) => err.into(),
        other => other.into(),
    })
}

/// Moves or ends a removed or lowered member's open requests, refusing if a named recipient
/// cannot decide any routed request.
pub(crate) async fn pass_member_requests(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
    plan: PassingPlan<'_>,
) -> Result<BTreeMap<(Uuid, Uuid), u64>, SpaceMemberError> {
    clear_lost_held_edits(write.transaction(), tenant, spaces, person).await?;
    let (mut pending, waiting, rosters, rule_requests) =
        pending_rosters(write, tenant, spaces, person).await?;
    // Holds end before the handoffs below, whose task reconciles would settle a sibling still
    // read there.
    take_back_lost_holds(write, &mut pending, person, (&rosters, &rule_requests))
        .await
        .map_err(anyhow::Error::from)?;
    let (approvals, goal_owners, holds, accounts, now) =
        load_passing_extras(write, tenant, &pending).await?;
    let affected_goals = pending.clone();
    let mut ctx = PassingStepContext {
        tenant,
        person,
        plan,
        waiting: &waiting,
        rosters: &rosters,
        rule_requests: &rule_requests,
        approvals: &approvals,
        goal_owners: &goal_owners,
        holds,
        accounts: &accounts,
        now,
    };
    let batch = run_passing_batch(write, pending, &mut ctx).await?;
    withdraw_returned_offers(write, tenant, batch.returned_offers, now).await?;
    withdraw_removed_offers(write, tenant, person, batch.removed_offers, now).await?;
    commit_handoffs(
        write,
        tenant,
        WriteOperation::PassPersonRequest,
        &batch.changes,
        (batch.assignments, batch.handoffs, batch.arrivals),
    )
    .await?;
    end_lost_keeping(write, tenant, spaces, person).await?;
    super::goals::refresh_request_goals(write, &affected_goals).await?;
    Ok(batch.departure_summary)
}

type HandoffRecord = (EventKind, (Refs, BTreeMap<String, Value>));

struct PassingStepContext<'a> {
    tenant: &'a str,
    person: Uuid,
    plan: PassingPlan<'a>,
    waiting: &'a BTreeSet<Uuid>,
    rosters: &'a SpaceRosters,
    rule_requests: &'a HashSet<Uuid>,
    approvals: &'a BTreeMap<Uuid, Vec<space_agent_approval::Model>>,
    goal_owners: &'a HashMap<Uuid, Uuid>,
    holds: BTreeMap<Uuid, space_request_hold::Model>,
    accounts: &'a HashMap<Uuid, Uuid>,
    now: DateTime<Utc>,
}

async fn run_passing_batch(
    write: &mut Write<'_>,
    pending: Vec<space_person_request::Model>,
    ctx: &mut PassingStepContext<'_>,
) -> Result<PassingBatch, SpaceMemberError> {
    let (cause, preferred, named_lead) = match ctx.plan {
        PassingPlan::Automatic { cause, preferred } => (cause, preferred, None),
        PassingPlan::NamedRemoval { lead, recipient } => {
            ("member_removed", Some(recipient), Some(lead))
        }
    };
    let mut batch = PassingBatch {
        org_departure: matches!(cause, "person_left" | "person_removed"),
        ..PassingBatch::default()
    };
    for mut row in pending {
        let Some(space_id) = row.space_id else {
            continue;
        };
        let roster = ctx
            .rosters
            .get(&space_id)
            .ok_or_else(|| anyhow::anyhow!("Space roster is missing"))?;
        let rule_change = ctx.rule_requests.contains(&row.id);
        if row.status != "pending"
            || !(ctx.waiting.contains(&row.id) || row.waits_on == Some(ctx.person))
        {
            continue;
        }
        let hold = ctx.holds.remove(&row.id);
        if let (Some(lead), Some(recipient)) = (named_lead, preferred)
            && !has_own_departure_routing(&row)
        {
            step_named_removal(
                write,
                &mut batch,
                &mut row,
                ctx,
                (roster, rule_change, hold, lead, recipient),
            )
            .await?;
        } else {
            step_automatic_pass(
                write,
                &mut batch,
                &mut row,
                ctx,
                (roster, rule_change, hold, cause, named_lead.or(preferred)),
            )
            .await?;
        }
    }
    Ok(batch)
}

fn has_own_departure_routing(row: &space_person_request::Model) -> bool {
    matches!(
        row.kind.as_str(),
        "agent_join" | "goal_proposal" | "goal_change" | "achievement" | "ownership"
    ) || row.operation.is_some()
}

#[derive(Default)]
struct PassingBatch {
    handoffs: Vec<HandoffRecord>,
    arrivals: Vec<NewArrival>,
    changes: Vec<(Uuid, Option<Uuid>)>,
    assignments: Vec<space_request_assignment::ActiveModel>,
    returned_offers: Vec<space_person_request::Model>,
    removed_offers: Vec<space_person_request::Model>,
    departure_summary: BTreeMap<(Uuid, Uuid), u64>,
    org_departure: bool,
}

impl PassingBatch {
    fn record(
        &mut self,
        row: &space_person_request::Model,
        assignment: space_request_assignment::Model,
        (waiter, kind, cause): (Option<Uuid>, EventKind, &str),
    ) {
        push_handoff_arrivals(&mut self.arrivals, row, &assignment);
        self.assignments.push(assignment.into_active_model());
        self.changes.push((row.id, waiter));
        self.handoffs
            .push((kind, handoff_record(row, waiter, cause)));
    }
}

async fn step_named_removal(
    write: &mut Write<'_>,
    batch: &mut PassingBatch,
    row: &mut space_person_request::Model,
    ctx: &PassingStepContext<'_>,
    (roster, rule_change, hold, lead, recipient): (
        &[member::Model],
        bool,
        Option<space_request_hold::Model>,
        Uuid,
        Uuid,
    ),
) -> Result<(), SpaceMemberError> {
    let cause = "member_removed";
    settle_passing_request(
        write,
        row,
        (hold, ctx.accounts),
        (ctx.now, cause, ctx.person),
    )
    .await?;
    match plan_named_removal(
        write,
        ctx.tenant,
        (row, roster, rule_change),
        (ctx.person, recipient),
    )
    .await?
    {
        None => return Ok(()),
        Some(PlannedHandoff::Withdraw) => {
            batch.removed_offers.push(row.clone());
            return Ok(());
        }
        Some(PlannedHandoff::Pass(_)) => {}
    }
    let assignment = assignment_model(
        row.tenant_id,
        row.id,
        (row.waits_on, Some(recipient), Some(lead)),
        (cause, None),
    )
    .map_err(|error| SpaceMemberError::Internal(error.into()))?;
    batch.record(
        row,
        assignment,
        (Some(recipient), crate::REQUEST_REASSIGNED, cause),
    );
    Ok(())
}

async fn step_automatic_pass(
    write: &mut Write<'_>,
    batch: &mut PassingBatch,
    row: &mut space_person_request::Model,
    ctx: &PassingStepContext<'_>,
    (roster, rule_change, hold, cause, preferred): (
        &[member::Model],
        bool,
        Option<space_request_hold::Model>,
        &str,
        Option<Uuid>,
    ),
) -> Result<(), SpaceMemberError> {
    let goal_owner = row.goal_id.and_then(|id| ctx.goal_owners.get(&id)).copied();
    let approvals = ctx.approvals.get(&row.id);
    let Some((from, to, waiter)) = next_waiter(
        write,
        row,
        roster,
        (ctx.person, preferred),
        (rule_change, approvals, goal_owner),
    )
    .await?
    else {
        return Ok(());
    };
    settle_passing_request(
        write,
        row,
        (hold, ctx.accounts),
        (ctx.now, cause, ctx.person),
    )
    .await?;
    record_passing_row(
        batch,
        row.clone(),
        (
            row.space_id
                .ok_or_else(|| anyhow::anyhow!("Space is missing"))?,
            from,
            to,
            waiter,
        ),
        (cause, goal_owner),
    )
    .map_err(Into::into)
}

async fn plan_named_removal(
    write: &Write<'_>,
    tenant: &str,
    (row, roster, rule_change): (&space_person_request::Model, &[member::Model], bool),
    (person, recipient): (Uuid, Uuid),
) -> Result<Option<PlannedHandoff>, SpaceMemberError> {
    if row.status != "pending" {
        return Ok(None);
    }
    if row.take_option_id.is_some() && row.waits_on == Some(person) {
        return Ok(Some(PlannedHandoff::Withdraw));
    }
    if eligible(row, roster, rule_change) {
        return Ok(None);
    }
    let mut hypothetical = row.clone();
    hypothetical.waits_on = Some(person);
    let tenant_kind = write
        .caller()
        .map_or(TenantKind::Org, |caller| caller.tenant_kind);
    let deciders = request_deciders(&hypothetical, tenant_kind, roster, &[], rule_change);
    if !deciders.contains(&recipient) {
        let candidates = load_people_sorted(write.transaction(), tenant, &deciders).await?;
        return Err(SpaceMemberError::InvalidInput {
            field: "requests",
            code: "invalid",
            detail: decider_list_message(&candidates),
        });
    }
    Ok(Some(PlannedHandoff::Pass(Some(recipient))))
}

fn record_passing_row(
    state: &mut PassingBatch,
    mut row: space_person_request::Model,
    (space_id, from, to, waiter): (Uuid, Option<Uuid>, Option<Uuid>, Option<Uuid>),
    (cause, goal_owner): (&str, Option<Uuid>),
) -> anyhow::Result<()> {
    if row.status != "pending" {
        return Ok(());
    }
    if returned_offer(&row, waiter, goal_owner) {
        row.waits_on = waiter;
        state.returned_offers.push(row);
        return Ok(());
    }
    let assignment = assignment_model(row.tenant_id, row.id, (from, to, None), (cause, None))?;
    state.record(&row, assignment, (waiter, crate::REQUEST_PASSED_ON, cause));
    if state.org_departure
        && let Some(recipient) = to
    {
        *state
            .departure_summary
            .entry((space_id, recipient))
            .or_default() += 1;
    }
    Ok(())
}

fn returned_offer(
    row: &space_person_request::Model,
    to: Option<Uuid>,
    owner: Option<Uuid>,
) -> bool {
    (row.take_option_id.is_some() && to == Some(row.requested_by))
        || (row.kind == "ownership"
            && to.is_some()
            && (to == Some(row.requested_by) || to == owner))
}

pub(super) async fn pass_goal_owner_requests(
    write: &mut Write<'_>,
    goal: &space_goal::Model,
    to: Uuid,
) -> anyhow::Result<()> {
    let rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .open_goal_owner_requests(
            goal.id,
            stored_time(write.now_millis()?)?.with_timezone(&Utc),
        )
        .await?;
    let (mut changes, mut assignments, mut records, mut arrivals) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for row in rows.into_iter().filter(|row| {
        row.waits_on != Some(to)
            && (matches!(row.kind.as_str(), "achievement" | "goal_change")
                || owner_fallback_gate(row, goal.owner_person_id))
    }) {
        let assignment = assignment_model(
            row.tenant_id,
            row.id,
            (row.waits_on, Some(to), None),
            ("goal_accepted", None),
        )?;
        push_handoff_arrivals(&mut arrivals, &row, &assignment);
        assignments.push(assignment.into_active_model());
        changes.push((row.id, Some(to)));
        records.push((
            crate::REQUEST_PASSED_ON,
            handoff_record(&row, Some(to), "goal_accepted"),
        ));
    }
    commit_handoffs(
        write,
        &goal.tenant_id.to_string(),
        WriteOperation::PassPersonRequest,
        &changes,
        (assignments, records, arrivals),
    )
    .await
}

type PassingExtras = (
    BTreeMap<Uuid, Vec<space_agent_approval::Model>>,
    HashMap<Uuid, Uuid>,
    BTreeMap<Uuid, space_request_hold::Model>,
    HashMap<Uuid, Uuid>,
    DateTime<Utc>,
);

async fn load_passing_extras(
    write: &mut Write<'_>,
    tenant: &str,
    pending: &[space_person_request::Model],
) -> anyhow::Result<PassingExtras> {
    let approvals = join_approvals(write.transaction(), pending.iter()).await?;
    let goal_owners = proposal_goal_owners(write.transaction(), pending).await?;
    let ids: Vec<_> = pending.iter().map(|row| row.id).collect();
    let holds = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active_for_requests(&ids)
        .await?;
    let accounts = pick_holder_accounts(write, require_stored_id(tenant)?, &holds).await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    Ok((approvals, goal_owners, holds, accounts, now))
}

fn owner_fallback_gate(row: &space_person_request::Model, owner: Uuid) -> bool {
    row.kind == "approval"
        && row.waits_on == Some(owner)
        && row
            .gate
            .as_ref()
            .and_then(|gate| gate["person_id"].as_str())
            .and_then(stored_id)
            .is_some_and(|person| person != owner)
}

async fn clear_lost_held_edits(
    tx: &DatabaseTransaction,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
) -> anyhow::Result<()> {
    if spaces.is_empty() {
        return Ok(());
    }
    let tenant_id = require_stored_id(tenant)?;
    let cap = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(tenant, &person.to_string())
        .await?
        .and_then(|row| row.space_role_cap);
    let lost: Vec<Uuid> = if matches!(cap.as_deref(), Some("contributor" | "viewer")) {
        spaces.to_vec()
    } else {
        let kept: HashSet<Uuid> = MemberRepository::builder()
            .connection(tx)
            .build()
            .person_roles_in_spaces(person, spaces)
            .await?
            .into_iter()
            .filter(|(_, role)| matches!(role.as_str(), "owner" | "admin"))
            .map(|(space, _)| space)
            .collect();
        spaces
            .iter()
            .copied()
            .filter(|space| !kept.contains(space))
            .collect()
    };
    KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .clear_held_edits_in_spaces(tenant_id, person, &lost)
        .await?;
    Ok(())
}

pub(super) async fn settle_passing_request(
    write: &mut Write<'_>,
    row: &mut space_person_request::Model,
    (hold, accounts): (Option<space_request_hold::Model>, &HashMap<Uuid, Uuid>),
    (now, cause, person): (DateTime<Utc>, &str, Uuid),
) -> anyhow::Result<()> {
    if let Some(hold) = hold.filter(|hold| hold.kind == "pick") {
        let why = if hold.holder_person_id != person || cause == "role_changed" {
            "no_longer_allowed"
        } else {
            "removed"
        };
        let action = HoldAction::Cancel(why);
        settle_or_take_back_hold_with(write, row, (now, action), (hold, Some(accounts))).await?;
    }
    if row.take_option_id.is_none() {
        // A task can be shared by several requests and reconciliation sees prior settlements.
        reconcile_request(write, row).await?;
    }
    Ok(())
}

async fn withdraw_returned_offers(
    write: &mut Write<'_>,
    tenant: &str,
    rows: Vec<space_person_request::Model>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let offerer_ids: Vec<String> = rows
        .iter()
        .flat_map(|row| {
            [Some(row.requested_by), row.waits_on]
                .into_iter()
                .flatten()
                .map(|id| id.to_string())
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names = people_names(write.transaction(), tenant, &offerer_ids).await?;
    let mut pairs = Vec::with_capacity(rows.len());
    for row in rows {
        let same_maker = row.waits_on == Some(row.requested_by);
        let key = if same_maker {
            row.requested_by
        } else {
            row.waits_on
                .ok_or_else(|| anyhow::anyhow!("Missing offer recipient"))?
        }
        .to_string();
        let name = names
            .get(&key)
            .ok_or_else(|| anyhow::anyhow!("Offerer name is missing"))?;
        let reason = if same_maker {
            crate::StoredReason::coded(
                "request_withdrawn.offerer_is_next_owner",
                message!(
                    messages,
                    "request-withdrawn-offerer-is-next-owner",
                    name = MessageValue::Text(name.clone())
                ),
            )
        } else {
            crate::StoredReason::coded(
                "request_withdrawn.already_owns_goal",
                message!(
                    messages,
                    "request-withdrawn-already-owns-goal",
                    name = MessageValue::Text(name.clone())
                ),
            )
        };
        pairs.push((row, reason));
    }
    withdraw_offer_rows(write, tenant, pairs, "offerer_is_next_owner", now).await?;
    Ok(())
}

async fn withdraw_removed_offers(
    write: &mut Write<'_>,
    tenant: &str,
    removed_person: Uuid,
    rows: Vec<space_person_request::Model>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let key = removed_person.to_string();
    let names = people_names(write.transaction(), tenant, from_ref(&key)).await?;
    let name = names
        .get(&key)
        .ok_or_else(|| anyhow::anyhow!("Removed member name is missing"))?;
    let reason = crate::StoredReason::coded(
        "request_withdrawn.member_removed",
        message!(
            messages,
            "request-withdrawn-member-removed",
            name = MessageValue::Text(name.clone())
        ),
    );
    let pairs = rows.into_iter().map(|row| (row, reason.clone())).collect();
    withdraw_offer_rows(write, tenant, pairs, "member_removed", now).await?;
    Ok(())
}

pub(super) async fn pass_rule_requests(
    write: &mut Write<'_>,
    tenant: &str,
    space: Uuid,
    requests: &mut [&mut space_person_request::Model],
) -> anyhow::Result<()> {
    if requests
        .iter()
        .all(|row| row.status != "pending" || row.waits_on.is_none())
    {
        return Ok(());
    }
    let roster = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_space(tenant, &space.to_string())
        .await?;
    let approvals = join_approvals(write.transaction(), requests.iter().map(|row| &**row)).await?;
    let (mut changes, mut assignments, mut handoffs, mut arrivals) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for row in requests.iter_mut() {
        let Some(person) = row.waits_on else {
            continue;
        };
        let Some((from, to, waiter)) = next_waiter(
            write,
            row,
            &roster,
            (person, None),
            (true, approvals.get(&row.id), None),
        )
        .await?
        else {
            continue;
        };
        let assignment = assignment_model(
            row.tenant_id,
            row.id,
            (from, to, None),
            ("role_changed", None),
        )?;
        push_handoff_arrivals(&mut arrivals, row, &assignment);
        assignments.push(assignment.into_active_model());
        changes.push((row.id, waiter));
        handoffs.push((
            crate::REQUEST_PASSED_ON,
            handoff_record(row, waiter, "role_changed"),
        ));
        row.waits_on = waiter;
    }
    commit_handoffs(
        write,
        tenant,
        WriteOperation::PassPersonRequest,
        &changes,
        (assignments, handoffs, arrivals),
    )
    .await
}

type HandoffItems = (
    Vec<space_request_assignment::ActiveModel>,
    Vec<(EventKind, (Refs, BTreeMap<String, Value>))>,
    Vec<NewArrival>,
);

pub(super) async fn commit_handoffs(
    write: &mut Write<'_>,
    tenant: &str,
    operation: WriteOperation,
    changes: &[(Uuid, Option<Uuid>)],
    (assignments, handoffs, arrivals): HandoffItems,
) -> anyhow::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .set_waiters(changes)
        .await?;
    RequestAssignmentRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(assignments)
        .await?;
    for (kind, (refs, metadata)) in handoffs {
        write.record_kind_metadata(operation, kind, tenant, (vec![refs], metadata));
    }
    write.queue_arrivals(require_stored_id(tenant)?, arrivals);
    Ok(())
}

pub(super) fn push_handoff_arrivals(
    arrivals: &mut Vec<NewArrival>,
    row: &space_person_request::Model,
    assignment: &space_request_assignment::Model,
) {
    if let Some(agent_id) = row.requester_agent_id {
        arrivals.push(NewArrival::handoff(
            (row.space_id, agent_id),
            row.id,
            row.from_task_id,
            assignment.id,
            assignment.created_at,
        ));
    }
    if let Some(person_id) = assignment.to_person_id {
        arrivals.push(NewArrival::request(
            row.space_id,
            person_id,
            row.id,
            row.from_task_id,
            assignment.created_at,
        ));
    }
}

pub(super) fn handoff_record(
    row: &space_person_request::Model,
    waiter: Option<Uuid>,
    cause: &str,
) -> (Refs, BTreeMap<String, Value>) {
    let mut refs = object_refs("request", row.id, row.space_id);
    if let Some(record) = refs.record.as_mut() {
        record.key = row
            .number
            .map(|number| format_key(KeyKind::Request, number));
    }
    (
        refs,
        [
            (
                "kind".to_owned(),
                json!(super::person_request_list::request_wire_kind(row)),
            ),
            ("blocking".to_owned(), json!(row.blocking)),
            ("before".to_owned(), json!({"waits_on": row.waits_on})),
            ("after".to_owned(), json!({"waits_on": waiter})),
            ("cause".to_owned(), json!(cause)),
        ]
        .into_iter()
        .chain(
            row.requester_agent_id
                .map(|id| (REQUEST_ASKER_AGENT.to_owned(), json!(id))),
        )
        .chain(row.goal_id.map(|id| ("goal_id".into(), json!(id))))
        .collect(),
    )
}

async fn next_waiter(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    roster: &[member::Model],
    (person, removing_lead): (Uuid, Option<Uuid>),
    (rule_change, approvals, goal_owner): (
        bool,
        Option<&Vec<space_agent_approval::Model>>,
        Option<Uuid>,
    ),
) -> anyhow::Result<Option<(Option<Uuid>, Option<Uuid>, Option<Uuid>)>> {
    if row.kind == "agent_join" {
        return Ok(super::agent_approval_departure::pass_join_lead(
            write,
            row,
            person,
            roster,
            approvals.map_or(&[], Vec::as_slice),
        )
        .await?
        .map(|(owner, waiter)| (Some(person), owner, waiter)));
    }
    let Some(successor) = planned_pass(
        row,
        roster,
        (person, removing_lead),
        &[],
        (rule_change, goal_owner),
    ) else {
        return Ok(None);
    };
    Ok(Some((row.waits_on, successor, successor)))
}

async fn join_approvals<'a>(
    transaction: &DatabaseTransaction,
    pending: impl Iterator<Item = &'a space_person_request::Model>,
) -> anyhow::Result<BTreeMap<Uuid, Vec<space_agent_approval::Model>>> {
    let ids: Vec<_> = pending
        .filter(|row| row.kind == "agent_join")
        .map(|row| row.id)
        .collect();
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    if !ids.is_empty() {
        let rows = AgentApprovalRepository::builder()
            .connection(transaction)
            .build()
            .for_requests(&ids)
            .await?;
        for row in rows {
            groups.entry(row.request_id).or_default().push(row);
        }
    }
    Ok(groups)
}

fn planned_pass(
    row: &space_person_request::Model,
    roster: &[member::Model],
    (person, removing_lead): (Uuid, Option<Uuid>),
    approvals: &[space_agent_approval::Model],
    (rule_change, goal_recipient): (bool, Option<Uuid>),
) -> Option<Option<Uuid>> {
    if row.kind == "agent_join" {
        return super::agent_approval_departure::plan_join_lead_pass(approvals, person, roster)
            .filter(|plan| !plan.admits)
            .map(|plan| plan.recipient);
    }
    // Only the asking agent's person may approve a control Approval, so it never moves on.
    if row.operation.is_some()
        || row.status != "pending"
        || row.waits_on != Some(person)
        || eligible(row, roster, rule_change)
    {
        return None;
    }
    if row.kind == "goal_proposal" || row.kind == "goal_change" || row.gate.is_some() {
        let recipient = goal_recipient.filter(|id| {
            *id != person
                && roster.iter().any(|member| {
                    member.account_id == *id
                        && member.space_id == row.space_id.unwrap_or_default()
                        && member.agent_id.is_none()
                        && member.role != "viewer"
                })
        });
        return Some(recipient.or_else(|| {
            row.space_id
                .and_then(|space| super::goals::goal_successor(roster, space, removing_lead).ok())
        }));
    }
    if let Some(preferred) = removing_lead {
        let mut candidate = row.clone();
        candidate.waits_on = Some(preferred);
        if eligible(&candidate, roster, rule_change) {
            return Some(Some(preferred));
        }
    }
    let next = roster
        .iter()
        .find(|member| member.role == "owner")
        .map(|member| member.account_id);
    Some(next)
}

pub(crate) enum PlannedRoster<'a> {
    Departs,
    DepartsWithOwners {
        new_owners: &'a [(Uuid, SpaceRole)],
    },
    Lowered {
        to: SpaceRole,
        new_owners: &'a [(Uuid, SpaceRole)],
    },
}

pub(crate) async fn preview_passing_requests(
    (write, now): (&Write<'_>, DateTime<Utc>),
    tenant: &str,
    space: Uuid,
    departing: (Uuid, PassingPlan<'_>),
    (withdrawn, change, goals): (
        &BTreeSet<Uuid>,
        PlannedRoster<'_>,
        &[crate::PassingGoalPreview],
    ),
) -> Result<(Vec<crate::PassingRequestsPreview>, u64), SpaceMemberError> {
    let transaction = write.transaction();
    let departed = (departing.0, withdrawn, now);
    let pending = previewed_requests(write.state(), transaction, &[space], departed).await?;
    if pending.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let mut roster = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(tenant, &space.to_string())
        .await?;
    apply_planned_roster(&mut roster, departing.0, change);
    let mut routing = PreviewRouting::read(transaction, &pending).await?;
    routing.goal_recipients.extend(
        goals
            .iter()
            .map(|goal| {
                Ok((
                    require_stored_id(&goal.goal_id)?,
                    require_stored_id(&goal.recipient.id)?,
                ))
            })
            .collect::<Result<Vec<_>, sea_orm::DbErr>>()?,
    );
    let mut counts = SpacePassingCounts::default();
    for row in &pending {
        if let Some(pass) = routing
            .plan_removal(write, row, &roster, (departing.0, &departing.1))
            .await?
        {
            counts.record(pass);
        }
    }
    let people = preview_recipients(transaction, tenant, counts.assigned.keys().copied()).await?;
    Ok((
        passing_request_groups(counts.assigned, &people),
        counts.withdrawn,
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PlannedHandoff {
    Pass(Option<Uuid>),
    Withdraw,
}

#[derive(Default)]
pub(crate) struct SpacePassingCounts {
    pub(crate) assigned: BTreeMap<Uuid, u64>,
    pub(crate) unassigned: u64,
    pub(crate) withdrawn: u64,
    pub(crate) withdrawn_names: Vec<super::DepartureRequestName>,
}

impl SpacePassingCounts {
    fn record(&mut self, handoff: PlannedHandoff) {
        match handoff {
            PlannedHandoff::Pass(Some(recipient)) => {
                *self.assigned.entry(recipient).or_default() += 1;
            }
            PlannedHandoff::Pass(None) => self.unassigned += 1,
            PlannedHandoff::Withdraw => self.withdrawn += 1,
        }
    }
}

struct PreviewRouting {
    goal_recipients: BTreeMap<Uuid, Uuid>,
    approvals: BTreeMap<Uuid, Vec<space_agent_approval::Model>>,
    rule_requests: HashSet<Uuid>,
}

impl PreviewRouting {
    async fn plan_removal(
        &self,
        write: &Write<'_>,
        row: &space_person_request::Model,
        roster: &[member::Model],
        (person, plan): (Uuid, &PassingPlan<'_>),
    ) -> Result<Option<PlannedHandoff>, SpaceMemberError> {
        let preferred = match plan {
            PassingPlan::Automatic { preferred, .. } => *preferred,
            PassingPlan::NamedRemoval { recipient, .. } if !has_own_departure_routing(row) => {
                return plan_named_removal(
                    write,
                    &row.tenant_id.to_string(),
                    (row, roster, self.rule_requests.contains(&row.id)),
                    (person, *recipient),
                )
                .await;
            }
            PassingPlan::NamedRemoval { lead, .. } => Some(*lead),
        };
        Ok(self.plan(row, roster, (person, preferred)))
    }

    async fn read(
        transaction: &DatabaseTransaction,
        pending: &[space_person_request::Model],
    ) -> anyhow::Result<Self> {
        Ok(Self {
            goal_recipients: proposal_goal_owners(transaction, pending)
                .await?
                .into_iter()
                .collect(),
            approvals: join_approvals(transaction, pending.iter()).await?,
            rule_requests: pending_rule_requests(transaction, pending).await?,
        })
    }

    fn plan(
        &self,
        row: &space_person_request::Model,
        roster: &[member::Model],
        departing: (Uuid, Option<Uuid>),
    ) -> Option<PlannedHandoff> {
        let pass = planned_pass(
            row,
            roster,
            departing,
            self.approvals.get(&row.id).map_or(&[], Vec::as_slice),
            (
                self.rule_requests.contains(&row.id),
                row.goal_id
                    .and_then(|id| self.goal_recipients.get(&id).copied()),
            ),
        )?;
        // An offer that would pass back to its maker is withdrawn instead of handed over.
        if returned_offer(
            row,
            pass,
            row.goal_id
                .and_then(|id| self.goal_recipients.get(&id).copied()),
        ) {
            return Some(PlannedHandoff::Withdraw);
        }
        Some(PlannedHandoff::Pass(pass))
    }
}

pub(crate) type SpacePromotions = BTreeMap<Uuid, Vec<(Uuid, SpaceRole)>>;

pub(crate) async fn preview_departure_handoffs(
    transaction: &DatabaseTransaction,
    pending: &[space_person_request::Model],
    roster: Vec<member::Model>,
    departing: Uuid,
    (promotions, catalogs): (&SpacePromotions, &Catalogs),
) -> anyhow::Result<BTreeMap<Uuid, SpacePassingCounts>> {
    let routing = PreviewRouting::read(transaction, pending).await?;
    let mut rosters = SpaceRosters::new();
    for member in roster {
        rosters.entry(member.space_id).or_default().push(member);
    }
    for (space, roster) in &mut rosters {
        apply_planned_roster(
            roster,
            departing,
            PlannedRoster::DepartsWithOwners {
                new_owners: promotions.get(space).map_or(&[], Vec::as_slice),
            },
        );
    }
    let mut counts = BTreeMap::<_, SpacePassingCounts>::new();
    for row in pending {
        if let Some(space) = row.space_id
            && let Some(pass) = routing.plan(
                row,
                rosters.get(&space).map_or(&[], Vec::as_slice),
                (departing, None),
            )
        {
            let group = counts.entry(space).or_default();
            group.record(pass);
            if pass == PlannedHandoff::Withdraw {
                group
                    .withdrawn_names
                    .push(super::departure_request_name(row, catalogs));
            }
        }
    }
    Ok(counts)
}

/// Turns one space's roster into the roster the planned change leaves.
pub(crate) fn apply_planned_roster(
    roster: &mut Vec<member::Model>,
    departing: Uuid,
    change: PlannedRoster<'_>,
) {
    let template = roster
        .iter()
        .find(|row| row.account_id == departing)
        .cloned();
    let new_owners = match change {
        PlannedRoster::Departs => {
            roster.retain(|row| row.account_id != departing);
            return;
        }
        PlannedRoster::DepartsWithOwners { new_owners } => {
            roster.retain(|row| row.account_id != departing);
            new_owners
        }
        PlannedRoster::Lowered { to, new_owners } => {
            if let Some(person) = roster.iter_mut().find(|row| row.account_id == departing) {
                person.role = to.as_str().to_owned();
            }
            new_owners
        }
    };
    let Some(template) = template else { return };
    if new_owners.is_empty() {
        return;
    }
    let existing: BTreeMap<_, _> = roster
        .iter()
        .enumerate()
        .map(|(index, member)| (member.account_id, index))
        .collect();
    let mut new_owners = new_owners.to_vec();
    new_owners.sort_unstable_by_key(|(id, _)| *id);
    for (id, role) in new_owners {
        let (role, own_role) = (
            role.as_str().to_owned(),
            SpaceRole::Owner.as_str().to_owned(),
        );
        if let Some(&index) = existing.get(&id) {
            (roster[index].role, roster[index].own_role) = (role, own_role);
        } else {
            roster.push(member::Model {
                account_id: id,
                role,
                own_role,
                ..template.clone()
            });
        }
    }
}

pub(crate) async fn preview_recipients(
    transaction: &DatabaseTransaction,
    tenant: &str,
    ids: impl Iterator<Item = Uuid>,
) -> anyhow::Result<BTreeMap<Uuid, crate::PreviewPerson>> {
    let people = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &ids.map(|id| id.to_string()).collect::<Vec<_>>())
        .await?;
    Ok(people
        .into_iter()
        .map(|person| {
            (
                person.id,
                crate::PreviewPerson {
                    id: person.id.to_string(),
                    username: person.username,
                    name: person.name,
                },
            )
        })
        .collect())
}

pub(crate) fn passing_request_groups(
    counts: BTreeMap<Uuid, u64>,
    people: &BTreeMap<Uuid, crate::PreviewPerson>,
) -> Vec<crate::PassingRequestsPreview> {
    let mut result: Vec<_> = counts
        .into_iter()
        .filter_map(|(id, count)| {
            let recipient = people.get(&id)?.clone();
            Some(crate::PassingRequestsPreview { count, recipient })
        })
        .collect();
    result.sort_by(|a, b| {
        (&a.recipient.username, &a.recipient.id).cmp(&(&b.recipient.username, &b.recipient.id))
    });
    result
}

type SpaceRosters = HashMap<Uuid, Vec<member::Model>>;

/// A holder who may no longer decide loses their Not me; one that closes its request counts now.
async fn take_back_lost_holds(
    write: &mut Write<'_>,
    pending: &mut [space_person_request::Model],
    person: Uuid,
    (rosters, rule_requests): (&SpaceRosters, &HashSet<Uuid>),
) -> Result<(), PersonRequestError> {
    let held: Vec<_> = pending
        .iter()
        .filter(|row| row.status == "resolved")
        .collect();
    let closing = closing_voids(write.transaction(), &held).await?;
    settle_held_voids(write, pending, |row, hold| {
        let roster = row.space_id.and_then(|space| rosters.get(&space));
        let rule_change = rule_requests.contains(&row.id);
        let lost = hold.holder_person_id == person
            && roster.is_some_and(|roster| !holder_may_wait(row, roster, hold, rule_change));
        match (lost, closing.contains(&row.id)) {
            (false, _) => HoldAction::Keep,
            (true, false) => HoldAction::TakeBack,
            // The holder can't Undo anymore, so it counts now.
            (true, true) => HoldAction::Freeze,
        }
    })
    .await?;
    Ok(())
}

pub(super) async fn pending_departure_requests(
    transaction: &DatabaseTransaction,
    spaces: &[Uuid],
    person: Uuid,
) -> Result<(Vec<space_person_request::Model>, BTreeSet<Uuid>), DbErr> {
    // Read held gates first so a concurrent settlement is seen here or in pending_waiting_on.
    let held = RequestHoldRepository::builder()
        .connection(transaction)
        .build()
        .held_gate_approvals(spaces)
        .await?;
    let (mut pending, waiting) = departing_requests(transaction, spaces, person).await?;
    let ids: BTreeSet<_> = pending.iter().map(|row| row.id).collect();
    pending.extend(held.into_iter().filter(|row| !ids.contains(&row.id)));
    Ok((pending, waiting))
}

async fn pending_rosters(
    write: &Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
) -> anyhow::Result<(
    Vec<space_person_request::Model>,
    BTreeSet<Uuid>,
    SpaceRosters,
    HashSet<Uuid>,
)> {
    let transaction = write.transaction();
    let members = MemberRepository::builder().connection(transaction).build();
    let (pending, waiting) = pending_departure_requests(transaction, spaces, person).await?;
    if pending.is_empty() {
        return Ok((Vec::new(), waiting, HashMap::new(), HashSet::new()));
    }
    let mut rosters: SpaceRosters = spaces.iter().map(|space| (*space, Vec::new())).collect();
    for member in members.active_in_spaces(tenant, spaces).await? {
        rosters.entry(member.space_id).or_default().push(member);
    }
    let request_tasks = TaskRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(
            &pending
                .iter()
                .filter_map(|r| r.from_task_id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let mut goals: Vec<_> = pending
        .iter()
        .filter_map(|row| row.goal_id)
        .chain(request_tasks.iter().filter_map(|t| t.goal_id))
        .collect();
    goals.sort();
    goals.dedup();
    GoalRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_ids(&goals)
        .await?;
    if !write.time_is_fixed() {
        super::goals::hold_after_close(write, &goals).await?;
    }
    let mut tasks: Vec<_> = pending.iter().filter_map(|row| row.from_task_id).collect();
    tasks.sort();
    tasks.dedup();
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(&tasks)
        .await?;
    let ids: Vec<_> = pending.iter().map(|row| row.id).collect();
    lock_held_void_entries(transaction, &ids).await?;
    let pending = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .locked_ids(&ids)
        .await?;
    let rule_requests = pending_rule_requests(transaction, &pending).await?;
    Ok((pending, waiting, rosters, rule_requests))
}

/// The requests a change to `person`'s roles may touch: those waiting on them, and those they hold
/// a Not me on, whoever they wait on. The second set holds the IDs of the first.
pub(super) async fn departing_requests(
    transaction: &DatabaseTransaction,
    spaces: &[Uuid],
    person: Uuid,
) -> Result<(Vec<space_person_request::Model>, BTreeSet<Uuid>), DbErr> {
    let mut rows = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_waiting_on(spaces, person)
        .await?;
    let waiting: BTreeSet<_> = rows.iter().map(|row| row.id).collect();
    let held = RequestHoldRepository::builder()
        .connection(transaction)
        .build()
        .held_by(spaces, person)
        .await?;
    rows.extend(held.into_iter().filter(|row| !waiting.contains(&row.id)));
    Ok((rows, waiting))
}

/// Locks the entries that settling these requests' held Not me may write, before the requests.
pub(super) async fn lock_held_void_entries(
    transaction: &DatabaseTransaction,
    requests: &[Uuid],
) -> Result<(), DbErr> {
    let entries = RequestHoldRepository::builder()
        .connection(transaction)
        .build()
        .held_void_entries(requests)
        .await?;
    KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(&entries)
        .await
}

/// The requests that wait on `departing` at `now`, for a preview: a due pick has answered one, and
/// a due Not me has reopened one onto them.
pub(crate) async fn previewed_requests(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    spaces: &[Uuid],
    (departing, withdrawn, now): (Uuid, &BTreeSet<Uuid>, DateTime<Utc>),
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let (mut rows, waiting) = departing_requests(transaction, spaces, departing).await?;
    rows.retain(|row| !withdrawn.contains(&row.id));
    if rows.is_empty() {
        return Ok(rows);
    }
    let effective = effectively_pending_ids(state, transaction, &rows, now).await?;
    rows.retain(|row| effective.contains(&row.id));
    for row in &mut rows {
        if row.status == "resolved" {
            apply_due_void(row, departing);
        }
    }
    rows.retain(|row| {
        row.status == "pending" && (waiting.contains(&row.id) || row.waits_on == Some(departing))
    });
    Ok(rows)
}

pub(super) async fn pending_rule_requests(
    transaction: &DatabaseTransaction,
    pending: &[space_person_request::Model],
) -> anyhow::Result<HashSet<Uuid>> {
    let knowledge_ids: Vec<_> = pending
        .iter()
        .filter(|row| row.kind == "knowledge")
        .map(|row| row.id)
        .collect();
    if knowledge_ids.is_empty() {
        return Ok(HashSet::new());
    }
    // A held Not me's declined proposal is pending again once it settles.
    let voided: BTreeSet<_> = RequestHoldRepository::builder()
        .connection(transaction)
        .build()
        .active_for_requests(&knowledge_ids)
        .await?
        .into_values()
        .filter_map(|hold| hold.decision_id.filter(|_| hold.kind == "not_me"))
        .collect();
    Ok(KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .children(&knowledge_ids)
        .await?
        .into_iter()
        .filter_map(|(child, entry)| {
            let open = child.status == "pending"
                || child.decision_id.is_some_and(|id| voided.contains(&id));
            (open
                && entry
                    .is_some_and(|entry| super::knowledge_rules::is_rule_change(&entry, &child)))
            .then_some(child.request_id)
        })
        .collect())
}

/// Whether a held Not me's holder could be waited on once it settles.
pub(super) fn holder_may_wait(
    request: &space_person_request::Model,
    roster: &[member::Model],
    hold: &space_request_hold::Model,
    rule_change: bool,
) -> bool {
    let mut settled = request.clone();
    settled.waits_on = Some(hold.holder_person_id);
    eligible(&settled, roster, rule_change)
}

pub(super) fn eligible(
    request: &space_person_request::Model,
    roster: &[member::Model],
    rule_change: bool,
) -> bool {
    request.waits_on.is_none()
        || roster.iter().any(|member| {
            Some(member.account_id) == request.waits_on
                && (matches!(member.role.as_str(), "owner" | "admin")
                    || (!rule_change
                        && member.role == "contributor"
                        && (matches!(
                            request.kind.as_str(),
                            "ownership"
                                | "blocked_goal"
                                | "achievement"
                                | "goal_proposal"
                                | "goal_change"
                                | "approval"
                                | "question"
                        ) || request.reverses_decision.is_some()
                            || member.account_id != request.requested_by)))
        })
}

async fn proposal_goal_owners(
    tx: &DatabaseTransaction,
    pending: &[space_person_request::Model],
) -> Result<HashMap<Uuid, Uuid>, DbErr> {
    let ids: Vec<_> = pending
        .iter()
        .filter(|r| {
            matches!(
                r.kind.as_str(),
                "goal_proposal" | "goal_change" | "ownership"
            ) || r.gate.is_some()
        })
        .filter_map(|r| r.goal_id)
        .collect();
    Ok(GoalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|goal| (goal.id, goal.owner_person_id))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending_join(space_id: Uuid, requested_by: Uuid) -> space_person_request::Model {
        space_person_request::Model {
            id: Uuid::now_v7(),
            tenant_id: Uuid::now_v7(),
            space_id: Some(space_id),
            number: Some(1),
            link_token: "token".into(),
            requested_by,
            requester_agent_id: None,
            operation: None,
            arguments: None,
            opened_for_join: true,
            reverses_decision: None,
            from_task_id: None,
            from_task_deleted: false,
            open_task_id: None,
            goal_id: None,
            gate: None,
            waits_on: None,
            status: "pending".into(),
            kind: "agent_join".into(),
            cause: None,
            reason: None,
            reason_code: None,
            reason_values: None,
            decided_by: None,
            decided_at: None,
            created_at: Utc::now().fixed_offset(),
            host_kind: None,
            host_target: None,
            host_target_kind: None,
            host_words: None,
            target_version: 1,
            blocking: false,
            words_removed: false,
            words_removed_notice_pending: false,
            if_no_answer_at: None,
            options: None,
            values: None,
            details: None,
            decision_id: None,
            resolution_option_id: None,
            take_option_id: None,
            take_ended_at: None,
            picked_up_at: None,
            reminded_at: None,
            text_folded: String::new(),
            prompt: None,
            why: None,
            meanwhile: None,
            if_no_answer_text: None,
            decided_device: None,
            decided_tool: None,
            decided_channel: None,
            resolution_decision: None,
            resolution_text: None,
            opened_by: None,
            opened_at: None,
            opening_id: None,
            acknowledged_for: None,
            acknowledged_decision_id: None,
        }
    }

    #[test]
    fn record_passing_row_counts_assignment_recipient_not_waiter() {
        let (space, from, to, waiter, requester) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let mut state = PassingBatch {
            org_departure: true,
            ..PassingBatch::default()
        };
        let row = pending_join(space, requester);
        record_passing_row(
            &mut state,
            row.clone(),
            (space, Some(from), Some(to), Some(waiter)),
            ("person_removed", None),
        )
        .unwrap();
        record_passing_row(
            &mut state,
            row,
            (space, Some(from), None, Some(waiter)),
            ("person_removed", None),
        )
        .unwrap();
        assert_eq!(state.departure_summary.get(&(space, to)), Some(&1));
        assert_eq!(state.departure_summary.get(&(space, waiter)), None);
        assert_eq!(state.assignments.len(), 2);
        assert_eq!(state.changes.len(), 2);
        assert_eq!(state.changes[0].1, Some(waiter));
    }
}
