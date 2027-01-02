use crate::domain::key::{KeyKind, format_key};
use crate::domain::request_routing::{PlannedRoster, apply_planned_roster};
use crate::domain::{goal_successor, pass_ineligible_goals};
use crate::{lock_sponsor_work, open_outside_requests};
use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{DateTime, Utc};
use lorebay_types::sha256_hex;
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
    DepartureRequestName, SponsoredDeparturePreview, departure_request_name,
    effectively_pending_ids, live_database_now, load_findable_ids, open_outside_waiters,
    preview_org_sponsored_agent_departures, readable_work_spaces, request_access,
};
use crate::entity::{member, space, space_goal, space_person, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    DepartureSpaces, GoalRepository, MemberRepository, OutsideParty, PersonRepository,
    PersonRequestRepository, SpaceRepository, TenantRepository,
};
use crate::{
    AgentRemovalPreview, Caller, LibraryState, MEMBER_LEFT, MEMBER_REMOVED, PreviewPerson,
    SpaceAccessError, SpaceEntry, SpaceRole, SpaceVisibility, Write, WriteOperation,
    end_org_sponsored_agent_work, lock_tenant_for_person_change, pending_outside_requests,
    withdraw_outside_requests,
};

use super::PersonMemberRoles;

/// Whether a person-control lock covers only the person row or their full org departure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PersonControlLock {
    ApprovedDeparture(Uuid),
    DirectDeparture,
    PersonOnly,
}

