use sea_orm::sea_query::{Condition, Expr, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::delete_matching_ids;
use crate::domain::id::decode_random_id;
use crate::domain::stored::stored_time;
use crate::entity::oauth_client::{ActiveModel, Column, Entity, Model};
use crate::entity::oauth_code;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OAuthClientRepository<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> OAuthClientRepository<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub(crate) async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub(crate) async fn by_client_id(&self, client_id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::ClientId.eq(decode_random_id(client_id)))
            .one(self.connection)
            .await
    }

    pub(crate) async fn lock_client_id(&self, client_id: &str) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            Entity::find()
                .filter(Column::ClientId.eq(decode_random_id(client_id)))
                .lock_exclusive()
                .one(self.connection)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn mark_authorized(&self, id: Uuid, now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::FirstAuthorizedAt, Expr::value(stored_time(now)?))
            .filter(Column::Id.eq(id))
            .filter(Column::FirstAuthorizedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn unused_page(
        &self,
        created_before: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(unused_condition(created_before)?);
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

    pub(crate) async fn delete_unused_in(
        &self,
        ids: &[Uuid],
        created_before: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let condition = unused_condition(created_before)?;
        let selected = if self.connection.get_database_backend() == DbBackend::Postgres {
            let locked = Entity::find()
                .select_only()
                .column(Column::Id)
                .filter(Column::Id.is_in(ids.iter().copied()))
                .filter(condition.clone())
                .lock_exclusive()
                .into_tuple::<Uuid>()
                .all(self.connection)
                .await?;
            if locked.is_empty() {
                return Ok(Vec::new());
            }
            // A consent may commit while the locking read waits; recheck with a fresh snapshot.
            locked
        } else {
            ids.to_vec()
        };
        delete_matching_ids::<Entity>(self.connection, Column::Id, &selected, condition, |row| {
            row.id
        })
        .await
    }
}

fn unused_condition(created_before: i64) -> Result<Condition, DbErr> {
    let referenced_clients = Query::select()
        .column(oauth_code::Column::OauthClientId)
        .from(oauth_code::Entity)
        .to_owned();
    Ok(Condition::all()
        .add(Column::FirstAuthorizedAt.is_null())
        .add(Column::CreatedAt.lt(stored_time(created_before)?))
        .add(Column::Id.not_in_subquery(referenced_clients)))
}
