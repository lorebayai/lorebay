use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::entity::prelude::Json;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::extension::postgres::PgBinOper;
use sea_orm::sea_query::extension::sqlite::SqliteBinOper;
use sea_orm::sea_query::{BinOper, Expr, ExprTrait, Func, Query, SelectStatement};
use sea_orm::{
    ActiveEnum as _, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveIden,
    EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_person::SpacePerson;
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

#[derive(DeriveIden)]
enum Space {
    Id,
    Table,
    TenantId,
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

    pub async fn stored_offers(&self, tenant: Uuid, link: Uuid) -> Result<Option<Json>, DbErr> {
        let offers = tenant_offers(self.connection.get_database_backend());
        let found = tenant_links(tenant)
            .select_only()
            .column_as(Expr::SubQuery(None, Box::new(offers.into())), "offers")
            .filter(Column::Id.eq(link))
            .into_tuple::<Option<Json>>()
            .one(self.connection)
            .await?;
        Ok(found.map(|offers| offers.unwrap_or_else(|| Json::Array(Vec::new()))))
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

fn tenant_offers(backend: DbBackend) -> SelectStatement {
    let mut query = Query::select();
    let spaces = Expr::col((Entity, Column::Spaces));
    let (offer, position) = if backend == DbBackend::Postgres {
        let last = Expr::expr(Func::cust("jsonb_array_length").arg(spaces.clone())).sub(1);
        query.from_function(
            Func::cust("generate_series").arg(0).arg(last),
            "offer_index",
        );
        let position = Expr::col("offer_index");
        (
            spaces.binary(PgBinOper::GetJsonField, position.clone()),
            position,
        )
    } else {
        query.from_function(Func::cust("json_each").arg(spaces), "offer");
        (Expr::col(("offer", "value")), Expr::col(("offer", "key")))
    };
    let field: BinOper = if backend == DbBackend::Postgres {
        PgBinOper::CastJsonField.into()
    } else {
        SqliteBinOper::CastJsonField.into()
    };
    let space_id = offer_uuid(backend, offer.clone().binary(field, "space_id"));
    let giver = offer.clone().binary(field, "given_by");
    let in_tenant = Expr::col((Entity, Column::TenantId));
    let space = Query::select()
        .expr(Expr::val(1))
        .from(Space::Table)
        .and_where(Expr::col((Space::Table, Space::Id)).eq(space_id))
        .and_where(Expr::col((Space::Table, Space::TenantId)).eq(in_tenant.clone()))
        .and_where(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Space,
            Expr::col((Space::Table, Space::Id)),
        )))
        .to_owned();
    let person = Query::select()
        .expr(Expr::val(1))
        .from(SpacePerson::Table)
        .and_where(
            Expr::col((SpacePerson::Table, SpacePerson::Id)).eq(offer_uuid(backend, giver.clone())),
        )
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::TenantId)).eq(in_tenant))
        .to_owned();
    query
        .expr(ordered_offers(backend, offer, position))
        .and_where(Expr::exists(space))
        .and_where(giver.is_null().or(Expr::exists(person)))
        .to_owned()
}

fn offer_uuid(backend: DbBackend, value: Expr) -> Expr {
    if backend == DbBackend::Postgres {
        return value.cast_as("uuid");
    }
    // SQLite stores UUID keys as bytes and the offers store them as text.
    let hex = Func::cust("replace").arg(value).arg("-").arg("");
    Func::cust("unhex").arg(hex).into()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot order the inputs to a JSON aggregate"
)]
fn ordered_offers(backend: DbBackend, value: Expr, position: Expr) -> Expr {
    let sql = if backend == DbBackend::Postgres {
        "jsonb_agg($1 ORDER BY $2)"
    } else {
        "json_group_array(json(?) ORDER BY ?)"
    };
    Expr::cust_with_exprs(sql, [value, position])
}
