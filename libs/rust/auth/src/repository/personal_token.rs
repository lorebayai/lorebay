use crate::domain::stored::{stored_id, stored_time};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::personal_token::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonalTokenRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonalTokenRepository<'_, C> {
    pub async fn waiting_for_request(
        &self,
        tenant: Uuid,
        request: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RequestId.eq(request))
            .filter(Column::EndedAt.is_null())
            .filter(Column::ExpiresAt.gt(now));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn release_request(&self, id: Uuid, now: DateTimeWithTimeZone) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RequestId, Expr::value(Option::<Uuid>::None))
            .col_expr(Column::ReasonCode, Expr::value(Option::<String>::None))
            .col_expr(Column::ReasonName, Expr::value(Option::<String>::None))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.eq(id))
            .filter(Column::EndedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn by_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SecretHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_name(&self, owner: (Uuid, Uuid), name: &str) -> Result<Option<Model>, DbErr> {
        self.find_by_name(owner, name, true).await
    }

    pub async fn read_by_name(
        &self,
        owner: (Uuid, Uuid),
        name: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.find_by_name(owner, name, false).await
    }

    async fn find_by_name(
        &self,
        owner: (Uuid, Uuid),
        name: &str,
        lock: bool,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::AccountId.eq(owner.0))
            .filter(Column::TenantId.eq(owner.1))
            .filter(Column::Name.eq(name));
        let query = if lock && self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn owned(&self, owner: (Uuid, Uuid), target: &str) -> Result<Option<Model>, DbErr> {
        self.find_owned(owner, target, true).await
    }

    pub async fn read_owned(
        &self,
        owner: (Uuid, Uuid),
        target: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.find_owned(owner, target, false).await
    }

    async fn find_owned(
        &self,
        owner: (Uuid, Uuid),
        target: &str,
        lock: bool,
    ) -> Result<Option<Model>, DbErr> {
        if let Some(id) = stored_id(target) {
            let query = Entity::find()
                .filter(Column::AccountId.eq(owner.0))
                .filter(Column::TenantId.eq(owner.1))
                .filter(
                    Condition::any()
                        .add(Column::Id.eq(id))
                        .add(Column::Name.eq(target)),
                )
                .order_by_asc(Column::Id);
            let query = if lock && self.connection.get_database_backend() == DbBackend::Postgres {
                query.lock(LockType::NoKeyUpdate)
            } else {
                query
            };
            let rows = query.all(self.connection).await?;
            return Ok(match rows.as_slice() {
                [row] if row.id == id => Some(row.clone()),
                _ => None,
            });
        }
        self.find_by_name(owner, target, lock).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn page(
        &self,
        owner: (Uuid, Uuid),
        now: DateTimeWithTimeZone,
        after: Option<(DateTimeWithTimeZone, Uuid)>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(owner.0))
            .filter(Column::TenantId.eq(owner.1))
            .filter(Column::ExpiresAt.gt(now));
        if let Some((at, id)) = after {
            query = query.filter(
                Expr::tuple([Expr::col(Column::CreatedAt), Expr::col(Column::Id)])
                    .lt(Expr::tuple([Expr::val(at), Expr::val(id)])),
            );
        }
        query
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn remove_expired_name(
        &self,
        owner: (Uuid, Uuid),
        name: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        let mut removed = Entity::delete_many()
            .filter(Column::AccountId.eq(owner.0))
            .filter(Column::TenantId.eq(owner.1))
            .filter(Column::Name.eq(name))
            .filter(Column::ExpiresAt.lte(now))
            .exec_with_returning(self.connection)
            .await?;
        Ok(removed.pop())
    }

    pub async fn touch(&self, id: Uuid, now: DateTimeWithTimeZone) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::LastUsedAt, Expr::value(now))
            .filter(Column::Id.eq(id))
            .filter(Column::LastUsedAt.lt(now))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn end(
        &self,
        ids: &[Uuid],
        now: DateTimeWithTimeZone,
        state: &str,
        reason: Option<(&str, &str)>,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::update_many()
            .col_expr(Column::EndedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .col_expr(Column::EndState, Expr::value(state))
            .col_expr(Column::ReasonCode, Expr::value(reason.map(|r| r.0)))
            .col_expr(Column::ReasonName, Expr::value(reason.map(|r| r.1)))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::EndedAt.is_null())
            .exec_with_returning(self.connection)
            .await
    }

    pub async fn lock_account(&self, account: Uuid) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::AccountId.eq(account))
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.all(self.connection).await
    }
}

impl<C: ConnectionTrait> PersonalTokenRepository<'_, C> {
    pub async fn lock_tenant(
        &self,
        tenant: Uuid,
        account: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .order_by_asc(Column::Id);
        if let Some(id) = account {
            query = query.filter(Column::AccountId.eq(id));
        }
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.all(self.connection).await
    }
    pub async fn delete_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
    pub async fn count_ids(&self, ids: &[Uuid]) -> Result<u64, DbErr> {
        use sea_orm::PaginatorTrait;
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .count(self.connection)
            .await
    }
}

impl<C: ConnectionTrait> PersonalTokenRepository<'_, C> {
    pub async fn expired_page(
        &self,
        cutoff: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        super::expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::Id, Column::TenantId),
            Column::ExpiresAt.lte(stored_time(cutoff)?),
            after,
            limit,
        )
        .await
    }
    pub async fn delete_expired(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        cutoff: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::ExpiresAt.lte(stored_time(cutoff)?))
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        let ids: Vec<_> = query
            .all(self.connection)
            .await?
            .into_iter()
            .map(|r| r.id)
            .collect();
        self.delete_ids(&ids).await?;
        Ok(ids)
    }
}
