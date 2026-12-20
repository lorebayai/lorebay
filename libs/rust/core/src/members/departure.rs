use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use sea_orm::{DatabaseTransaction, Set, prelude::DateTimeWithTimeZone};
use uuid::Uuid;

use crate::domain::agent_approval_departure::{plan_host_join_withdrawals, withdraw_host_joins};
use crate::domain::request_routing::{
    PlannedRoster, pass_ineligible_requests, preview_passing_requests_with_state,
};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::{database_now, preview_org_sponsored_agent_departures};
use crate::entity::{member, space, space_person};
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRepository, PersonRequestRepository, SpaceRepository,
};
use crate::{
    AgentRemovalPreview, Caller, LibraryState, PreviewPerson, SpaceEntry, SpaceRole, Write,
    WriteOperation, end_sponsored_agent_work, open_space,
};

use super::PersonMemberRoles;

pub(crate) async fn depart_memberships(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    cause: &str,
) -> anyhow::Result<crate::AgentDeparture> {
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    let mut memberships = repository.memberships(person).await?;
    memberships.sort_by_key(|member| member.space_id);
    let spaces = departure_spaces(write.transaction(), tenant, person, &memberships).await?;
    repository.lock_spaces(&spaces).await?;
    for &space in &spaces {
        open_space(write, space, SpaceEntry::Other).await?;
    }
    // Discovery supplies lock IDs only; promotion uses the membership state after those locks.
    memberships = repository.memberships(person).await?;
    let people = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .all(tenant)
        .await?;
    let roster = repository.active_in_spaces(tenant, &spaces).await?;
    let promotions = planned_owner_promotions(&memberships, &roster, &people);
    assign_owners(write, tenant, &promotions, &roster, &people).await?;
    let effects = end_sponsored_agent_work(
        write,
        tenant,
        person,
        (None, crate::AgentMembershipEffect::Remove),
        cause,
    )
    .await?;
    withdraw_host_joins(write, tenant, person, cause).await?;
    remove_departed_memberships(write.transaction(), person, &memberships).await?;
    pass_ineligible_requests(
        write,
        tenant,
        &spaces,
        require_stored_id(person)?,
        (cause, None),
    )
    .await?;
    Ok(effects)
}

fn planned_owner_promotions(
    memberships: &[member::Model],
    roster: &[member::Model],
    people: &[space_person::Model],
) -> Vec<(Uuid, Uuid)> {
    let mut promotions = Vec::new();
    for departing in memberships {
        if departing.role != "owner" {
            continue;
        }
        let roster: Vec<_> = roster
            .iter()
            .filter(|member| member.space_id == departing.space_id)
            .collect();
        let Some(successors) = successor_people(&roster, people, departing.account_id) else {
            continue;
        };
        promotions.extend(
            successors
                .into_iter()
                .map(|successor| (departing.space_id, successor)),
        );
    }
    promotions
}

#[derive(Debug, Default)]
pub struct PersonDeparturePreview {
    pub agents: Vec<AgentRemovalPreview>,
    pub private_work: Option<PrivateAgentWorkPreview>,
    pub withdrawn_requests: Vec<SpaceWithdrawnRequestsPreview>,
    pub passing_requests: Vec<SpacePassingRequestsPreview>,
    pub private_requests: Option<PrivateRequestsPreview>,
}

#[derive(Debug, Default)]
pub struct PrivateAgentWorkPreview {
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
    pub spaces: u64,
}

