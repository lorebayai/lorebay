use crate::domain::request_routing::{PlannedRoster, apply_planned_roster};
use crate::domain::{goal_successor, pass_ineligible_goals};
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use sea_orm::{DatabaseTransaction, Set, prelude::DateTimeWithTimeZone};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::agent_approval_departure::{plan_host_join_withdrawals, withdraw_host_joins};
use crate::domain::request_routing::{
    SpacePassingCounts, pass_ineligible_requests, passing_request_groups,
    preview_departure_handoffs, preview_recipients, previewed_requests,
};
use crate::domain::space_state::open_spaces;
use crate::domain::stored::require_stored_id;
use crate::domain::{
    SponsoredDeparturePreview, live_database_now, preview_org_sponsored_agent_departures,
    readable_work_spaces,
};
use crate::entity::{member, space_person, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    DepartureSpaces, GoalRepository, MemberRepository, OutsideAsker, PersonRepository,
    PersonRequestRepository, SpaceRepository, TenantRepository,
};
use crate::{
    AgentRemovalPreview, CallContext, CallOperation, CallTarget, Caller, LibraryState, MEMBER_LEFT,
    MEMBER_REMOVED, PreviewPerson, SpaceAccessError, SpaceEntry, SpaceRole, TargetKind, Write,
    WriteOperation, end_org_sponsored_agent_work, lock_tenant_for_person_change,
    pending_outside_requests, withdraw_outside_requests,
};

use super::PersonMemberRoles;

#[derive(Clone, Copy)]
enum LockMode {
    ForWrite,
    ReadOnly,
}

/// Checks goal succession before deferred person removal, holding tenant, person, member and goal locks until commit.
pub async fn check_person_goal_departure(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
) -> Result<(), SpaceAccessError> {
    lock_tenant_for_person_change(transaction, tenant).await?;
    let people = PersonRepository::builder().connection(transaction).build();
    let Some(departing) = people.lock_by_id(tenant, person).await? else {
        return Ok(());
    };
    if departing.removed_at.is_some() {
        return Ok(());
    }
    let members = MemberRepository::builder().connection(transaction).build();
    let memberships = members.memberships(person).await?;
    let spaces = departure_spaces(transaction, tenant, person, &memberships).await?;
    members.lock_spaces(&spaces).await?;
    let departing = (Some(departing.id), None);
    goal_departure_roster_inner(
        state,
        transaction,
        (tenant, &spaces),
        departing,
        LockMode::ForWrite,
    )
    .await?;
    Ok(())
}

/// Checks goal succession from a read-only snapshot without taking any row locks.
pub async fn check_person_goal_departure_read(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
) -> Result<(), SpaceAccessError> {
    if TenantRepository::builder()
        .connection(transaction)
        .build()
        .by_id(tenant)
        .await?
        .is_none()
    {
        return Ok(());
    }
    let people = PersonRepository::builder().connection(transaction).build();
    let Some(departing) = people.by_id(tenant, person).await? else {
        return Ok(());
    };
    if departing.removed_at.is_some() {
        return Ok(());
    }
    let members = MemberRepository::builder().connection(transaction).build();
    let memberships = members.memberships(person).await?;
    let spaces = departure_spaces(transaction, tenant, person, &memberships).await?;
    let departing = (Some(departing.id), None);
    goal_departure_roster_inner(
        state,
        transaction,
        (tenant, &spaces),
        departing,
        LockMode::ReadOnly,
    )
    .await?;
    Ok(())
}

