use sea_orm::sea_query::LockType;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use std::collections::HashMap;
use uuid::Uuid;

use crate::domain::stored::stored_time;
use crate::entity::{
    member, space_person_request, space_request_assignment, space_request_rotation,
};
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRepository, PersonRequestRepository, RequestAssignmentRepository,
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
    PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_people(&caller.tenant_id, LockType::Share)
        .await?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&observed.id.to_string())
        .await?;
    check_space(write.access(), caller, &observed.id.to_string(), allowed)
        .await
        .map_err(Into::into)
}

pub(super) async fn next_lead(
    transaction: &DatabaseTransaction,
    tenant: &str,
    space: Uuid,
) -> Result<Option<Uuid>, PersonRequestError> {
    let leads: Vec<_> = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(tenant, &space.to_string())
        .await?
        .into_iter()
        .filter(|member| matches!(member.role.as_str(), "owner" | "admin"))
        .collect();
    let Some(first) = leads.first() else {
        return Ok(None);
    };
    let now = stored_time(now_millis()?)?;
    let rotation = RequestRotationRepository::builder()
        .connection(transaction)
        .build();
    // The first row starts immediately before the first candidate; only a committed opening advances it.
    let previous = leads
        .last()
        .ok_or_else(|| anyhow::anyhow!("A space needs an eligible lead"))?;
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
    let selected = leads
        .iter()
        .find(|member| {
            (member.created_at, member.account_id) > (cursor.last_joined_at, cursor.last_person_id)
        })
        .unwrap_or(first);
    let mut cursor = cursor.into_active_model();
    cursor.last_joined_at = Set(selected.created_at);
    cursor.last_person_id = Set(selected.account_id);
    cursor.updated_at = Set(now);
    rotation.update(cursor).await?;
    Ok(Some(selected.account_id))
}

pub(super) async fn record_assignment(
    transaction: &DatabaseTransaction,
    request: Uuid,
    from: Option<Uuid>,
    to: Option<Uuid>,
    cause: &str,
) -> Result<(), PersonRequestError> {
    RequestAssignmentRepository::builder()
        .connection(transaction)
        .build()
        .insert(assignment_model(request, from, to, cause)?)
        .await?;
    Ok(())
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
    cause: &str,
    removing_lead: Option<Uuid>,
) -> anyhow::Result<()> {
    let transaction = write.transaction();
    let mut handoffs = Vec::new();
    let mut changes = Vec::new();
    let mut assignments = Vec::new();
    let (pending, rosters) = pending_rosters(transaction, tenant, spaces).await?;
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    for row in pending {
        let roster = rosters
            .get(&row.space_id)
            .ok_or_else(|| anyhow::anyhow!("Space roster is missing"))?;
        if row.status != "pending" || eligible(&row, roster) {
            continue;
        }
        let successor = removing_lead.or_else(|| {
            roster
                .iter()
                .find(|member| member.role == "owner")
                .map(|member| member.account_id)
        });
        assignments.push(assignment_model(row.id, row.waits_on, successor, cause)?);
        changes.push((row.id, successor));
        handoffs.push((
            object_refs("request", row.id, Some(row.space_id)),
            [
                (
                    "before".to_owned(),
                    serde_json::json!({"waits_on": row.waits_on}),
                ),
                (
                    "after".to_owned(),
                    serde_json::json!({"waits_on": successor}),
                ),
                ("cause".to_owned(), serde_json::json!(cause)),
            ]
            .into(),
        ));
    }
    requests.set_waiters(&changes).await?;
    RequestAssignmentRepository::builder()
        .connection(transaction)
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

type SpaceRosters = HashMap<Uuid, Vec<member::Model>>;

async fn pending_rosters(
    transaction: &DatabaseTransaction,
    tenant: &str,
    spaces: &[Uuid],
) -> anyhow::Result<(Vec<space_person_request::Model>, SpaceRosters)> {
    let members = MemberRepository::builder().connection(transaction).build();
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let pending = requests.pending_in_spaces(spaces).await?;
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
                    || (member.role == "contributor" && member.account_id != request.requested_by))
        })
}