/// Requires earlier account, exclusive tenant and link locks; departures also hold credentials.
/// Locks the person and, on a departure, its work and requests in order.
pub async fn lock_person_control_change(
    write: &Write<'_>,
    tenant: &str,
    person: Uuid,
    departure: PersonControlLock,
) -> anyhow::Result<()> {
    let tx = write.transaction();
    PersonRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id(tenant, &person.to_string())
        .await?;
    let approved = match departure {
        PersonControlLock::PersonOnly => return Ok(()),
        PersonControlLock::DirectDeparture => None,
        PersonControlLock::ApprovedDeparture(id) => Some(id),
    };
    let repository = MemberRepository::builder().connection(tx).build();
    let memberships = repository.memberships(&person.to_string()).await?;
    let spaces = departure_spaces(tx, tenant, &person.to_string(), &memberships).await?;
    repository.lock_spaces(&spaces).await?;
    let sponsored = repository
        .current_agents(
            DepartureSpaces::Tenant(require_stored_id(tenant)?, None),
            None,
            Some(person),
        )
        .await?;
    let agents = sponsored
        .iter()
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let member_ids = memberships
        .iter()
        .chain(&sponsored)
        .map(|row| row.id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let owned = GoalRepository::builder()
        .connection(tx)
        .build()
        .owned_in_spaces_read(&spaces, &[person])
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let extra = person_departure_requests(tx, tenant, person, approved).await?;
    lock_sponsor_work(
        write,
        (&spaces, &agents),
        &member_ids,
        (person, &extra, &owned),
        |_, _| true,
    )
    .await
}

async fn person_departure_requests(
    tx: &DatabaseTransaction,
    tenant: &str,
    person: Uuid,
    approved: Option<Uuid>,
) -> anyhow::Result<Vec<Uuid>> {
    let mut extra = open_outside_requests(tx, tenant, OutsideParty::Person(person))
        .await?
        .into_iter()
        .map(|row| row.id)
        .chain(approved)
        .collect::<Vec<_>>();
    extra.extend(
        open_outside_waiters(tx, tenant, person)
            .await?
            .into_iter()
            .map(|row| row.id),
    );
    extra.extend(
        plan_host_join_withdrawals(tx, tenant, person, (&BTreeSet::new(), &BTreeSet::new()))
            .await?
            .into_iter()
            .map(|row| row.id),
    );
    Ok(extra)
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

#[derive(Clone, Copy)]
enum LockMode {
    ForWrite,
    ReadOnly,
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

/// `goal_departure_roster`, taking no locks when the write is a preview.
pub(crate) async fn goal_departure_roster_in(
    write: &Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    (departing, planned): (Option<Uuid>, Option<(Uuid, PlannedRoster<'_>)>),
) -> Result<Vec<member::Model>, SpaceAccessError> {
    let mode = if write.is_preview() {
        LockMode::ReadOnly
    } else {
        LockMode::ForWrite
    };
    goal_departure_roster_inner(
        write.state(),
        write.transaction(),
        (tenant, spaces),
        (departing, planned),
        mode,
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
    let promoted_spaces: BTreeSet<Uuid> = promotions.iter().map(|(space, _)| *space).collect();
    assign_owners(write, tenant, &promotions, &roster, &people).await?;
    let departed_person = require_stored_id(person)?;
    let passed_goals = pass_ineligible_goals(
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
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .mark_owner_transferred(
            require_stored_id(tenant)?,
            departed_person,
            &promoted_spaces,
            lorebay_types::now_millis().map_err(anyhow::Error::from)?,
        )
        .await?;
    let passed_requests = pass_departed_records(write, tenant, &spaces, person, cause).await?;
    record_departure_events(
        write,
        tenant,
        cause,
        &memberships,
        (&passed_goals, &passed_requests),
    );
    Ok(effects)
}

type PassedGoal = (Uuid, Uuid, String, Uuid);
type PassedRequests = BTreeMap<(Uuid, Uuid), u64>;
type PrivatePairs = BTreeSet<(&'static str, Uuid, Uuid)>;

fn record_departure_events(
    write: &mut Write<'_>,
    tenant: &str,
    cause: &str,
    memberships: &[member::Model],
    (passed_goals, passed_requests): (&[PassedGoal], &PassedRequests),
) {
    let kind = if cause == "person_left" {
        MEMBER_LEFT
    } else {
        MEMBER_REMOVED
    };
    for member in memberships.iter().filter(|row| row.state == "active") {
        let mut metadata = BTreeMap::from([
            ("before_state".into(), serde_json::json!("active")),
            ("cause".into(), serde_json::json!(cause)),
        ]);
        let goals: Vec<_> = passed_goals
            .iter()
            .filter(|(space, _, _, _)| *space == member.space_id)
            .map(|(_, goal_id, key, to)| {
                serde_json::json!({ "goal_id": goal_id, "key": key, "to": to })
            })
            .collect();
        if !goals.is_empty() {
            metadata.insert("passed_goals".into(), serde_json::Value::Array(goals));
        }
        let passed: Vec<_> = passed_requests
            .range((member.space_id, Uuid::nil())..=(member.space_id, Uuid::max()))
            .map(|(&(_, to), &count)| serde_json::json!({ "to": to, "count": count }))
            .collect();
        if !passed.is_empty() {
            metadata.insert("passed_requests".into(), serde_json::Value::Array(passed));
        }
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
                metadata,
            ),
        );
    }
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

#[derive(Debug, Default)]
pub struct PersonDeparturePreview {
    pub agents: Vec<AgentRemovalPreview>,
    pub private_work: Option<PrivateAgentWorkPreview>,
    pub withdrawn_requests: Vec<SpaceWithdrawnRequestsPreview>,
    pub passing_requests: Vec<SpacePassingRequestsPreview>,
    pub private_requests: Option<PrivateRequestsPreview>,
    pub outside_requests: u64,
    pub passing_goals: Vec<SpacePassingGoalPreview>,
    pub private_goals: Option<PrivateGoalsPreview>,
    pub space_owners: Vec<SpaceOwnersPreview>,
    pub private_space_owners: Option<PrivateSpaceOwnersPreview>,
    /// A digest of who takes over each space and goal that is only counted here.
    pub private_handoffs: String,
    /// A digest of each private space and the person its requests pass to, with how many.
    pub private_request_handoffs: BTreeMap<String, u64>,
    /// Current slugs for spaces already named by this preview.
    pub visible_space_slugs: BTreeMap<String, String>,
}

/// A goal in a space the reader can see that passes to another owner.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpacePassingGoalPreview {
    pub space_id: String,
    pub space_name: String,
    pub goal_id: String,
    pub key: String,
    pub title: String,
    pub recipient: PreviewPerson,
}

/// Counts goals passing in spaces the reader cannot see.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PrivateGoalsPreview {
    pub goals: u64,
    pub spaces: u64,
}

/// Owner promotions in a space the reader can see.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceOwnersPreview {
    pub space_id: String,
    pub space_name: String,
    pub owners: Vec<PreviewPerson>,
    #[builder(default = false)]
    pub private: bool,
    #[builder(default = false)]
    pub gains_access: bool,
    #[builder(default = Vec::new())]
    pub gaining_owner_ids: Vec<String>,
}

/// Counts ownership changes in spaces the reader cannot see.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PrivateSpaceOwnersPreview {
    pub spaces: u64,
    pub yours: u64,
    #[builder(default = 0)]
    pub access_for_you: u64,
    #[builder(default = 0)]
    pub access_for_others: u64,
}

#[derive(Debug, Default)]
pub struct PrivateAgentWorkPreview {
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
    pub goals_released: u64,
    pub spaces: u64,
}

#[derive(Debug)]
pub struct SpaceWithdrawnRequestsPreview {
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    pub count: u64,
    pub requests: Vec<DepartureRequestName>,
}

#[derive(Debug)]
pub struct SpacePassingRequestsPreview {
    pub space_id: String,
    pub space_name: String,
    pub count: u64,
    pub recipient: Option<PreviewPerson>,
}

#[derive(Debug, Default)]
pub struct PrivateRequestsPreview {
    pub count: u64,
    pub unassigned: u64,
    pub spaces: u64,
}

/// Projects org departure in an authorized read snapshot, with ownership limited to findable space names.
pub async fn preview_person_departure(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
) -> anyhow::Result<PersonDeparturePreview> {
    let now = live_database_now(transaction).await?;
    departure_preview(state, transaction, caller, person, (None, now)).await
}

/// `preview_person_departure` as the write settles due holds, leaving out the `approval` being read.
pub async fn preview_person_departure_in(
    write: &Write<'_>,
    caller: &Caller,
    person: &str,
    approval: Option<Uuid>,
) -> anyhow::Result<PersonDeparturePreview> {
    let now = write.pick_now().await?;
    let at = (approval, now);
    departure_preview(write.state(), write.transaction(), caller, person, at).await
}

async fn departure_preview(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
    (approval, now): (Option<Uuid>, DateTime<Utc>),
) -> anyhow::Result<PersonDeparturePreview> {
    let (tenant, person_id) = (&caller.tenant_id, require_stored_id(person)?);
    let subject = (caller, person, person_id);
    let at = (approval, now);
    let work = collect_departure_work(state, transaction, subject, at).await?;
    let mut sponsored = work.sponsored;
    let affected = affected_space_ids(&work.listed, &work.handoffs, &work.owned_goals);
    let visible = departure_space_names(transaction, tenant, caller.person_id(), &affected).await?;
    let withdrawn_requests = named_withdrawals(
        (state, transaction, caller),
        &mut sponsored,
        &work.listed,
        &work.handoffs,
        &visible,
    )
    .await?;
    let (passing_requests, private_requests, private_request_handoffs) =
        render_handoffs(transaction, tenant, work.handoffs, &visible).await?;
    let mut pairs = PrivatePairs::new();
    let (passing_goals, private_goals, space_owners, private_space_owners) =
        preview_goals_and_owners(
            state,
            transaction,
            (caller, person_id, now),
            &work.owned_goals,
            (&visible, &mut pairs),
        )
        .await?;
    sponsored.private_work.spaces = sponsored.private_spaces.len() as u64;
    let visible_space_slugs = departure_slugs(
        transaction,
        tenant,
        visible.keys().copied(),
        &space_owners,
        &sponsored.agents,
    )
    .await?;
    Ok(PersonDeparturePreview {
        agents: sponsored.agents,
        private_work: (sponsored.private_work.spaces > 0).then_some(sponsored.private_work),
        withdrawn_requests,
        passing_requests,
        private_requests,
        outside_requests: work.outside_requests,
        passing_goals,
        private_goals,
        space_owners,
        private_space_owners,
        private_handoffs: pairs_digest(&pairs),
        private_request_handoffs,
        visible_space_slugs,
    })
}

struct DepartureWork {
    sponsored: SponsoredDeparturePreview,
    listed: Vec<space_person_request::Model>,
    outside_requests: u64,
    owned_goals: Vec<space_goal::Model>,
    handoffs: BTreeMap<Uuid, SpacePassingCounts>,
}

async fn collect_departure_work(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (caller, person, person_id): (&Caller, &str, Uuid),
    (approval, now): (Option<Uuid>, DateTime<Utc>),
) -> anyhow::Result<DepartureWork> {
    let tenant = &caller.tenant_id;
    let mut sponsored =
        preview_org_sponsored_agent_departures(state, transaction, caller, person, (approval, now))
            .await?;
    let listed = collect_withdrawn_requests(
        transaction,
        tenant,
        person_id,
        &mut sponsored,
        (approval, now),
    )
    .await?;
    let mut outside = open_outside_waiters(transaction, tenant, person_id).await?;
    outside.retain(|row| Some(row.id) != approval && !sponsored.withdrawn.contains(&row.id));
    let outside_requests = if outside.is_empty() {
        0
    } else {
        effectively_pending_ids(state, transaction, &outside, now)
            .await?
            .len() as u64
    };
    let (memberships, all_spaces) = departure_memberships(transaction, tenant, person).await?;
    let goals = GoalRepository::builder().connection(transaction).build();
    let owned_goals = goals
        .owned_in_spaces_read(&all_spaces, &[person_id])
        .await?;
    let handoffs = preview_handoffs(
        state,
        transaction,
        (tenant, person, &memberships, &all_spaces),
        (&sponsored.withdrawn, now),
    )
    .await?;
    Ok(DepartureWork {
        sponsored,
        listed,
        outside_requests,
        owned_goals,
        handoffs,
    })
}

async fn named_withdrawals(
    (state, transaction, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    sponsored: &mut SponsoredDeparturePreview,
    listed: &[space_person_request::Model],
    handoffs: &BTreeMap<Uuid, SpacePassingCounts>,
    visible: &BTreeMap<Uuid, String>,
) -> anyhow::Result<Vec<SpaceWithdrawnRequestsPreview>> {
    let named_requests = request_access(transaction, caller, state.caller_policy(), listed).await?;
    let named_spaces: Vec<_> = handoffs
        .iter()
        .filter(|(id, change)| !change.withdrawn_names.is_empty() && visible.contains_key(*id))
        .map(|(id, _)| *id)
        .collect();
    let (_, readable_requests, _) =
        readable_work_spaces(state, transaction, caller, &named_spaces).await?;
    Ok(render_withdrawals(
        sponsored,
        listed,
        handoffs,
        visible,
        (
            &named_requests,
            &readable_requests,
            &state.settings().catalogs,
        ),
    ))
}

async fn departure_slugs(
    transaction: &DatabaseTransaction,
    tenant: &str,
    visible: impl Iterator<Item = Uuid>,
    space_owners: &[SpaceOwnersPreview],
    agents: &[AgentRemovalPreview],
) -> anyhow::Result<BTreeMap<String, String>> {
    let named_spaces = visible.chain(
        space_owners
            .iter()
            .map(|space| &space.space_id)
            .chain(agents.iter().flat_map(|agent| {
                agent
                    .canceled_tasks
                    .iter()
                    .chain(&agent.returned_tasks)
                    .chain(&agent.released_goals)
                    .chain(&agent.withdrawn_requests)
                    .map(|item| &item.space_id)
            }))
            .filter_map(|id| Uuid::parse_str(id).ok()),
    );
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .current_addresses_in(tenant, named_spaces.collect())
        .await?
        .into_iter()
        .map(|(id, _, slug)| (id.to_string(), slug))
        .collect())
}

fn pairs_digest(pairs: &PrivatePairs) -> String {
    let lines: Vec<_> = pairs
        .iter()
        .map(|(kind, what, who)| format!("{kind} {what} {who}"))
        .collect();
    sha256_hex(&lines.join("\n"))
}

async fn departure_memberships(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
) -> anyhow::Result<(Vec<member::Model>, Vec<Uuid>)> {
    let memberships = MemberRepository::builder()
        .connection(transaction)
        .build()
        .memberships(person)
        .await?;
    let spaces = departure_spaces(transaction, tenant, person, &memberships).await?;
    Ok((memberships, spaces))
}

async fn preview_goals_and_owners(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (caller, person_id, now): (&Caller, Uuid, DateTime<Utc>),
    owned_goals: &[space_goal::Model],
    (visible, pairs): (&BTreeMap<Uuid, String>, &mut PrivatePairs),
) -> anyhow::Result<(
    Vec<SpacePassingGoalPreview>,
    Option<PrivateGoalsPreview>,
    Vec<SpaceOwnersPreview>,
    Option<PrivateSpaceOwnersPreview>,
)> {
    let (passing_goals, private_goals) = preview_departure_goals(
        state,
        transaction,
        (&caller.tenant_id, person_id, now),
        owned_goals,
        (visible, &mut *pairs),
    )
    .await?;
    let (space_owners, private_space_owners) =
        preview_space_owners(state, transaction, caller, &person_id.to_string(), pairs).await?;
    Ok((
        passing_goals,
        private_goals,
        space_owners,
        private_space_owners,
    ))
}

async fn collect_withdrawn_requests(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person_id: Uuid,
    sponsored: &mut SponsoredDeparturePreview,
    (approval, now): (Option<Uuid>, DateTime<Utc>),
) -> anyhow::Result<Vec<space_person_request::Model>> {
    let mut listed = plan_host_join_withdrawals(
        transaction,
        tenant,
        person_id,
        (&sponsored.ended_members, &sponsored.withdrawn),
    )
    .await?;
    sponsored.withdrawn.extend(listed.iter().map(|row| row.id));
    let outside =
        pending_outside_requests(transaction, tenant, OutsideParty::Person(person_id), now).await?;
    listed.extend(
        outside
            .into_iter()
            .filter(|row| Some(row.id) != approval && sponsored.withdrawn.insert(row.id)),
    );
    Ok(listed)
}

fn affected_space_ids(
    listed: &[space_person_request::Model],
    handoffs: &BTreeMap<Uuid, SpacePassingCounts>,
    owned_goals: &[space_goal::Model],
) -> Vec<Uuid> {
    listed
        .iter()
        .filter_map(|row| row.space_id)
        .chain(handoffs.keys().copied())
        .chain(owned_goals.iter().map(|row| row.space_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

async fn preview_departure_goals(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, person_id, now): (&str, Uuid, DateTime<Utc>),
    owned_goals: &[space_goal::Model],
    (visible, pairs): (&BTreeMap<Uuid, String>, &mut PrivatePairs),
) -> anyhow::Result<(Vec<SpacePassingGoalPreview>, Option<PrivateGoalsPreview>)> {
    if owned_goals.is_empty() {
        return Ok((Vec::new(), None));
    }
    let goal_spaces: Vec<_> = owned_goals
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let owners =
        ordered_post_departure_owners(state, transaction, (tenant, person_id, now), &goal_spaces)
            .await?;
    let mut planned = Vec::with_capacity(owned_goals.len());
    let mut private_spaces = BTreeSet::new();
    let mut private_goals = 0u64;
    for goal in owned_goals {
        let Some(&to) = owners.get(&goal.space_id) else {
            continue;
        };
        if let Some(space_name) = visible.get(&goal.space_id) {
            planned.push((space_name.as_str(), goal, to));
        } else {
            private_goals += 1;
            private_spaces.insert(goal.space_id);
            pairs.insert(("goal", goal.id, to));
        }
    }
    planned.sort_by(|a, b| (a.0, a.1.space_id, a.1.number).cmp(&(b.0, b.1.space_id, b.1.number)));
    let recipients =
        preview_recipients(transaction, tenant, planned.iter().map(|(_, _, to)| *to)).await?;
    let mut passing = Vec::with_capacity(planned.len());
    for (space_name, goal, to) in planned {
        let Some(recipient) = recipients.get(&to).cloned() else {
            continue;
        };
        passing.push(SpacePassingGoalPreview {
            space_id: goal.space_id.to_string(),
            space_name: space_name.to_owned(),
            goal_id: goal.id.to_string(),
            key: format_key(KeyKind::Goal, goal.number),
            title: goal.title.clone(),
            recipient,
        });
    }
    let private = (private_goals > 0).then_some(PrivateGoalsPreview {
        goals: private_goals,
        spaces: private_spaces.len() as u64,
    });
    Ok((passing, private))
}

async fn ordered_post_departure_owners(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, person_id, now): (&str, Uuid, DateTime<Utc>),
    spaces: &[Uuid],
) -> anyhow::Result<BTreeMap<Uuid, Uuid>> {
    let mut roster = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_spaces(tenant, spaces)
        .await?;
    let mut excluded = state
        .pending_account_deletion_people_in(transaction, require_stored_id(tenant)?)
        .await?;
    if !excluded.contains(&person_id) {
        excluded.push(person_id);
    }
    let departing_rows: Vec<_> = roster
        .iter()
        .filter(|row| excluded.contains(&row.account_id))
        .cloned()
        .collect();
    roster.retain(|row| !excluded.contains(&row.account_id));
    let (promotions, people) =
        planned_owner_promotions(transaction, tenant, &departing_rows, &roster, &excluded).await?;
    let people_map = people.iter().map(|row| (row.id, row)).collect();
    let owner_promotions: Vec<_> = promotions
        .into_iter()
        .filter(|&(_, id)| {
            owner_roles(&people_map, id).is_ok_and(|roles| roles.authorized() == SpaceRole::Owner)
        })
        .collect();
    Ok(pick_first_owners(&roster, owner_promotions, now))
}

fn pick_first_owners(
    roster: &[member::Model],
    owner_promotions: Vec<(Uuid, Uuid)>,
    now: DateTime<Utc>,
) -> BTreeMap<Uuid, Uuid> {
    let mut owners: Vec<(Uuid, DateTimeWithTimeZone, Uuid)> = roster
        .iter()
        .filter(|row| row.role == "owner")
        .map(|row| (row.space_id, row.created_at, row.account_id))
        .collect();
    let active_by_pair: BTreeMap<_, _> = roster
        .iter()
        .map(|row| ((row.space_id, row.account_id), row.created_at))
        .collect();
    let now_tz = now.fixed_offset();
    // Reactivated removed rows get a fresh created_at on write, so only existing
    // active memberships retain their original date when promoted to Owner.
    for (space_id, account_id) in owner_promotions {
        let created_at = active_by_pair
            .get(&(space_id, account_id))
            .copied()
            .unwrap_or(now_tz);
        owners.push((space_id, created_at, account_id));
    }
    owners.sort();
    let mut first = BTreeMap::new();
    for (space_id, _, account_id) in owners {
        first.entry(space_id).or_insert(account_id);
    }
    first
}

async fn preview_space_owners(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
    pairs: &mut PrivatePairs,
) -> anyhow::Result<(Vec<SpaceOwnersPreview>, Option<PrivateSpaceOwnersPreview>)> {
    let tenant = &caller.tenant_id;
    let tenant_id = require_stored_id(tenant)?;
    let viewer = require_stored_id(caller.person_id())?;
    let members = MemberRepository::builder().connection(tx).build();
    let mut memberships = members.memberships(person).await?;
    memberships.retain(|row| row.tenant_id == tenant_id && row.role == "owner");
    if memberships.is_empty() {
        return Ok((Vec::new(), None));
    }
    let spaces = SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_ids_in_tenant(
            tenant_id,
            memberships.iter().map(|row| row.space_id).collect(),
        )
        .await?;
    let ids: BTreeSet<_> = spaces.iter().map(|space| space.id).collect();
    memberships.retain(|row| ids.contains(&row.space_id));
    let ids: Vec<_> = ids.into_iter().collect();
    let roster = members.active_in_spaces(tenant, &ids).await?;
    let (promotions, people) =
        planned_owner_promotions(tx, tenant, &memberships, &roster, &[]).await?;
    let people = people.iter().map(|row| (row.id, row)).collect();
    let mut owners = BTreeMap::<_, Vec<_>>::new();
    for (space, id) in promotions {
        if owner_roles(&people, id)?.authorized() == SpaceRole::Owner {
            owners.entry(space).or_default().push(people[&id]);
        }
    }
    if owners.is_empty() {
        return Ok((Vec::new(), None));
    }
    let active_pairs: HashSet<_> = roster
        .iter()
        .map(|row| (row.space_id, row.account_id))
        .collect();
    let visible = space_owner_visibility(state, tx, caller, (&spaces, &roster), viewer).await?;
    Ok(render_space_owners(
        spaces,
        &visible,
        (owners, &active_pairs),
        viewer,
        pairs,
    ))
}

async fn space_owner_visibility(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (spaces, roster): (&[space::Model], &[member::Model]),
    viewer: Uuid,
) -> anyhow::Result<HashSet<Uuid>> {
    let joined = roster
        .iter()
        .filter(|row| row.account_id == viewer)
        .map(|row| row.space_id)
        .collect();
    let open = spaces
        .iter()
        .filter(|space| {
            space.state == "active"
                && space.visibility.as_deref() == Some(SpaceVisibility::Open.as_str())
        })
        .map(|space| space.id)
        .collect();
    Ok(load_findable_ids(
        tx,
        &caller.tenant_id,
        (viewer, &joined, caller.token_space()),
        open,
        state.sees_open_spaces(tx, caller).await?,
    )
    .await?)
}

type SpaceOwnersMap<'a> = BTreeMap<Uuid, Vec<&'a space_person::Model>>;

fn render_space_owners(
    mut spaces: Vec<space::Model>,
    visible: &HashSet<Uuid>,
    (mut owners, active_pairs): (SpaceOwnersMap<'_>, &HashSet<(Uuid, Uuid)>),
    viewer: Uuid,
    pairs: &mut PrivatePairs,
) -> (Vec<SpaceOwnersPreview>, Option<PrivateSpaceOwnersPreview>) {
    spaces.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let mut named = Vec::new();
    let mut private = PrivateSpaceOwnersPreview::default();
    for space in spaces {
        let Some(successors) = owners.remove(&space.id) else {
            continue;
        };
        let is_private = space.visibility.as_deref() == Some(SpaceVisibility::Private.as_str());
        if visible.contains(&space.id) {
            let mut gaining_owner_ids: Vec<_> = if is_private {
                successors
                    .iter()
                    .filter(|person| !active_pairs.contains(&(space.id, person.id)))
                    .map(|person| person.id.to_string())
                    .collect()
            } else {
                Vec::new()
            };
            gaining_owner_ids.sort();
            gaining_owner_ids.dedup();
            named.push(SpaceOwnersPreview {
                space_id: space.id.to_string(),
                space_name: space.name,
                owners: successors
                    .into_iter()
                    .map(|person| PreviewPerson {
                        id: person.id.to_string(),
                        username: person.username.clone(),
                        name: person.name.clone(),
                    })
                    .collect(),
                private: is_private,
                gains_access: !gaining_owner_ids.is_empty(),
                gaining_owner_ids,
            });
        } else {
            count_private_owners(&mut private, &successors, viewer, |id| {
                is_private && !active_pairs.contains(&(space.id, id))
            });
            pairs.extend(
                successors
                    .iter()
                    .map(|person| ("space", space.id, person.id)),
            );
        }
    }
    (named, (private.spaces > 0).then_some(private))
}

fn count_private_owners(
    private: &mut PrivateSpaceOwnersPreview,
    successors: &[&space_person::Model],
    viewer: Uuid,
    gains_access: impl Fn(Uuid) -> bool,
) {
    private.spaces += 1;
    private.yours += u64::from(successors.iter().any(|person| person.id == viewer));
    private.access_for_you += u64::from(
        successors
            .iter()
            .any(|person| person.id == viewer && gains_access(person.id)),
    );
    private.access_for_others += u64::from(
        successors
            .iter()
            .any(|person| person.id != viewer && gains_access(person.id)),
    );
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
    handoffs: &BTreeMap<Uuid, SpacePassingCounts>,
    visible: &BTreeMap<Uuid, String>,
    (named_requests, readable_requests, catalogs): (
        &HashSet<Uuid>,
        &BTreeSet<String>,
        &lorebay_messages::Catalogs,
    ),
) -> Vec<SpaceWithdrawnRequestsPreview> {
    let mut withdrawals = BTreeMap::<Option<Uuid>, (u64, Vec<DepartureRequestName>)>::new();
    for request in requests {
        if let Some(id) = request.space_id.filter(|id| !visible.contains_key(id)) {
            sponsored.private_spaces.insert(id);
            sponsored.private_work.requests_withdrawn += 1;
        } else {
            let (count, names) = withdrawals.entry(request.space_id).or_default();
            *count += 1;
            if named_requests.contains(&request.id) {
                names.push(departure_request_name(request, catalogs));
            }
        }
    }
    for (&id, counts) in handoffs {
        if counts.withdrawn == 0 {
            continue;
        }
        if !visible.contains_key(&id) {
            sponsored.private_spaces.insert(id);
            sponsored.private_work.requests_withdrawn += counts.withdrawn;
        } else {
            let (count, names) = withdrawals.entry(Some(id)).or_default();
            *count += counts.withdrawn;
            if readable_requests.contains(&id.to_string()) {
                names.extend(counts.withdrawn_names.iter().cloned());
            }
        }
    }
    withdrawals
        .into_iter()
        .map(|(id, (count, requests))| SpaceWithdrawnRequestsPreview {
            space_id: id.map(|id| id.to_string()),
            space_name: id.and_then(|id| visible.get(&id)).cloned(),
            count,
            requests,
        })
        .collect()
}

async fn preview_handoffs(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, person, memberships, affected): (&str, &str, &[member::Model], &[Uuid]),
    (withdrawn, now): (&BTreeSet<Uuid>, DateTime<Utc>),
) -> anyhow::Result<BTreeMap<Uuid, SpacePassingCounts>> {
    let person_id = require_stored_id(person)?;
    let members = MemberRepository::builder().connection(transaction).build();
    let departing = (person_id, withdrawn, now);
    let pending = previewed_requests(state, transaction, affected, departing).await?;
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
        .iter()
        .filter(|row| spaces.binary_search(&row.space_id).is_ok())
        .cloned()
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
    preview_departure_handoffs(
        transaction,
        &pending,
        roster,
        person_id,
        (&new_owners, &state.settings().catalogs),
    )
    .await
}

async fn render_handoffs(
    transaction: &DatabaseTransaction,
    tenant: &str,
    handoffs: BTreeMap<Uuid, SpacePassingCounts>,
    names: &BTreeMap<Uuid, String>,
) -> anyhow::Result<(
    Vec<SpacePassingRequestsPreview>,
    Option<PrivateRequestsPreview>,
    BTreeMap<String, u64>,
)> {
    let mut visible = Vec::new();
    let mut private = PrivateRequestsPreview::default();
    let mut private_request_handoffs = BTreeMap::new();
    for (id, counts) in handoffs {
        let passing = counts.assigned.values().sum::<u64>();
        if passing == 0 && counts.unassigned == 0 {
            continue;
        }
        if let Some(name) = names.get(&id) {
            visible.push((name, id, counts));
        } else {
            private.count += passing;
            private.unassigned += counts.unassigned;
            private.spaces += 1;
            for (recipient, count) in counts.assigned {
                private_request_handoffs
                    .insert(sha256_hex(&format!("request {id} {recipient}")), count);
            }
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
    Ok((
        passing,
        (private.spaces > 0).then_some(private),
        private_request_handoffs,
    ))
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
        write.record_metadata(
            operation,
            tenant,
            vec![object_refs("person", person, Some(space))],
            BTreeMap::from([("owner_succession".into(), serde_json::json!(true))]),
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
) -> Result<BTreeMap<(Uuid, Uuid), u64>, crate::PersonError> {
    let person = require_stored_id(person)?;
    let passed = pass_ineligible_requests(write, tenant, spaces, person, (cause, None)).await?;
    let asker = OutsideParty::Person(person);
    withdraw_outside_requests(write, tenant, asker, (cause, None)).await?;
    Ok(passed)
}
