use std::collections::{BTreeMap, BTreeSet};

use sea_orm::{DatabaseTransaction, Set};
use uuid::Uuid;

use crate::domain::agent_approval_departure::withdraw_host_joins;
use crate::domain::request_routing::pass_ineligible_requests;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{member, space_person};
use crate::operation::object_refs;
use crate::repository::{MemberRepository, PersonRepository, PersonRequestRepository};
use crate::{SpaceEntry, SpaceRole, Write, WriteOperation, end_sponsored_agent_work, open_space};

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
    let mut promotions = Vec::new();
    for departing in &memberships {
        if departing.role != "owner" {
            continue;
        }
        let roster: Vec<_> = roster
            .iter()
            .filter(|member| member.space_id == departing.space_id)
            .collect();
        let Some(successors) = successor_people(&roster, &people, departing.account_id) else {
            continue;
        };
        promotions.extend(
            successors
                .into_iter()
                .map(|successor| (departing.space_id, successor)),
        );
    }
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
    let people: BTreeMap<_, _> = people.iter().map(|person| (person.id, person)).collect();
    let missing: Vec<_> = promotions
        .iter()
        .copied()
        .filter(|pair| !roster.contains_key(pair))
        .collect();
    let removed = removed_owner_rows(write.transaction(), &missing).await?;
    let (mut reactivated, mut existing, mut additions) = (Vec::new(), Vec::new(), Vec::new());
    let mut records = Vec::new();
    for &(space, person) in promotions {
        let candidate = people
            .get(&person)
            .ok_or_else(|| anyhow::anyhow!("Missing successor person"))?;
        let roles = PersonMemberRoles::of(candidate, SpaceRole::Owner)?;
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
                )?);
            }
            WriteOperation::AddMember
        };
        records.push((operation, space, person));
    }
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    repository
        .update_person_roles(&existing, stored_time(lorebay_types::now_millis()?)?)
        .await?;
    repository
        .reactivate_owners(&reactivated, lorebay_types::now_millis()?)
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
) -> anyhow::Result<member::ActiveModel> {
    let now = stored_time(lorebay_types::now_millis()?)?;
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
    Ok(model)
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
