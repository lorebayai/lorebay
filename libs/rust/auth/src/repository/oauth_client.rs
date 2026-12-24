use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Condition, Expr, LockType, OnConflict, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::delete_matching_ids;
use crate::domain::id::decode_random_id;
use crate::domain::names_document;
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
            .filter(client_condition(client_id))
            .one(self.connection)
            .await
    }

    pub(crate) async fn lock_client_id(&self, client_id: &str) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // All who connect a document app share its row, so this lock only stops a delete.
            let lock = if names_document(client_id) {
                LockType::KeyShare
            } else {
                LockType::Update
            };
            Entity::find()
                .filter(client_condition(client_id))
                .lock(lock)
                .one(self.connection)
                .await?;
        }
        Ok(())
    }

    /// Locks the client and returns it as it now is.
    pub(crate) async fn lock_by_id(
        &self,
        id: Uuid,
        lock: LockType,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(lock)
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    /// Stores a document app's latest metadata on the one row its address has.
    pub(crate) async fn upsert_document(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(
                OnConflict::column(Column::MetadataUrl)
                    .update_columns([
                        Column::ClientName,
                        Column::Metadata,
                        Column::MetadataFetchedAt,
                        Column::MetadataRefusal,
                    ])
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    /// Stops a document app's stored copy from serving until it is read again.
    pub(crate) async fn forget_document(
        &self,
        metadata_url: &str,
        refusal: String,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(
                Column::MetadataFetchedAt,
                Expr::value(None::<DateTimeWithTimeZone>),
            )
            .col_expr(Column::MetadataRefusal, Expr::value(refusal))
            .filter(Column::MetadataUrl.eq(metadata_url))
            .exec(self.connection)
            .await?;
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

fn client_condition(client_id: &str) -> Condition {
    if names_document(client_id) {
        Condition::all().add(Column::MetadataUrl.eq(client_id))
    } else {
        Condition::all()
            .add(Column::ClientId.eq(decode_random_id(client_id)))
            .add(Column::MetadataUrl.is_null())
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
        .add(
            // A document app still being read stays.
            Condition::any()
                .add(Column::MetadataFetchedAt.is_null())
                .add(Column::MetadataFetchedAt.lt(stored_time(created_before)?)),
        )
        .add(Column::Id.not_in_subquery(referenced_clients)))
}
