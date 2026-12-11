use sea_orm::{IntoActiveModel, Set};
use uuid::Uuid;

use crate::domain::request_routing::pass_ineligible_requests;
use crate::domain::stored::stored_time;
use crate::entity::{member, space_person};
use crate::operation::object_refs;
use crate::repository::{MemberRepository, PersonRepository};
use crate::{Write, WriteOperation};

pub(crate) async fn depart_memberships(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    cause: &str,
) -> anyhow::Result<()> {
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    let mut memberships = repository.memberships(person, None, None).await?;
    memberships.sort_by_key(|member| member.space_id);
    let spaces: Vec<_> = memberships.iter().map(|member| member.space_id).collect();
    repository.lock_spaces(&spaces).await?;
    // Discovery supplies lock IDs only; promotion uses the membership state after those locks.
    memberships = repository.memberships(person, None, None).await?;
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
        let successors = successor_people(&roster, &people, departing.account_id);
        if successors.is_none() {
            continue;
        }
        let successors = successors.unwrap_or_default();
        for successor in successors {
            promotions.push((departing.space_id, successor));
        }
    }
    // Each promotion keeps its own write record, since every new Owner receives a separate moment.
    for (space, person) in promotions {
        assign_owner(write, tenant, space, person).await?;
    }
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_by_accounts(&[person.to_owned()])
        .await?;
    pass_ineligible_requests(write, tenant, &spaces, cause, None).await
}

async fn assign_owner(
    write: &mut Write<'_>,
    tenant: &str,
    space: Uuid,
    person: Uuid,
) -> anyhow::Result<()> {
    let repository = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    let existing = repository
        .by_space_and_account(&space.to_string(), &person.to_string())
        .await?;
    let now = stored_time(lorebay_types::now_millis()?)?;
    let operation = if let Some(existing) = existing {
        if existing.role == "owner" {
            return Ok(());
        }
        let mut model = existing.into_active_model();
        model.role = Set("owner".to_owned());
        model.updated_at = Set(now);
        repository.update(model).await?;
        WriteOperation::ChangeMember
    } else {
        repository
            .insert(member::ActiveModel {
                id: Set(Uuid::now_v7()),
                space_id: Set(space),
                account_id: Set(person),
                role: Set("owner".to_owned()),
                created_at: Set(now),
                updated_at: Set(now),
            })
            .await?;
        WriteOperation::AddMember
    };
    write.record(
        operation,
        tenant,
        vec![object_refs("person", person, Some(space))],
    );
    Ok(())
}

fn successor_people(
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
        .filter(|member| member.role == "admin")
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
