use lorebay_database::one_unless_held;
use lorebay_types::{HashKey, Secret};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Cond, Expr, ExprTrait, JoinType, LockType, Query};
use sea_orm::{
    ActiveEnum as _, ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr,
    EntityTrait, FromQueryResult, NotSet, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
    RelationTrait, Select, Set, Unchanged,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SpaceTenant;

use crate::database_accounts::Login;
use crate::entity::account::{ActiveModel, Column, Entity, Model};
use crate::entity::{account_change, account_password, account_person};
use crate::repository::account_change::AccountChangeKind;
use crate::sign_up_policy::address::address_key;

/// An account's `(id, stopped_at, restarted_at)`.
pub(crate) type StopRow = (
    Uuid,
    Option<DateTimeWithTimeZone>,
    Option<DateTimeWithTimeZone>,
);

/// The account a login names, its password hash and when that password was set.
pub(crate) type LoginRow = (Uuid, Option<Secret<String>>, Option<DateTimeWithTimeZone>);

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountEmailRow {
    pub id: Uuid,
    pub email: Option<String>,
    pub email_verified_at: Option<DateTimeWithTimeZone>,
    pub deleting: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountRepository<'_, C> {
    pub async fn message_recipient_ids(&self) -> Result<Vec<Uuid>, DbErr> {
        message_recipient_query()
            .select_only()
            .column(Column::Id)
            .order_by_asc(Column::Id)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn message_recipient_count(&self) -> Result<u64, DbErr> {
        message_recipient_query().count(self.connection).await
    }

    pub async fn login_row(
        &self,
        login: &Login,
        hash_key: &HashKey,
    ) -> Result<Option<LoginRow>, DbErr> {
        let filter = match login {
            Login::Address(address) => {
                Expr::col((Entity, Column::EmailKey)).eq(address_key(hash_key, address))
            }
            Login::Username(username) => {
                Expr::col((SpaceTenant::Table, SpaceTenant::Slug)).eq(username.as_str())
            }
        };
        let query = Query::select()
            .column((Entity, Column::Id))
            .column((
                account_password::Entity,
                account_password::Column::PasswordHash,
            ))
            .column((account_password::Entity, account_password::Column::SetAt))
            .from(Entity)
            .join(
                JoinType::InnerJoin,
                SpaceTenant::Table,
                Expr::col((Entity, Column::NamespaceTenantId))
                    .equals((SpaceTenant::Table, SpaceTenant::Id)),
            )
            .join(
                JoinType::LeftJoin,
                account_password::Entity,
                Expr::col((Entity, Column::Id)).equals((
                    account_password::Entity,
                    account_password::Column::AccountId,
                )),
            )
            .and_where(Expr::col((SpaceTenant::Table, SpaceTenant::DeletedAt)).is_null())
            .and_where(Expr::col((Entity, Column::StoppedAt)).is_null())
            .and_where(filter)
            .to_owned();
        self.connection
            .query_one(&query)
            .await?
            .map(|row| {
                Ok((
                    row.try_get_by_index(0)?,
                    row.try_get_by_index::<Option<String>>(1)?.map(Secret::from),
                    row.try_get_by_index(2)?,
                ))
            })
            .transpose()
    }

    pub async fn person_time_zone(&self, person: &str) -> Result<Option<String>, DbErr> {
        let Some(person) = super::super::domain::stored::stored_id(person) else {
            return Ok(None);
        };
        account_person::Entity::find()
            .select_only()
            .column(Column::TimeZone)
            .join(JoinType::InnerJoin, account_person::Relation::Account.def())
            .filter(account_person::Column::PersonId.eq(person))
            .into_tuple::<String>()
            .one(self.connection)
            .await
    }
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_namespace(&self, tenant_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::NamespaceTenantId.eq(tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn by_namespaces(&self, tenant_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::NamespaceTenantId.is_in(tenant_ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn namespaces_among(&self, tenant_ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::NamespaceTenantId)
            .filter(Column::NamespaceTenantId.is_in(tenant_ids.iter().copied()))
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn by_email_key(&self, key: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::EmailKey.eq(key))
            .one(self.connection)
            .await
    }

    pub async fn unverified_by_email(&self, email: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::Email.eq(email))
            .filter(Column::EmailVerifiedAt.is_null())
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn by_verified_email_key(&self, key: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::EmailKey.eq(key))
            .filter(Column::EmailVerifiedAt.is_not_null())
            .one(self.connection)
            .await
    }

    pub async fn lock_key_share(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        self.lock_with(id, LockType::KeyShare).await
    }

    pub async fn lock_share(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        self.lock_with(id, LockType::Share).await
    }

    pub async fn lock_for_no_key_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        self.lock_with(id, LockType::NoKeyUpdate).await
    }

    pub async fn lock_for_no_key_update_by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn lock_unless_held(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        one_unless_held(self.connection, Entity::find_by_id(id)).await
    }

    pub async fn lock_for_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        self.lock_with(id, LockType::Update).await
    }

    async fn lock_with(&self, id: Uuid, mode: LockType) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(mode);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    /// Stops the account at `at`, or starts it again then.
    pub async fn set_stop(
        &self,
        id: Uuid,
        stopped: bool,
        at: DateTimeWithTimeZone,
    ) -> Result<Model, DbErr> {
        let (stopped_at, restarted_at) = if stopped {
            (Set(Some(at)), NotSet)
        } else {
            (Set(None), Set(Some(at)))
        };
        ActiveModel {
            id: Unchanged(id),
            stopped_at,
            restarted_at,
            ..Default::default()
        }
        .update(self.connection)
        .await
    }

    /// Each account's `(id, stopped_at, restarted_at)`, of those a server ever stopped.
    pub async fn stops_by_ids(&self, ids: &[Uuid]) -> Result<Vec<StopRow>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::StoppedAt, Column::RestartedAt])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(
                Condition::any()
                    .add(Column::StoppedAt.is_not_null())
                    .add(Column::RestartedAt.is_not_null()),
            )
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn mark_signed_in(&self, account: &Model) -> Result<(), DbErr> {
        if !account.signed_in_before {
            self.update(ActiveModel {
                id: Unchanged(account.id),
                signed_in_before: Set(true),
                ..Default::default()
            })
            .await?;
        }
        Ok(())
    }

    pub async fn raise_display_revision(&self, id: Uuid) -> Result<Option<i64>, DbErr> {
        Ok(Entity::update_many()
            .col_expr(
                Column::DisplayRevision,
                Expr::col(Column::DisplayRevision).add(1),
            )
            .filter(Column::Id.eq(id))
            .exec_with_returning(self.connection)
            .await?
            .into_iter()
            .next()
            .map(|account| account.display_revision))
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }

    pub async fn clear_adding_tenant(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::AddingTenantId, Expr::value(Option::<Uuid>::None))
            .filter(Column::Id.eq(id))
            .filter(Column::AddingTenantId.is_not_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn ids_page(&self, after: Option<Uuid>, limit: u64) -> Result<Vec<Uuid>, DbErr> {
        let mut query = Entity::find().select_only().column(Column::Id);
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn lock_key_share_time_zones(
        &self,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .columns([Column::Id, Column::TimeZone])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::KeyShare);
        }
        query
            .into_tuple::<(Uuid, String)>()
            .all(self.connection)
            .await
    }

    pub async fn time_zones_by_ids(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::TimeZone])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple::<(Uuid, String)>()
            .all(self.connection)
            .await
    }

    /// Each account's ID, chosen language tag and detected language tag.
    pub async fn languages_by_ids(
        &self,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Option<String>, Option<String>)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::Language, Column::LanguageDetected])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn email_rows_by_ids(&self, ids: &[Uuid]) -> Result<Vec<AccountEmailRow>, DbErr> {
        let query = Query::select()
            .columns([
                (Entity, Column::Id),
                (Entity, Column::Email),
                (Entity, Column::EmailVerifiedAt),
            ])
            .expr_as(
                Expr::col((account_change::Entity, account_change::Column::Id)).is_not_null(),
                Alias::new("deleting"),
            )
            .from(Entity)
            .join(
                JoinType::LeftJoin,
                account_change::Entity,
                Cond::all()
                    .add(
                        Expr::col((account_change::Entity, account_change::Column::AccountId))
                            .equals((Entity, Column::Id)),
                    )
                    .add(
                        Expr::col((account_change::Entity, account_change::Column::Kind))
                            .eq(AccountChangeKind::Deletion.to_value()),
                    ),
            )
            .and_where(Expr::col((Entity, Column::Id)).is_in(ids.iter().copied()))
            .to_owned();
        AccountEmailRow::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn personal_namespaces_by_ids(
        &self,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        account_person::Entity::find()
            .select_only()
            .columns([
                account_person::Column::AccountId,
                account_person::Column::TenantId,
                account_person::Column::PersonId,
            ])
            .join(JoinType::InnerJoin, account_person::Relation::Account.def())
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(
                Expr::col((account_person::Entity, account_person::Column::TenantId))
                    .equals((Entity, Column::NamespaceTenantId)),
            )
            .into_tuple::<(Uuid, Uuid, Uuid)>()
            .all(self.connection)
            .await
    }
}

fn message_recipient_query() -> Select<Entity> {
    // An operator broadcast deliberately scans all accounts, including stopped accounts.
    Entity::find()
        .filter(Column::EmailVerifiedAt.is_not_null())
        .filter(
            Column::Id.not_in_subquery(
                Query::select()
                    .column(account_change::Column::AccountId)
                    .from(account_change::Entity)
                    .and_where(
                        Expr::col(account_change::Column::Kind)
                            .eq(AccountChangeKind::Deletion.to_value()),
                    )
                    .to_owned(),
            ),
        )
}
