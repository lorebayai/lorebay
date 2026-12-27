use std::collections::{BTreeSet, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use sea_orm::sea_query::SelectStatement;
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::person_request_list::effective_requests;
use super::stored::{require_stored_id, stored_time};
use super::tasks::TaskError;
use crate::Write;
use crate::entity::{space_person_request, space_task};
use crate::repository::{MemberRepository, PersonRequestRepository, RESULT_BATCH};

pub(super) async fn latest_offer(
    tx: &DatabaseTransaction,
    task: &space_task::Model,
    now: DateTime<Utc>,
) -> Result<Option<space_person_request::Model>, TaskError> {
    if task.state != "planned" {
        return Ok(None);
    }
    let Some(row) = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .latest_offer_for_task(task.tenant_id, task.id)
        .await?
        .filter(|row| row.created_at >= task.state_changed_at)
    else {
        return Ok(None);
    };
    let Some(offer) = effective_requests(tx, from_ref(&row), now).await?.pop() else {
        return Ok(None);
    };
    if offer.status == "pending" {
        return Ok(Some(offer));
    }
    let Some(person) = taker(&offer) else {
        return Ok(None);
    };
    let writers = offer_writers(
        tx,
        &task.tenant_id.to_string(),
        &BTreeSet::from([task.space_id]),
    )
    .await?;
    Ok(writers.contains(&(task.space_id, person)).then_some(offer))
}

pub(super) async fn claimable_exclusions(
    tx: &DatabaseTransaction,
    scope: (Uuid, Uuid, Uuid),
    now: DateTime<Utc>,
) -> Result<SelectStatement, TaskError> {
    let requests = PersonRequestRepository::builder().connection(tx).build();
    let offers = requests.offers_with_due_holds(scope, now).await?;
    let (mut accepted, mut voided) = (Vec::new(), Vec::new());
    for batch in offers.chunks(RESULT_BATCH) {
        let effective = effective_requests(tx, batch, now).await?;
        for (stored, effective) in batch.iter().zip(effective) {
            match (taker(stored), taker(&effective), stored.number) {
                (None, Some(_), Some(number)) => accepted.push(number),
                (Some(_), None, Some(number)) => voided.push(number),
                _ => {}
            }
        }
    }
    Ok(requests.taken_offer_tasks(scope, (&accepted, &voided)))
}

pub(super) fn taker(row: &space_person_request::Model) -> Option<Uuid> {
    if row.status == "resolved"
        && row.take_option_id.is_some()
        && row.resolution_option_id == row.take_option_id
        && row.take_ended_at.is_none()
    {
        return row.waits_on;
    }
    None
}

pub(super) async fn end_lost_keeping(
    write: &Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
) -> anyhow::Result<()> {
    let spaces: BTreeSet<_> = spaces.iter().copied().collect();
    let writers = offer_writers(write.transaction(), tenant, &spaces).await?;
    let lost: Vec<_> = spaces
        .into_iter()
        .filter(|&space| !writers.contains(&(space, person)))
        .collect();
    if !lost.is_empty() {
        PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .end_taken_offers(
                (require_stored_id(tenant)?, person),
                &lost,
                stored_time(write.now_millis()?)?,
            )
            .await?;
    }
    Ok(())
}

async fn offer_writers(
    tx: &DatabaseTransaction,
    tenant: &str,
    spaces: &BTreeSet<Uuid>,
) -> Result<HashSet<(Uuid, Uuid)>, DbErr> {
    if spaces.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(MemberRepository::builder()
        .connection(tx)
        .build()
        .active_in_spaces(tenant, &spaces.iter().copied().collect::<Vec<_>>())
        .await?
        .into_iter()
        .filter(|member| member.role != "viewer")
        .map(|member| (member.space_id, member.account_id))
        .collect())
}
