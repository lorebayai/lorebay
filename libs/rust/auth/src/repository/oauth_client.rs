use sea_orm::sea_query::{Condition, Expr, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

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

    pub(crate) async fn delete_unused(&self, created_before: i64, now: i64) -> Result<u64, DbErr> {
        let pending_clients = Query::select()
            .column(oauth_code::Column::OauthClientId)
            .from(oauth_code::Entity)
            .and_where(oauth_code::Column::ExpiresAt.gt(stored_time(now)?))
            .and_where(oauth_code::Column::ExchangedAt.is_null())
            .and_where(oauth_code::Column::OauthClientId.is_not_null())
            .to_owned();
        let unused = Condition::all()
            .add(Column::FirstAuthorizedAt.is_null())
            .add(Column::CreatedAt.lt(stored_time(created_before)?))
            .add(Column::Id.not_in_subquery(pending_clients));
        let mut deletion = Entity::delete_many().filter(unused.clone());
        if self.connection.get_database_backend() == DbBackend::Postgres {
            let candidates = Entity::find()
                .filter(unused)
                .lock_exclusive()
                .all(self.connection)
                .await?;
            // A consent may commit while the locking read waits; recheck with a fresh snapshot.
            deletion =
                deletion.filter(Column::Id.is_in(candidates.into_iter().map(|client| client.id)));
        }
        Ok(deletion.exec(self.connection).await?.rows_affected)
    }
}
