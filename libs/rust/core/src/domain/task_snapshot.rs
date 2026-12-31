use std::time::Duration;

use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DbErr, Select};
use uuid::Uuid;

use crate::entity::space_task;
use crate::repository::{NamespaceTaskQuery, TaskSnapshot, task_request_scope};

pub(in crate::domain) async fn for_tasks<C: ConnectionTrait>(
    conn: &C,
    ids: &[Uuid],
    db_now: DateTime<Utc>,
    lease: Duration,
) -> Result<TaskSnapshot, DbErr> {
    from_scope(conn, TaskSnapshot::tasks_scope(ids), true, db_now, lease).await
}

pub(in crate::domain) async fn for_goals<C: ConnectionTrait>(
    conn: &C,
    (tenant, goals): (Uuid, &[Uuid]),
    db_now: DateTime<Utc>,
    lease: Duration,
) -> Result<TaskSnapshot, DbErr> {
    from_scope(
        conn,
        TaskSnapshot::goals_scope(tenant, goals),
        true,
        db_now,
        lease,
    )
    .await
}

pub(in crate::domain) async fn for_spaces<C: ConnectionTrait>(
    conn: &C,
    spaces: &[Uuid],
    agents: Option<&[Uuid]>,
    db_now: DateTime<Utc>,
    lease: Duration,
) -> Result<TaskSnapshot, DbErr> {
    from_scope(
        conn,
        TaskSnapshot::spaces_scope(spaces, agents),
        true,
        db_now,
        lease,
    )
    .await
}

pub(in crate::domain) async fn for_spaces_all_requests<C: ConnectionTrait>(
    conn: &C,
    spaces: &[Uuid],
    db_now: DateTime<Utc>,
    lease: Duration,
) -> Result<TaskSnapshot, DbErr> {
    from_scope(
        conn,
        TaskSnapshot::spaces_scope(spaces, None),
        false,
        db_now,
        lease,
    )
    .await
}

pub(in crate::domain) async fn for_namespace<C: ConnectionTrait>(
    conn: &C,
    query: &NamespaceTaskQuery<'_>,
    spaces: &[Uuid],
    db_now: DateTime<Utc>,
    lease: Duration,
) -> Result<TaskSnapshot, DbErr> {
    from_scope(
        conn,
        TaskSnapshot::namespace_scope(query, spaces),
        true,
        db_now,
        lease,
    )
    .await
}

async fn from_scope<C: ConnectionTrait>(
    conn: &C,
    scope: Select<space_task::Entity>,
    blocking_only: bool,
    db_now: DateTime<Utc>,
    lease: Duration,
) -> Result<TaskSnapshot, DbErr> {
    let request_scope = task_request_scope(scope, blocking_only);
    let picks = super::goals::request_picks(conn, request_scope, db_now).await?;
    Ok(TaskSnapshot::from_picks(db_now, lease, picks))
}
