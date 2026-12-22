use sea_orm::ActiveValue::{Set, Unchanged};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, Cond, Expr, ExprTrait, JoinType, LockType, Order, Query, SelectStatement,
};
use sea_orm::{
    ActiveEnum as _, ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveIden,
    EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_person::{ActiveModel, Column, Entity, Model};
use crate::entity::{account, account_change};
use crate::repository::account_change::AccountChangeKind;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRow {
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    pub role: Option<String>,
    pub removed_at: Option<DateTimeWithTimeZone>,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgMemberRow {
    pub person_id: Uuid,
    pub role: Option<String>,
    pub email: Option<String>,
    pub email_verified_at: Option<DateTimeWithTimeZone>,
    pub deleting: bool,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OrgRoleRow {
    pub person_id: Uuid,
    pub role: Option<String>,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonAccountRow {
    pub person_id: Uuid,
    pub account_id: Uuid,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TenantLinkRow {
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub person_id: Uuid,
}

impl<C: ConnectionTrait> AccountPersonRepository<'_, C> {
    pub async fn account_people(&self, account_id: Uuid) -> Result<Vec<AccountPersonRow>, DbErr> {
        // A deleted org's link stays after its person's rows are removed.
        let query = people_select(JoinType::LeftJoin)
            .column((Entity, Column::TenantId))
            .column((SpacePerson::Table, SpacePerson::RemovedAt))
            .and_where(Expr::col((Entity, Column::AccountId)).eq(account_id))
            .order_by((Entity, Column::TenantId), Order::Asc)
            .order_by((Entity, Column::PersonId), Order::Asc)
            .to_owned();
        AccountPersonRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn active_roles(
        &self,
        tenant: Uuid,
        person: Option<Uuid>,
        role: Option<&str>,
    ) -> Result<Vec<OrgRoleRow>, DbErr> {
        let mut query = active_people_select(tenant);
        if let Some(person) = person {
            query.and_where(Expr::col((Entity, Column::PersonId)).eq(person));
        }
        if let Some(role) = role {
            query.and_where(Expr::col((Entity, Column::Role)).eq(role));
        }
        OrgRoleRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn active_members(&self, tenant: Uuid) -> Result<Vec<OrgMemberRow>, DbErr> {
        let query = active_members_select(tenant)
            .columns([
                (account::Entity, account::Column::Email),
                (account::Entity, account::Column::EmailVerifiedAt),
            ])
            .expr_as(
                Expr::col((account_change::Entity, account_change::Column::Id)).is_not_null(),
                Alias::new("deleting"),
            )
            .to_owned();
        OrgMemberRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn in_tenant(&self, tenant_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .all(self.connection)
            .await
    }

    pub async fn by_account_and_tenant(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((account_id, tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .all(self.connection)
            .await
    }

    pub async fn by_person(
        &self,
        tenant_id: Uuid,
        person_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::PersonId.eq(person_id))
            .one(self.connection)
            .await
    }

    pub async fn lock_share(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::Share).await
    }

    pub async fn lock_no_key_update(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::NoKeyUpdate)
            .await
    }

    pub async fn lock_for_removal(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_link(account_id, tenant_id, LockType::Update)
            .await
    }

    pub async fn set_role(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
        role: &str,
    ) -> Result<Model, DbErr> {
        ActiveModel {
            account_id: Unchanged(account_id),
            tenant_id: Unchanged(tenant_id),
            role: Set(Some(role.to_owned())),
            ..Default::default()
        }
        .update(self.connection)
        .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn accounts_by_persons(
        &self,
        tenant_id: Uuid,
        person_ids: &[Uuid],
    ) -> Result<Vec<PersonAccountRow>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::PersonId, Column::AccountId])
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::PersonId.is_in(person_ids.iter().copied()))
            .into_model::<PersonAccountRow>()
            .all(self.connection)
            .await
    }

    pub async fn person_identities(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid, Option<String>)>, DbErr> {
        let deleting = Query::select()
            .expr(Expr::val(1))
            .from(account_change::Entity)
            .and_where(
                Expr::col(account_change::Column::AccountId).equals((Entity, Column::AccountId)),
            )
            .and_where(
                Expr::col(account_change::Column::Kind).eq(AccountChangeKind::Deletion.to_value()),
            )
            .to_owned();
        let query = active_people_select(tenant_id)
            .column((Entity, Column::AccountId))
            .and_where(Expr::col((Entity, Column::PersonId)).is_in(ids.iter().copied()))
            .and_where(Expr::exists(deleting).not())
            .to_owned();
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| {
                Ok((
                    row.try_get("", "person_id")?,
                    row.try_get("", "account_id")?,
                    row.try_get("", "role")?,
                ))
            })
            .collect()
    }

    pub async fn links_by_accounts(
        &self,
        account_ids: &[Uuid],
    ) -> Result<Vec<TenantLinkRow>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::AccountId, Column::TenantId, Column::PersonId])
            .filter(Column::AccountId.is_in(account_ids.iter().copied()))
            .order_by_asc(Column::AccountId)
            .order_by_asc(Column::TenantId)
            .order_by_asc(Column::PersonId)
            .into_model::<TenantLinkRow>()
            .all(self.connection)
            .await
    }

    async fn lock_link(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
        mode: LockType,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id((account_id, tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(mode);
        }
        query.one(self.connection).await
    }
}

pub(crate) fn tenant_roles_select(tenant_id: Uuid) -> SelectStatement {
    Query::select()
        .column(Column::PersonId)
        .column(Column::Role)
        .from(Entity)
        .and_where(Column::TenantId.eq(tenant_id))
        .to_owned()
}

pub(crate) fn live_member_ids(tenant: Uuid) -> SelectStatement {
    active_members_select(tenant)
        .clear_selects()
        .clear_order_by()
        .column((Entity, Column::PersonId))
        .and_where(Expr::col((account_change::Entity, account_change::Column::Id)).is_null())
        .to_owned()
}

#[derive(DeriveIden)]
enum SpacePerson {
    Id,
    RemovedAt,
    Table,
    TenantId,
}

fn active_members_select(tenant: Uuid) -> SelectStatement {
    active_people_select(tenant)
        .inner_join(
            account::Entity,
            Expr::col((account::Entity, account::Column::Id)).equals((Entity, Column::AccountId)),
        )
        .join(
            JoinType::LeftJoin,
            account_change::Entity,
            Cond::all()
                .add(
                    Expr::col((account_change::Entity, account_change::Column::AccountId))
                        .equals((Entity, Column::AccountId)),
                )
                .add(
                    Expr::col((account_change::Entity, account_change::Column::Kind))
                        .eq(AccountChangeKind::Deletion.to_value()),
                ),
        )
        .to_owned()
}

fn active_people_select(tenant: Uuid) -> SelectStatement {
    people_select(JoinType::InnerJoin)
        .and_where(Expr::col((Entity, Column::TenantId)).eq(tenant))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .order_by((Entity, Column::PersonId), Order::Asc)
        .to_owned()
}

fn people_select(join: JoinType) -> SelectStatement {
    Query::select()
        .columns([(Entity, Column::PersonId), (Entity, Column::Role)])
        .from(Entity)
        .join(
            join,
            SpacePerson::Table,
            Cond::all()
                .add(
                    Expr::col((SpacePerson::Table, SpacePerson::Id))
                        .equals((Entity, Column::PersonId)),
                )
                .add(
                    Expr::col((SpacePerson::Table, SpacePerson::TenantId))
                        .equals((Entity, Column::TenantId)),
                ),
        )
        .to_owned()
}
