use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use std::collections::HashMap;
use uuid::Uuid;

use crate::domain::stored::stored_time;
use crate::entity::{
    member, space_person_request, space_request_assignment, space_request_rotation,
};
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRequestRepository, RequestAssignmentRepository,
    RequestRotationRepository, TaskRepository,
};
use crate::{Caller, Write, WriteOperation};

use super::id::primary_key;
use super::space_access::{
    AuthorizedSpace, SpaceAccessError, SpaceRole, check_space, tenant_space,
};
use super::time::now_millis;
use super::{PersonRequestError, lock_tenant_for_write};

pub(super) async fn lock_request_space(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, PersonRequestError> {
    let (observed, _) = tenant_space(write.transaction(), caller, space).await?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&observed.id.to_string())
        .await?;
    check_space(write.access(), caller, &observed.id.to_string(), allowed)
        .await
        .map_err(Into::into)
}

pub(super) async fn next_leads(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space: Uuid,
    count: usize,
) -> Result<Vec<Option<Uuid>>, PersonRequestError> {
    let mut leads = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(tenant, &space.to_string())
        .await?;
    leads.retain(|member| matches!(member.role.as_str(), "owner" | "admin"));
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

fn assignment_model(
    request: Uuid,
    from: Option<Uuid>,
    to: Option<Uuid>,
    cause: &str,
) -> Result<space_request_assignment::ActiveModel, PersonRequestError> {
    Ok(space_request_assignment::ActiveModel {
        id: Set(primary_key()),
        request_id: Set(request),
        from_person_id: Set(from),
        to_person_id: Set(to),
        cause: Set(cause.to_owned()),
        created_at: Set(stored_time(now_millis()?)?),
    })
}

pub(crate) async fn pass_ineligible_requests(
    write: &mut Write<'_>,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
    (cause, removing_lead): (&str, Option<Uuid>),
) -> anyhow::Result<()> {
    let now = super::request_decide::database_now(write.transaction()).await?;
    let mut handoffs = Vec::new();
    let mut changes = Vec::new();
    let mut assignments = Vec::new();
    let (pending, rosters) = pending_rosters(write.transaction(), tenant, spaces, person).await?;
    for mut row in pending {
        let roster = rosters
            .get(&row.space_id)
            .ok_or_else(|| anyhow::anyhow!("Space roster is missing"))?;
        let Some((from, to, waiter)) =
            next_waiter(write.transaction(), &row, roster, (person, removing_lead)).await?
        else {
            continue;
        };
        super::request_decide::settle_or_take_back(
            write,
            &mut row,
            now,
            super::request_decide::HoldAction::TakeBack,
        )
        .await?;
        if row.status != "pending" {
            continue;
        }
        assignments.push(assignment_model(row.id, from, to, cause)?);
        changes.push((row.id, waiter));
        handoffs.push((
            object_refs("request", row.id, Some(row.space_id)),
            [
                (
                    "before".to_owned(),
                    serde_json::json!({"waits_on": row.waits_on}),
                ),
                ("after".to_owned(), serde_json::json!({"waits_on": waiter})),
                ("cause".to_owned(), serde_json::json!(cause)),
            ]
            .into(),
        ));
    }
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .set_waiters(&changes)
        .await?;
    RequestAssignmentRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(assignments)
        .await?;
    for (refs, metadata) in handoffs {
        write.record_metadata(
            WriteOperation::PassPersonRequest,
            tenant,
            vec![refs],
            metadata,
        );
    }
    Ok(())
}

async fn next_waiter(
    transaction: &DatabaseTransaction,
    row: &space_person_request::Model,
    roster: &[member::Model],
    (person, removing_lead): (Uuid, Option<Uuid>),
) -> anyhow::Result<Option<(Option<Uuid>, Option<Uuid>, Option<Uuid>)>> {
    if row.kind == "agent_join" {
        return Ok(super::agent_approval_departure::pass_join_lead(
            transaction,
            row,
            person,
            roster,
        )
        .await?
        .map(|(owner, waiter)| (Some(person), owner, waiter)));
    }
    if row.status != "pending" || row.waits_on != Some(person) || eligible(row, roster) {
        return Ok(None);
    }
    let successor = removing_lead.or_else(|| {
        roster
            .iter()
            .find(|member| member.role == "owner")
            .map(|member| member.account_id)
    });
    Ok(Some((row.waits_on, successor, successor)))
}

type SpaceRosters = HashMap<Uuid, Vec<member::Model>>;

async fn pending_rosters(
    transaction: &DatabaseTransaction,
    tenant: &str,
    spaces: &[Uuid],
    person: Uuid,
) -> anyhow::Result<(Vec<space_person_request::Model>, SpaceRosters)> {
    let members = MemberRepository::builder().connection(transaction).build();
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let pending = requests.pending_waiting_on(spaces, person).await?;
    if pending.is_empty() {
        return Ok((Vec::new(), HashMap::new()));
    }
    let mut rosters: SpaceRosters = spaces.iter().map(|space| (*space, Vec::new())).collect();
    for member in members.active_in_spaces(tenant, spaces).await? {
        rosters.entry(member.space_id).or_default().push(member);
    }
    let mut tasks: Vec<_> = pending.iter().filter_map(|row| row.from_task_id).collect();
    tasks.sort();
    tasks.dedup();
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(&tasks)
        .await?;
    let pending = requests
        .locked_ids(&pending.iter().map(|row| row.id).collect::<Vec<_>>())
        .await?;
    Ok((pending, rosters))
}

fn eligible(request: &space_person_request::Model, roster: &[member::Model]) -> bool {
    request.waits_on.is_none()
        || roster.iter().any(|member| {
            Some(member.account_id) == request.waits_on
                && (matches!(member.role.as_str(), "owner" | "admin")
                    || (member.role == "contributor"
                        && (matches!(request.kind.as_str(), "question" | "approval")
                            || member.account_id != request.requested_by)))
        })
}
