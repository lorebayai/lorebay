use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::person_request_list::effective_requests;
use super::stored::{require_stored_id, stored_time};
use super::tasks::TaskError;
use crate::Write;
use crate::entity::{space_person_request, space_task};
use crate::repository::{MemberRepository, PersonRequestRepository};

pub(super) async fn latest_offers(
    tx: &DatabaseTransaction,
    tasks: &[space_task::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, space_person_request::Model>, TaskError> {
    let Some(first) = tasks.first() else {
        return Ok(HashMap::new());
    };
    let planned: HashMap<_, _> = tasks
        .iter()
        .filter(|task| task.state == "planned")
        .map(|task| (task.id, task.state_changed_at))
        .collect();
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .latest_offers_for_tasks(
            first.tenant_id,
            &planned.keys().copied().collect::<Vec<_>>(),
        )
        .await?;
    let mut seen = HashSet::new();
    let newest: Vec<_> = rows
        .into_iter()
        .filter(|row| {
            row.from_task_id.is_some_and(|id| {
                seen.insert(id) && planned.get(&id).is_some_and(|at| row.created_at >= *at)
            })
        })
        .collect();
    let offers = effective_requests(tx, &newest, now).await?;
    let spaces: BTreeSet<_> = offers
        .iter()
        .filter(|row| taker(row).is_some())
        .filter_map(|row| row.space_id)
        .collect();
    let writers = offer_writers(tx, &first.tenant_id.to_string(), &spaces).await?;
    Ok(offers
        .into_iter()
        .filter(|row| {
            row.status == "pending"
                || row
                    .space_id
                    .zip(taker(row))
                    .is_some_and(|pair| writers.contains(&pair))
        })
        .filter_map(|row| row.from_task_id.map(|id| (id, row)))
        .collect())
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
