use lorebay_storage::{ScopeKind, scope_has_tombstone};
use sea_orm::sea_query::{Expr, ExprTrait, Iden, IntoCondition, Query, SimpleExpr};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, DeriveIden, EntityTrait, IntoActiveModel, QueryFilter,
    QueryOrder, QuerySelect, TryGetable,
};
use uuid::Uuid;

use crate::entity::refresh_token_history as history_entity;

#[derive(DeriveIden)]
pub(super) enum SpaceTenant {
    DeletedAt,
    Id,
    Slug,
    Table,
}

pub(super) fn live_tenant(tenant: Uuid) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(SpaceTenant::Table)
            .and_where(Expr::col(SpaceTenant::Id).eq(tenant))
            .and_where(Expr::col(SpaceTenant::DeletedAt).is_null())
            .to_owned(),
    )
    .and(scope_has_tombstone(ScopeKind::Tenant, Expr::val(tenant)).not())
}

pub(crate) mod account;
pub(crate) mod account_change;
pub(crate) mod account_deletion;
pub(crate) mod account_email_change;
pub(crate) mod account_identity;
pub(crate) mod account_link;
pub(crate) mod account_password;
pub(crate) mod account_person;
pub(crate) mod account_previous_email;
pub(crate) mod agent_sign_in;
pub(crate) mod appearance;
pub(crate) mod device;
pub(crate) mod device_sign_in_request;
pub(crate) mod oauth_code;
pub(crate) mod operator_act;
pub(crate) mod operator_act_recipient;
pub(crate) mod person_sign_in;
pub(crate) mod personal_token;
pub(crate) mod refresh_token_history;
pub(crate) mod session;
pub(crate) mod setup_link;
pub(crate) mod setup_link_confirm;
pub(crate) mod sign_in_attempt_receipt;
pub(crate) mod sign_up_allowlist;
pub(crate) mod token_signing_key;

pub(crate) use oauth_client::*;

pub(super) fn no_refresh_history(
    fk_col: history_entity::Column,
    parent_entity: impl Iden + 'static,
    parent_id: impl Iden + 'static,
) -> SimpleExpr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(history_entity::Entity)
            .and_where(
                Expr::col((history_entity::Entity, fk_col)).equals((parent_entity, parent_id)),
            )
            .take(),
    )
    .not()
}

pub(super) async fn expired_owner_page<E, O>(
    connection: &impl ConnectionTrait,
    (id_col, owner_col): (E::Column, E::Column),
    filter: impl IntoCondition,
    after: Option<Uuid>,
    limit: u64,
) -> Result<Vec<(Uuid, O)>, DbErr>
where
    E: EntityTrait,
    O: TryGetable + Send,
{
    let mut query = E::find()
        .select_only()
        .column(id_col)
        .column(owner_col)
        .filter(filter);
    if let Some(after) = after {
        query = query.filter(id_col.gt(after));
    }
    query
        .order_by_asc(id_col)
        .limit(limit)
        .into_tuple::<(Uuid, O)>()
        .all(connection)
        .await
}

pub(super) async fn delete_matching_ids<E>(
    connection: &impl ConnectionTrait,
    id_col: E::Column,
    ids: &[Uuid],
    filter: impl IntoCondition,
    id_of: impl Fn(&E::Model) -> Uuid,
) -> Result<Vec<Uuid>, DbErr>
where
    E: EntityTrait,
    E::Model: IntoActiveModel<E::ActiveModel>,
{
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut deleted: Vec<Uuid> = E::delete_many()
        .filter(id_col.is_in(ids.iter().copied()))
        .filter(filter)
        .exec_with_returning(connection)
        .await?
        .iter()
        .map(id_of)
        .collect();
    deleted.sort_unstable();
    Ok(deleted)
}

pub(super) async fn delete_in_tenant<E>(
    connection: &impl ConnectionTrait,
    tenant_col: E::Column,
    account_col: E::Column,
    tenant_id: Uuid,
    account_id: Option<Uuid>,
) -> Result<(), DbErr>
where
    E: EntityTrait,
{
    let mut query = E::delete_many().filter(tenant_col.eq(tenant_id));
    if let Some(account_id) = account_id {
        query = query.filter(account_col.eq(account_id));
    }
    query.exec(connection).await?;
    Ok(())
}

mod oauth_client;

pub(crate) mod agent;
pub(crate) mod agent_session;
pub(crate) mod agent_sign_in_agent;
pub(crate) mod hand_off;
