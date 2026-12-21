use std::collections::HashMap;

use sea_orm::sea_query::{Alias, Expr, ExprTrait, JoinType, Order, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, FromQueryResult,
    QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::RESULT_BATCH;
use crate::entity::space_agent_file_version as file_version;
use crate::entity::space_comment::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CommentRecordKey {
    pub tenant_id: Uuid,
    pub kind: &'static str,
    pub record_id: Uuid,
}

#[derive(Clone, Copy)]
pub(crate) enum CommentVersions<'a> {
    File(Uuid),
    Listed(&'a [Uuid]),
    Unversioned,
}

#[derive(Debug, FromQueryResult)]
pub(crate) struct CommentThreadSize {
    pub id: Uuid,
    pub number: i64,
    pub size: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CommentRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> CommentRepository<'_, C> {
    pub async fn thread_sizes(
        &self,
        key: CommentRecordKey,
        versions: CommentVersions<'_>,
    ) -> Result<Vec<CommentThreadSize>, DbErr> {
        let reply = Alias::new("reply");
        let first_visible = present_in_versions(None, versions);
        let reply_count = Expr::col((reply.clone(), Column::Id)).count();
        let size = reply_count.clone().add(1);
        let query = Query::select()
            .columns([(Entity, Column::Id), (Entity, Column::Number)])
            .expr_as(size, Alias::new("size"))
            .from(Entity)
            .join_as(
                JoinType::LeftJoin,
                Entity,
                reply.clone(),
                replies_to(&reply).add(present_in_versions(Some(reply), versions)),
            )
            .cond_where(scoped(key).add(Expr::col((Entity, Column::ThreadId)).is_null()))
            .group_by_columns([
                (Entity, Column::Id),
                (Entity, Column::Number),
                (Entity, Column::State),
                (Entity, Column::VersionId),
            ])
            .cond_having(Condition::any().add(first_visible).add(reply_count.gt(0)))
            .order_by((Entity, Column::Number), Order::Asc)
            .to_owned();
        CommentThreadSize::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn thread_rows(
        &self,
        key: CommentRecordKey,
        threads: &[Uuid],
        versions: CommentVersions<'_>,
    ) -> Result<Vec<Model>, DbErr> {
        if threads.is_empty() {
            return Ok(Vec::new());
        }
        in_record(key)
            .filter(
                Condition::any()
                    .add(Column::Id.is_in(threads.iter().copied()))
                    .add(
                        present_in_versions(None, versions)
                            .add(Column::ThreadId.is_in(threads.iter().copied())),
                    ),
            )
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn by_number(
        &self,
        key: CommentRecordKey,
        number: i64,
    ) -> Result<Option<Model>, DbErr> {
        in_record(key)
            .filter(Column::Number.eq(number))
            .one(self.connection)
            .await
    }

    pub async fn by_id(&self, key: CommentRecordKey, id: Uuid) -> Result<Option<Model>, DbErr> {
        in_record(key)
            .filter(Column::Id.eq(id))
            .one(self.connection)
            .await
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn update(
        &self,
        key: CommentRecordKey,
        id: Uuid,
        row: ActiveModel,
    ) -> Result<Model, DbErr> {
        Entity::update_many()
            .set(row)
            .filter(scoped(key))
            .filter(Column::Id.eq(id))
            .exec_with_returning(self.connection)
            .await?
            .pop()
            .ok_or_else(|| DbErr::RecordNotFound("Comment".to_owned()))
    }

    pub async fn delete_record(&self, key: CommentRecordKey) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(scoped(key))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_outer(&self, tenant_id: Uuid, outer_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::OuterId.eq(outer_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn for_export_records(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        kind: &str,
        record_ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let query = in_space(tenant_id, space_id, kind)
            .filter(Column::State.is_in(["live", "text_removed"]))
            .order_by_asc(Column::RecordId)
            .order_by_asc(Column::Number);
        let mut rows = Vec::new();
        for chunk in record_ids.chunks(RESULT_BATCH) {
            rows.extend(
                query
                    .clone()
                    .filter(Column::RecordId.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn starter_numbers(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        kind: &str,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, i64>, DbErr> {
        let query = in_space(tenant_id, space_id, kind)
            .filter(Column::ThreadId.is_null())
            .select_only()
            .columns([Column::Id, Column::Number]);
        let mut numbers = HashMap::new();
        for chunk in ids.chunks(RESULT_BATCH) {
            numbers.extend(
                query
                    .clone()
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .into_tuple::<(Uuid, i64)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(numbers)
    }
}

fn in_space(tenant_id: Uuid, space_id: Uuid, kind: &str) -> Select<Entity> {
    Entity::find()
        .filter(Column::TenantId.eq(tenant_id))
        .filter(Column::SpaceId.eq(space_id))
        .filter(Column::RecordKind.eq(kind))
}

fn scoped(key: CommentRecordKey) -> Condition {
    Condition::all()
        .add(Expr::col((Entity, Column::TenantId)).eq(key.tenant_id))
        .add(Expr::col((Entity, Column::RecordKind)).eq(key.kind))
        .add(Expr::col((Entity, Column::RecordId)).eq(key.record_id))
}

fn in_record(key: CommentRecordKey) -> Select<Entity> {
    Entity::find().filter(scoped(key))
}

fn replies_to(alias: &Alias) -> Condition {
    Condition::all()
        .add(Expr::col((alias.clone(), Column::ThreadId)).equals((Entity, Column::Id)))
        .add(Expr::col((alias.clone(), Column::TenantId)).equals((Entity, Column::TenantId)))
        .add(Expr::col((alias.clone(), Column::RecordKind)).equals((Entity, Column::RecordKind)))
        .add(Expr::col((alias.clone(), Column::RecordId)).equals((Entity, Column::RecordId)))
}

fn present_in_versions(alias: Option<Alias>, versions: CommentVersions<'_>) -> Condition {
    let (state, version) = match alias {
        Some(alias) => (
            Expr::col((alias.clone(), Column::State)),
            Expr::col((alias.clone(), Column::VersionId)),
        ),
        None => (
            Expr::col((Entity, Column::State)),
            Expr::col((Entity, Column::VersionId)),
        ),
    };
    let allowed = match versions {
        CommentVersions::File(file) => version.in_subquery(
            super::agent_file_version::live_file_versions(file)
                .select_only()
                .column(file_version::Column::Id)
                .into_query(),
        ),
        CommentVersions::Listed(ids) => version.is_in(ids.iter().copied()),
        CommentVersions::Unversioned => version.is_null(),
    };
    Condition::all()
        .add(state.is_in(["live", "text_removed"]))
        .add(allowed)
}