pub(crate) async fn goal_departure_roster(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    tenant: &str,
    spaces: &[Uuid],
    (departing, planned): (Option<Uuid>, Option<(Uuid, PlannedRoster<'_>)>),
) -> Result<Vec<member::Model>, SpaceAccessError> {
    goal_departure_roster_inner(
        state,
        transaction,
        (tenant, spaces),
        (departing, planned),
        LockMode::ForWrite,
    )
    .await
}

async fn goal_departure_roster_inner(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, spaces): (&str, &[Uuid]),
    (departing, planned): (Option<Uuid>, Option<(Uuid, PlannedRoster<'_>)>),
    mode: LockMode,
) -> Result<Vec<member::Model>, SpaceAccessError> {
    let mut roster = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_spaces(tenant, spaces)
        .await?;
    // A preview applies the write's change first, so it reads the roster the write will read.
    if let Some((person, change)) = planned {
        apply_planned_roster(&mut roster, person, change);
    }
    let mut excluded = state
        .pending_account_deletion_people_in(transaction, require_stored_id(tenant)?)
        .await?;
    excluded.extend(departing);
    if excluded.is_empty() {
        return Ok(roster);
    }
    let memberships: Vec<_> = roster
        .iter()
        .filter(|row| excluded.contains(&row.account_id))
        .cloned()
        .collect();
    roster.retain(|row| !excluded.contains(&row.account_id));
    let (promotions, people) =
        planned_owner_promotions(transaction, tenant, &memberships, &roster, &excluded).await?;
    let people = people.iter().map(|row| (row.id, row)).collect();
    let mut promoted = Vec::new();
    for (space, person) in promotions {
        if owner_roles(&people, person)?.authorized() == SpaceRole::Owner {
            promoted.push((space, person));
        }
    }
    let goals_repo = GoalRepository::builder().connection(transaction).build();
    let goals = match mode {
        LockMode::ForWrite => goals_repo.owned_in_spaces(spaces, &excluded).await?,
        LockMode::ReadOnly => goals_repo.owned_in_spaces_read(spaces, &excluded).await?,
    };
    for goal in goals {
        let promoted = promoted
            .iter()
            .find(|(space, _)| *space == goal.space_id)
            .map(|(_, person)| *person);
        goal_successor(&roster, goal.space_id, promoted)?;
    }
    Ok(roster)
}

pub(crate) async fn depart_memberships(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    cause: &str,
) -> Result<crate::AgentDeparture, crate::PersonError> {
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    let mut memberships = repository.memberships(person).await?;
    memberships.sort_by_key(|member| member.space_id);
    let spaces = departure_spaces(write.transaction(), tenant, person, &memberships).await?;
    repository.lock_spaces(&spaces).await?;
    open_spaces(write, &spaces, SpaceEntry::Other).await?;
    // Discovery supplies lock IDs only; promotion uses the membership state after those locks.
    memberships = repository.memberships(person).await?;
    let roster = repository.active_in_spaces(tenant, &spaces).await?;
    let (promotions, people) =
        planned_owner_promotions(write.transaction(), tenant, &memberships, &roster, &[]).await?;
    assign_owners(write, tenant, &promotions, &roster, &people).await?;
    let departed_person = require_stored_id(person)?;
    pass_ineligible_goals(
        write,
        tenant,
        &spaces,
        (departed_person, Some(departed_person)),
        (cause, None),
    )
    .await?;
    let locked = spaces.iter().copied().collect::<BTreeSet<_>>();
    let effects = end_org_sponsored_agent_work(write, tenant, person, cause, &locked).await?;
    withdraw_host_joins(write, tenant, person, cause).await?;
    remove_departed_memberships(write.transaction(), person, &memberships).await?;
    let kind = if cause == "person_left" {
        MEMBER_LEFT
    } else {
        MEMBER_REMOVED
    };
    for member in memberships.iter().filter(|row| row.state == "active") {
        write.record_kind_metadata(
            WriteOperation::RemovePerson,
            kind,
            tenant,
            (
                vec![object_refs(
                    "person",
                    member.account_id,
                    Some(member.space_id),
                )],
                [("before_state".into(), serde_json::json!("active"))].into(),
            ),
        );
    }
    pass_departed_records(write, tenant, &spaces, person, cause).await?;
    Ok(effects)
}

pub(super) async fn planned_owner_promotions(
    transaction: &DatabaseTransaction,
    tenant: &str,
    memberships: &[member::Model],
    roster: &[member::Model],
    excluded: &[Uuid],
) -> anyhow::Result<(Vec<(Uuid, Uuid)>, Vec<space_person::Model>)> {
    let mut rosters = BTreeMap::<_, Vec<_>>::new();
    for member in roster {
        rosters.entry(member.space_id).or_default().push(member);
    }
    let successors: Vec<_> = memberships
        .iter()
        .filter(|row| row.role == "owner")
        .filter_map(|row| {
            let roster = rosters.get(&row.space_id).map_or(&[][..], Vec::as_slice);
            local_owner_successors(roster, row.account_id)
                .map(|admins| (row.space_id, row.account_id, admins))
        })
        .collect();
    let people = PersonRepository::builder().connection(transaction).build();
    let ids: Vec<_> = successors
        .iter()
        .flat_map(|(_, _, ids)| ids.iter().map(ToString::to_string))
        .collect();
    let mut people_by_id = people.by_ids(tenant, &ids).await?;
    let mut fallback = if successors.iter().any(|(_, _, admins)| admins.is_empty()) {
        people.ownerless_candidates(tenant).await?
    } else {
        Vec::new()
    };
    fallback.retain(|person| !excluded.contains(&person.id));
    let promotions = successors
        .into_iter()
        .flat_map(|(space, departing, admins)| {
            let candidates = if admins.is_empty() {
                ownerless_successors(&fallback, departing)
            } else {
                admins
            };
            candidates.into_iter().map(move |person| (space, person))
        })
        .collect();
    people_by_id.extend(fallback);
    Ok((promotions, people_by_id))
}

#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentWorkItem {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentWorkPreview {
    #[builder(default = Vec::new())]
    pub working: Vec<String>,
    #[builder(default = Vec::new())]
    pub planned: Vec<AgentWorkItem>,
    #[builder(default = Vec::new())]
    pub goals: Vec<AgentWorkItem>,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DetailedPersonDeparturePreview {
    pub departure: PersonDeparturePreview,
    #[builder(default = BTreeMap::new())]
    pub agent_work: BTreeMap<String, AgentWorkPreview>,
}

#[derive(Clone, Debug, Default)]
pub struct PersonDeparturePreview {
    pub agents: Vec<AgentRemovalPreview>,
    pub private_work: Option<PrivateAgentWorkPreview>,
    pub withdrawn_requests: Vec<SpaceWithdrawnRequestsPreview>,
    pub passing_requests: Vec<SpacePassingRequestsPreview>,
    pub private_requests: Option<PrivateRequestsPreview>,
}

#[derive(Clone, Debug, Default)]
pub struct PrivateAgentWorkPreview {
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
    pub goals_released: u64,
    pub spaces: u64,
}

#[derive(Clone, Debug)]
pub struct SpaceWithdrawnRequestsPreview {
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    pub count: u64,
}

#[derive(Clone, Debug)]
pub struct SpacePassingRequestsPreview {
    pub space_id: String,
    pub space_name: String,
    pub count: u64,
    pub recipient: Option<PreviewPerson>,
}

#[derive(Clone, Debug, Default)]
pub struct PrivateRequestsPreview {
    pub count: u64,
    pub unassigned: u64,
    pub spaces: u64,
}

/// Projects org departure in an authorized read snapshot without exposing work from spaces outside the caller's memberships.
pub async fn preview_person_departure(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
) -> anyhow::Result<PersonDeparturePreview> {
    Ok(
        preview_person_departure_detailed(state, transaction, caller, person)
            .await?
            .departure,
    )
}

/// Projects org departure with per-agent visible task and goal labels for account deletion preview.
pub async fn preview_person_departure_detailed(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
) -> anyhow::Result<DetailedPersonDeparturePreview> {
    let tenant = &caller.tenant_id;
    let now = live_database_now(transaction).await?;
    let mut sponsored =
        preview_org_sponsored_agent_departures(state, transaction, caller, person, now).await?;
    let mut listed = plan_host_join_withdrawals(
        transaction,
        tenant,
        require_stored_id(person)?,
        (&sponsored.ended_members, &sponsored.withdrawn),
    )
    .await?;
    sponsored.withdrawn.extend(listed.iter().map(|row| row.id));
    let asker = OutsideAsker::Person(require_stored_id(person)?);
    let outside = pending_outside_requests(transaction, tenant, asker, now).await?;
    listed.extend(
        outside
            .into_iter()
            .filter(|row| sponsored.withdrawn.insert(row.id)),
    );
    let handoffs = preview_handoffs(
        state,
        transaction,
        (tenant, person),
        (&sponsored.withdrawn, now),
    )
    .await?;
    let affected: Vec<_> = listed
        .iter()
        .filter_map(|row| row.space_id)
        .chain(handoffs.keys().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let visible = departure_space_names(transaction, tenant, caller.person_id(), &affected).await?;
    let (withdrawn_requests, passing_requests, private_requests) = render_readable_requests(
        state,
        transaction,
        caller,
        (&mut sponsored, listed, handoffs, &visible),
    )
    .await?;
    sponsored.private_work.spaces = sponsored.private_spaces.len() as u64;
    let agent_work = sponsored
        .agent_work
        .into_iter()
        .map(|(id, work)| (id.to_string(), work))
        .collect();
    Ok(DetailedPersonDeparturePreview {
        departure: PersonDeparturePreview {
            agents: sponsored.agents,
            private_work: (sponsored.private_work.spaces > 0).then_some(sponsored.private_work),
            withdrawn_requests,
            passing_requests,
            private_requests,
        },
        agent_work,
    })
}

async fn render_readable_requests(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (sponsored, listed, handoffs, visible): (
        &mut SponsoredDeparturePreview,
        Vec<space_person_request::Model>,
        BTreeMap<Uuid, SpacePassingCounts>,
        &BTreeMap<Uuid, String>,
    ),
) -> anyhow::Result<(
    Vec<SpaceWithdrawnRequestsPreview>,
    Vec<SpacePassingRequestsPreview>,
    Option<PrivateRequestsPreview>,
)> {
    let visible_ids: Vec<_> = visible.keys().copied().collect();
    let (_, readable, _) = readable_work_spaces(state, transaction, caller, &visible_ids).await?;
    let allowed_visible: BTreeMap<_, _> = visible
        .iter()
        .filter(|(id, _)| readable.contains(&id.to_string()))
        .map(|(id, name)| (*id, name.clone()))
        .collect();
    let mut allowed_listed = Vec::with_capacity(listed.len());
    for row in listed {
        let allowed = match row.space_id {
            Some(id) => !visible.contains_key(&id) || readable.contains(&id.to_string()),
            None => is_request_readable(state, transaction, caller, row.id).await?,
        };
        if allowed {
            allowed_listed.push(row);
        }
    }
    let allowed_handoffs: BTreeMap<_, _> = handoffs
        .into_iter()
        .filter(|(id, _)| !visible.contains_key(id) || readable.contains(&id.to_string()))
        .collect();
    let withdrawn = render_withdrawals(sponsored, &allowed_listed, &allowed_visible);
    let (passing, private) = render_handoffs(
        transaction,
        &caller.tenant_id,
        allowed_handoffs,
        &allowed_visible,
    )
    .await?;
    Ok((withdrawn, passing, private))
}

async fn is_request_readable(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    request_id: Uuid,
) -> anyhow::Result<bool> {
    let id = request_id.to_string();
    let call = CallContext {
        caller,
        operation: CallOperation::Read("get_request"),
        target: CallTarget::Object(TargetKind::Request, &id),
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    Ok(state.allow_call(transaction, &call).await?.is_ok())
}

async fn departure_space_names(
    transaction: &DatabaseTransaction,
    tenant: &str,
    viewer: &str,
    affected: &[Uuid],
) -> anyhow::Result<BTreeMap<Uuid, String>> {
    let ids: Vec<_> = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_spaces_and_account(affected, viewer)
        .await?
        .into_iter()
        .map(|row| row.space_id)
        .collect();
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .names_in(tenant, &ids)
        .await?
        .into_iter()
        .collect())
}

fn render_withdrawals(
    sponsored: &mut SponsoredDeparturePreview,
    requests: &[space_person_request::Model],
    visible: &BTreeMap<Uuid, String>,
) -> Vec<SpaceWithdrawnRequestsPreview> {
    let mut withdrawals = BTreeMap::<Option<Uuid>, u64>::new();
    for request in requests {
        if let Some(id) = request.space_id.filter(|id| !visible.contains_key(id)) {
            sponsored.private_spaces.insert(id);
            sponsored.private_work.requests_withdrawn += 1;
        } else {
            *withdrawals.entry(request.space_id).or_default() += 1;
        }
    }
    withdrawals
        .into_iter()
        .map(|(id, count)| SpaceWithdrawnRequestsPreview {
            space_id: id.map(|id| id.to_string()),
            space_name: id.and_then(|id| visible.get(&id)).cloned(),
            count,
        })
        .collect()
}

async fn preview_handoffs(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, person): (&str, &str),
    (withdrawn, now): (&BTreeSet<Uuid>, DateTime<Utc>),
) -> anyhow::Result<BTreeMap<Uuid, SpacePassingCounts>> {
    let person_id = require_stored_id(person)?;
    let members = MemberRepository::builder().connection(transaction).build();
    let memberships = members.memberships(person).await?;
    let affected = departure_spaces(transaction, tenant, person, &memberships).await?;
    let departing = (person_id, withdrawn, now);
    let pending = previewed_requests(state, transaction, &affected, departing).await?;
    if pending.is_empty() {
        return Ok(BTreeMap::new());
    }
    let spaces: Vec<_> = pending
        .iter()
        .filter_map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let roster = members.active_in_spaces(tenant, &spaces).await?;
    let memberships: Vec<_> = memberships
        .into_iter()
        .filter(|row| spaces.binary_search(&row.space_id).is_ok())
        .collect();
    let (promotions, people) =
        planned_owner_promotions(transaction, tenant, &memberships, &roster, &[]).await?;
    let people = people.iter().map(|row| (row.id, row)).collect();
    let mut new_owners = BTreeMap::<Uuid, Vec<_>>::new();
    for (space, successor) in promotions {
        let roles = owner_roles(&people, successor)?;
        new_owners
            .entry(space)
            .or_default()
            .push((successor, roles.authorized()));
    }
    preview_departure_handoffs(transaction, &pending, roster, person_id, &new_owners).await
}

async fn render_handoffs(
    transaction: &DatabaseTransaction,
    tenant: &str,
    handoffs: BTreeMap<Uuid, SpacePassingCounts>,
    names: &BTreeMap<Uuid, String>,
) -> anyhow::Result<(
    Vec<SpacePassingRequestsPreview>,
    Option<PrivateRequestsPreview>,
)> {
    let mut visible = Vec::new();
    let mut private = PrivateRequestsPreview::default();
    for (id, counts) in handoffs {
        if let Some(name) = names.get(&id) {
            visible.push((name, id, counts));
        } else {
            private.count += counts.assigned.values().sum::<u64>();
            private.unassigned += counts.unassigned;
            private.spaces += 1;
        }
    }
    visible.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let recipients = preview_recipients(
        transaction,
        tenant,
        visible
            .iter()
            .flat_map(|(_, _, counts)| counts.assigned.keys().copied()),
    )
    .await?;
    let mut passing = Vec::new();
    for (name, id, counts) in visible {
        passing.extend(
            passing_request_groups(counts.assigned, &recipients)
                .into_iter()
                .map(|group| passing_preview(id, name, group.count, Some(group.recipient))),
        );
        if counts.unassigned > 0 {
            passing.push(passing_preview(id, name, counts.unassigned, None));
        }
    }
    Ok((passing, (private.spaces > 0).then_some(private)))
}

fn owner_roles(
    people: &BTreeMap<Uuid, &space_person::Model>,
    id: Uuid,
) -> anyhow::Result<PersonMemberRoles> {
    let person = people
        .get(&id)
        .ok_or_else(|| anyhow::anyhow!("Missing successor person"))?;
    Ok(PersonMemberRoles::of(person, SpaceRole::Owner)?)
}

fn passing_preview(
    space: Uuid,
    name: &str,
    count: u64,
    recipient: Option<PreviewPerson>,
) -> SpacePassingRequestsPreview {
    SpacePassingRequestsPreview {
        space_id: space.to_string(),
        space_name: name.to_owned(),
        count,
        recipient,
    }
}

async fn remove_departed_memberships(
    transaction: &DatabaseTransaction,
    person: &str,
    memberships: &[member::Model],
) -> anyhow::Result<()> {
    let member_repo = MemberRepository::builder().connection(transaction).build();
    member_repo
        .remove_people_by_accounts(&[person.to_owned()], lorebay_types::now_millis()?)
        .await?;
    // Each departed membership rotates independently to its own fresh UUIDv7 revision.
    for membership in memberships {
        member_repo
            .rotate_context_revision(membership.tenant_id, membership.id, Uuid::now_v7())
            .await?;
    }
    Ok(())
}

async fn departure_spaces(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
    memberships: &[member::Model],
) -> anyhow::Result<Vec<Uuid>> {
    let approvals = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_agent_approvals(tenant, require_stored_id(person)?)
        .await?;
    let request_ids: Vec<Uuid> = approvals.iter().map(|request| request.id).collect();
    let attached_spaces: Vec<Uuid> = if request_ids.is_empty() {
        Vec::new()
    } else {
        let rows = crate::repository::AgentApprovalRepository::builder()
            .connection(transaction)
            .build()
            .for_requests(&request_ids)
            .await?;
        let member_ids: Vec<Uuid> = rows.iter().map(|row| row.member_id).collect();
        MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_ids(&member_ids)
            .await?
            .into_iter()
            .map(|member| member.space_id)
            .collect()
    };
    let scope = DepartureSpaces::Tenant(require_stored_id(tenant)?, None);
    let sponsored = MemberRepository::builder()
        .connection(transaction)
        .build()
        .current_agents(scope, None, Some(require_stored_id(person)?))
        .await?;
    let agents = sponsored
        .iter()
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_for_departure(&[], &[], &agents, scope)
        .await?;
    let spaces: Vec<_> = memberships
        .iter()
        .map(|member| member.space_id)
        .chain(approvals.iter().filter_map(|request| request.space_id))
        .chain(attached_spaces)
        .chain(sponsored.iter().map(|row| row.space_id))
        .chain(requests.iter().filter_map(|row| row.space_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(spaces)
}

pub(crate) async fn assign_owners(
    write: &mut Write<'_>,
    tenant: &str,
    promotions: &[(Uuid, Uuid)],
    roster: &[member::Model],
    people: &[space_person::Model],
) -> anyhow::Result<()> {
    if promotions.is_empty() {
        return Ok(());
    }
    let roster: BTreeMap<_, _> = roster
        .iter()
        .map(|member| ((member.space_id, member.account_id), member))
        .collect();
    let missing: Vec<_> = promotions
        .iter()
        .copied()
        .filter(|pair| !roster.contains_key(pair))
        .collect();
    let removed = removed_owner_rows(write.transaction(), &missing).await?;
    let (mut reactivated, mut existing, mut additions) = (Vec::new(), Vec::new(), Vec::new());
    let mut records = Vec::new();
    let people = people.iter().map(|row| (row.id, row)).collect();
    let timestamp = write.clock_time().fixed_offset();
    for &(space, person) in promotions {
        let roles = owner_roles(&people, person)?;
        let operation = if let Some(member) = roster.get(&(space, person)) {
            existing.push((member.id, roles));
            WriteOperation::ChangeMember
        } else {
            if let Some(id) = removed.get(&(space, person)) {
                reactivated.push((*id, roles));
            } else {
                additions.push(owner_membership(
                    require_stored_id(tenant)?,
                    space,
                    person,
                    roles,
                    timestamp,
                ));
            }
            WriteOperation::AddMember
        };
        records.push((operation, space, person));
    }
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    repository.update_person_roles(&existing, timestamp).await?;
    repository
        .reactivate_owners(&reactivated, timestamp)
        .await?;
    repository.insert_many(additions).await?;
    // Each promotion keeps its own record in promotion order.
    for (operation, space, person) in records {
        write.record(
            operation,
            tenant,
            vec![object_refs("person", person, Some(space))],
        );
    }
    Ok(())
}

async fn removed_owner_rows(
    transaction: &DatabaseTransaction,
    promotions: &[(Uuid, Uuid)],
) -> anyhow::Result<BTreeMap<(Uuid, Uuid), Uuid>> {
    let repository = MemberRepository::builder().connection(transaction).build();
    let spaces: Vec<_> = promotions
        .iter()
        .map(|(space, _)| *space)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let people: Vec<_> = promotions
        .iter()
        .map(|(_, person)| *person)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let removed: BTreeMap<_, _> = repository
        .removed_people_in_spaces(&spaces, &people)
        .await?
        .into_iter()
        .map(|member| ((member.space_id, member.account_id), member.id))
        .collect();
    Ok(removed)
}

fn owner_membership(
    tenant: Uuid,
    space: Uuid,
    person: Uuid,
    roles: PersonMemberRoles,
    now: DateTimeWithTimeZone,
) -> member::ActiveModel {
    let mut model = member::ActiveModel {
        agent_id: Set(None),
        agent_name: Set(None),
        agent_name_folded: Set(None),
        state: Set("active".to_owned()),
        id: Set(Uuid::now_v7()),
        tenant_id: Set(tenant),
        space_id: Set(space),
        account_id: Set(person),
        context_revision: Set(Some(Uuid::now_v7())),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    roles.set_on(&mut model);
    model
}

pub(crate) fn successor_people(
    roster: &[&member::Model],
    people: &[space_person::Model],
    departing: Uuid,
) -> Option<Vec<Uuid>> {
    local_owner_successors(roster, departing).map(|admins| {
        if admins.is_empty() {
            ownerless_successors(people, departing)
        } else {
            admins
        }
    })
}

fn local_owner_successors(roster: &[&member::Model], departing: Uuid) -> Option<Vec<Uuid>> {
    let remaining = || roster.iter().filter(|row| row.account_id != departing);
    if remaining().any(|row| row.role == "owner") {
        return None;
    }
    Some(
        remaining()
            .filter(|member| member.role == "admin" && member.own_role != "owner")
            .map(|member| member.account_id)
            .collect(),
    )
}

fn ownerless_successors(people: &[space_person::Model], departing: Uuid) -> Vec<Uuid> {
    let active = || {
        people
            .iter()
            .filter(|row| row.removed_at.is_none() && row.id != departing)
    };
    let first: Vec<_> = active()
        .filter(|row| row.takes_ownerless.as_deref() == Some("first"))
        .map(|row| row.id)
        .collect();
    if first.is_empty() {
        active()
            .filter(|row| row.takes_ownerless.as_deref() == Some("fallback"))
            .map(|row| row.id)
            .collect()
    } else {
        first
    }
}

async fn pass_departed_records(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    person: &str,
    cause: &str,
) -> Result<(), crate::PersonError> {
    let person = require_stored_id(person)?;
    pass_ineligible_requests(write, tenant, spaces, person, (cause, None)).await?;
    let asker = OutsideAsker::Person(person);
    withdraw_outside_requests(write, tenant, asker, (cause, None)).await?;
    Ok(())
}