#[derive(Debug)]
pub struct SpaceWithdrawnRequestsPreview {
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    pub count: u64,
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

/// Projects org departure in an authorized read snapshot without exposing work from spaces outside the caller's memberships.
pub async fn preview_person_departure(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: &str,
) -> anyhow::Result<PersonDeparturePreview> {
    let tenant = &caller.tenant_id;
    let now = database_now(transaction).await?;
    let (spaces, visible) = departure_visibility(transaction, tenant, caller.person_id()).await?;
    let mut sponsored =
        preview_org_sponsored_agent_departures(state, transaction, (tenant, person), &visible, now)
            .await?;
    let person_id = require_stored_id(person)?;
    let host_joins = plan_host_join_withdrawals(
        transaction,
        tenant,
        person_id,
        (&sponsored.ended_members, &sponsored.withdrawn),
    )
    .await?;
    let mut withdrawals = BTreeMap::<Option<Uuid>, u64>::new();
    for request in host_joins {
        sponsored.withdrawn.insert(request.id);
        if let Some(id) = request.space_id.filter(|id| !visible.contains(id)) {
            sponsored.private_spaces.insert(id);
            sponsored.private_work.requests_withdrawn += 1;
        } else {
            *withdrawals.entry(request.space_id).or_default() += 1;
        }
    }
    sponsored.private_work.spaces = sponsored.private_spaces.len() as u64;
    let (passing_requests, private_requests) = preview_handoffs(
        state,
        transaction,
        (tenant, person),
        (&spaces, &visible),
        (&sponsored.withdrawn, now),
    )
    .await?;
    Ok(PersonDeparturePreview {
        agents: sponsored.agents,
        private_work: (sponsored.private_work.spaces > 0).then_some(sponsored.private_work),
        withdrawn_requests: withdrawals
            .into_iter()
            .map(|(id, count)| SpaceWithdrawnRequestsPreview {
                space_id: id.map(|id| id.to_string()),
                space_name: id
                    .and_then(|id| spaces.get(&id))
                    .map(|space| space.name.clone()),
                count,
            })
            .collect(),
        passing_requests,
        private_requests,
    })
}

async fn departure_visibility(
    transaction: &DatabaseTransaction,
    tenant: &str,
    person: &str,
) -> anyhow::Result<(BTreeMap<Uuid, space::Model>, BTreeSet<Uuid>)> {
    let members = MemberRepository::builder().connection(transaction).build();
    let spaces: BTreeMap<_, _> = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(tenant)
        .await?
        .into_iter()
        .map(|space| (space.id, space))
        .collect();
    let visible = members
        .by_spaces_and_account(&spaces.keys().copied().collect::<Vec<_>>(), person)
        .await?
        .into_iter()
        .map(|row| row.space_id)
        .collect();
    Ok((spaces, visible))
}

async fn preview_handoffs(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, person): (&str, &str),
    (spaces, visible): (&BTreeMap<Uuid, space::Model>, &BTreeSet<Uuid>),
    (withdrawn, now): (&BTreeSet<Uuid>, DateTime<Utc>),
) -> anyhow::Result<(
    Vec<SpacePassingRequestsPreview>,
    Option<PrivateRequestsPreview>,
)> {
    let person_id = require_stored_id(person)?;
    let members = MemberRepository::builder().connection(transaction).build();
    let memberships = members.memberships(person).await?;
    let affected = departure_spaces(transaction, tenant, person, &memberships).await?;
    let roster = members.active_in_spaces(tenant, &affected).await?;
    let people = PersonRepository::builder()
        .connection(transaction)
        .build()
        .all(tenant)
        .await?;
    let mut promotions = BTreeMap::<Uuid, Vec<_>>::new();
    for (space, successor) in planned_owner_promotions(&memberships, &roster, &people) {
        let roles = owner_roles(&people, successor)?;
        promotions
            .entry(space)
            .or_default()
            .push((successor, roles.authorized()));
    }
    let mut passing = Vec::new();
    let mut private = PrivateRequestsPreview::default();
    let mut affected: Vec<_> = affected.iter().filter_map(|id| spaces.get(id)).collect();
    affected.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    for space in affected {
        let change = PlannedRoster::DepartsWithOwners {
            new_owners: promotions.get(&space.id).map_or(&[], Vec::as_slice),
        };
        let preview = preview_passing_requests_with_state(
            transaction,
            (tenant, space.id),
            (person_id, None),
            (withdrawn, change),
            Some((state, now)),
        )
        .await?;
        if visible.contains(&space.id) {
            passing.extend(
                preview
                    .passed
                    .into_iter()
                    .map(|group| passing_preview(space, group.count, Some(group.recipient))),
            );
            if preview.unassigned > 0 {
                passing.push(passing_preview(space, preview.unassigned, None));
            }
        } else if !preview.passed.is_empty() || preview.unassigned > 0 {
            private.count += preview.passed.iter().map(|group| group.count).sum::<u64>();
            private.unassigned += preview.unassigned;
            private.spaces += 1;
        }
    }
    Ok((passing, (private.spaces > 0).then_some(private)))
}

fn owner_roles(people: &[space_person::Model], id: Uuid) -> anyhow::Result<PersonMemberRoles> {
    let person = people
        .iter()
        .find(|row| row.id == id)
        .ok_or_else(|| anyhow::anyhow!("Missing successor person"))?;
    Ok(PersonMemberRoles::of(person, SpaceRole::Owner)?)
}

fn passing_preview(
    space: &space::Model,
    count: u64,
    recipient: Option<PreviewPerson>,
) -> SpacePassingRequestsPreview {
    SpacePassingRequestsPreview {
        space_id: space.id.to_string(),
        space_name: space.name.clone(),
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
    let spaces: Vec<_> = memberships
        .iter()
        .map(|member| member.space_id)
        .chain(approvals.iter().filter_map(|request| request.space_id))
        .chain(attached_spaces)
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
    let promotion_now = lorebay_types::now_millis()?;
    let timestamp = stored_time(promotion_now)?;
    for &(space, person) in promotions {
        let roles = owner_roles(people, person)?;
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
        .reactivate_owners(&reactivated, promotion_now)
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
    let remaining: Vec<_> = roster
        .iter()
        .filter(|member| member.account_id != departing)
        .collect();
    if remaining.iter().any(|member| member.role == "owner") {
        return None;
    }
    let admins: Vec<_> = remaining
        .iter()
        .filter(|member| member.role == "admin" && member.own_role != "owner")
        .map(|member| member.account_id)
        .collect();
    let successors = if admins.is_empty() {
        let active: Vec<_> = people
            .iter()
            .filter(|candidate| candidate.removed_at.is_none() && candidate.id != departing)
            .collect();
        let first: Vec<_> = active
            .iter()
            .filter(|candidate| candidate.takes_ownerless.as_deref() == Some("first"))
            .map(|candidate| candidate.id)
            .collect();
        if first.is_empty() {
            active
                .iter()
                .filter(|candidate| candidate.takes_ownerless.as_deref() == Some("fallback"))
                .map(|candidate| candidate.id)
                .collect()
        } else {
            first
        }
    } else {
        admins
    };
    Some(successors)
}
