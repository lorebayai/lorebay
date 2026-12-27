use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{
    ActiveEnum as _, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::live_tenant;
use crate::entity::setup_link::{ActiveModel, Column, Entity, Model};
use crate::entity::{account, account_change};
use crate::repository::account_change::AccountChangeKind;

pub(crate) const CODE_LABEL: &str = "setup-link";
const ELIGIBLE_ACCOUNT: &str = "eligible_account";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SetupLinkRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SetupLinkRepository<'_, C> {
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_id_for_account(
        &self,
        tenant: Uuid,
        id: Uuid,
        account: Option<Uuid>,
    ) -> Result<Option<(Model, bool)>, DbErr> {
        let deleting = Query::select()
            .expr(Expr::val(1))
            .from(account_change::Entity)
            .and_where(
                Expr::col(account_change::Column::AccountId)
                    .equals((account::Entity, account::Column::Id)),
            )
            .and_where(account_change::Column::Kind.eq(AccountChangeKind::Deletion.to_value()))
            .to_owned();
        let eligible = Query::select()
            .expr(Expr::val(1))
            .from(account::Entity)
            .and_where(account::Column::Id.eq(account))
            .and_where(account::Column::EmailVerifiedAt.is_not_null())
            .and_where(
                Expr::col((account::Entity, account::Column::EmailKey))
                    .equals((Entity, Column::EmailKey)),
            )
            .and_where(
                Expr::col((Entity, Column::SignedUpAccountId))
                    .is_null()
                    .or(Expr::col((Entity, Column::SignedUpAccountId))
                        .equals((account::Entity, account::Column::Id))),
            )
            .and_where(Expr::not_exists(deleting))
            .to_owned();
        let query = Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .column_as(Expr::exists(eligible), ELIGIBLE_ACCOUNT)
            .into_query();
        self.connection
            .query_one(&query)
            .await?
            .map(|row| {
                Ok((
                    Model::from_query_result(&row, "")?,
                    row.try_get("", ELIGIBLE_ACCOUNT)?,
                ))
            })
            .transpose()
    }

    pub async fn by_code_hash(&self, code_hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::CodeHash.eq(code_hash))
            .one(self.connection)
            .await
    }

    pub async fn lock_by_code_hash(&self, code_hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::CodeHash.eq(code_hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn live_naming(
        &self,
        email_key: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::EmailKey.eq(email_key))
            .filter(Column::UsedAt.is_null())
            .filter(Column::SignedUpAccountId.is_null())
            .filter(Column::ExpiresAt.gt(now))
            .order_by_asc(Column::CreatedAt)
            .one(self.connection)
            .await
    }

    pub async fn live_ids(
        &self,
        tenant: Uuid,
        ids: Vec<Uuid>,
        now: DateTimeWithTimeZone,
    ) -> Result<Vec<Uuid>, DbErr> {
        tenant_links(tenant)
            .select_only()
            .column(Column::Id)
            .filter(Column::Id.is_in(ids))
            .filter(Column::UsedAt.is_null())
            .filter(Column::ExpiresAt.gt(now))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn by_id_in_live_tenant(
        &self,
        tenant: Uuid,
        link: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        tenant_links(tenant)
            .filter(Column::Id.eq(link))
            .one(self.connection)
            .await
    }

    pub async fn live_for_account(
        &self,
        account_id: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::UsedAt.is_null())
            .filter(Column::ExpiresAt.gt(now))
            .one(self.connection)
            .await
    }

    /// Ends each unused link that names the account.
    pub async fn end_for_account(
        &self,
        account_id: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::UsedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::UsedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn end_in_tenant(
        &self,
        tenant: Uuid,
        ids: Vec<Uuid>,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::UsedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids))
            .filter(Column::EmailKey.is_not_null())
            .filter(Column::UsedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_for_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn lock_by_tenant_and_email_key(
        &self,
        tenant_id: Uuid,
        email_key: &str,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::EmailKey.eq(email_key));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn lock_in_tenant(&self, tenant_id: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant_id));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn delete_in_tenant(&self, tenant_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

fn tenant_links(tenant: Uuid) -> Select<Entity> {
    Entity::find()
        .filter(Column::TenantId.eq(tenant))
        .filter(live_tenant(tenant))
}
