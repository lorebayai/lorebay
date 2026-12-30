use std::collections::BTreeSet;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, ExprTrait,
    FromQueryResult, JoinType, QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_id;
use crate::entity::space_knowledge::Column as EntryColumn;
use crate::entity::space_knowledge_version::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::space_person_request::Column as PersonRequestColumn;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeVersionRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeVersionRow {
    pub rule: bool,
    pub version: i64,
    pub takes_back: Option<i64>,
    pub restored_from: Option<i64>,
    pub kind: String,
    pub path: String,
    pub path_key: String,
    pub display_name: Option<String>,
    pub content: Option<String>,
    pub erased_by: Option<Uuid>,
    pub erased_at: Option<DateTimeWithTimeZone>,
    pub applied_by: Uuid,
    pub created_at: DateTimeWithTimeZone,
    pub person_request_id: Option<Uuid>,
    pub person_request_number: Option<i64>,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeVersionMark {
    pub knowledge_id: Uuid,
    pub version: i64,
    pub kind: String,
    pub takes_back: Option<i64>,
    pub restored_from: Option<i64>,
    pub applied_by: Uuid,
    pub created_at: DateTimeWithTimeZone,
    pub person_request_id: Option<Uuid>,
}

impl<C: ConnectionTrait> KnowledgeVersionRepository<'_, C> {
    pub async fn by_pairs(&self, pairs: &[(Uuid, i64)]) -> Result<Vec<Model>, DbErr> {
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        let mut condition = Condition::any();
        for (id, version) in pairs {
            let content = Query::select()
                .expr(Expr::col(Column::Version).max())
                .from(Entity)
                .and_where(Expr::col(Column::KnowledgeId).eq(*id))
                .and_where(Expr::col(Column::Kind).eq("content"))
                .and_where(Expr::col(Column::ErasedAt).is_null())
                .and_where(Expr::col(Column::Version).lte(*version))
                .to_owned();
            condition = condition.add(
                Condition::all().add(Column::KnowledgeId.eq(*id)).add(
                    Column::Version
                        .eq(*version)
                        .or(Column::Version.in_subquery(content)),
                ),
            );
        }
        Entity::find().filter(condition).all(self.connection).await
    }

    pub async fn by_pairs_with_predecessors(
        &self,
        pairs: &[(Uuid, i64)],
    ) -> Result<Vec<Model>, DbErr> {
        if pairs.is_empty() {
            return Ok(Vec::new());
        }
        let mut condition = Condition::any();
        for (id, version) in pairs {
            let previous = Query::select()
                .expr(Expr::col(Column::Version).max())
                .from(Entity)
                .and_where(Expr::col(Column::KnowledgeId).eq(*id))
                .and_where(Expr::col(Column::ErasedAt).is_null())
                .and_where(Expr::col(Column::Version).lt(*version))
                .to_owned();
            condition = condition.add(
                Condition::all().add(Column::KnowledgeId.eq(*id)).add(
                    Column::Version
                        .eq(*version)
                        .or(Column::Version.in_subquery(previous)),
                ),
            );
        }
        Entity::find().filter(condition).all(self.connection).await
    }

    pub async fn by_exact_pairs(
        &self,
        tenant_id: Uuid,
        pairs: &[(Uuid, i64)],
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in pairs.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(exact_versions(chunk))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn possible_link_bodies(
        &self,
        tenant_id: Uuid,
        pairs: &[(Uuid, i64)],
    ) -> Result<Vec<(Uuid, String)>, DbErr> {
        let mut rows = Vec::new();
        for chunk in pairs.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .columns([Column::KnowledgeId, Column::Content])
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(exact_versions(chunk))
                    // Markdown character references can supply the colon in a link's scheme.
                    .filter(
                        Condition::any()
                            .add(Column::Content.like("%:%"))
                            .add(Column::Content.like("%&%")),
                    )
                    .into_tuple::<(Uuid, String)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn last_content(&self, entry: &str) -> Result<Model, DbErr> {
        Entity::find()
            .filter(Column::KnowledgeId.eq(stored_id(entry)))
            .filter(Column::Kind.eq("content"))
            .filter(Column::ErasedAt.is_null())
            .order_by_desc(Column::Version)
            .one(self.connection)
            .await?
            .ok_or_else(|| DbErr::Type("Knowledge content version is missing".to_owned()))
    }

    pub async fn highest_number(&self, entry: Uuid) -> Result<Option<i64>, DbErr> {
        Entity::find()
            .select_only()
            .column_as(Expr::col(Column::Version).max(), "version")
            .filter(Column::KnowledgeId.eq(entry))
            .into_tuple::<Option<i64>>()
            .one(self.connection)
            .await
            .map(Option::flatten)
    }

    pub async fn before(&self, entry: Uuid, number: i64) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::KnowledgeId.eq(entry))
            .filter(Column::Version.lt(number))
            .filter(Column::ErasedAt.is_null())
            .order_by_desc(Column::Version)
            .one(self.connection)
            .await
    }

    pub async fn by_number(&self, entry: &str, version: i64) -> Result<Model, DbErr> {
        self.find_by_number(entry, version)
            .await?
            .ok_or_else(|| DbErr::Type("Knowledge version is missing".to_owned()))
    }

    pub(crate) async fn in_tenant_by_number(
        &self,
        tenant: Uuid,
        entry: Uuid,
        version: i64,
    ) -> Result<Model, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::KnowledgeId.eq(entry))
            .filter(Column::Version.eq(version))
            .one(self.connection)
            .await?
            .ok_or_else(|| DbErr::Type("Knowledge version is missing".to_owned()))
    }

    /// Maps each historical `path_key` left by a moved entry in `spaces` to the newest entry ID that left it.
    pub async fn left_paths_in_spaces(
        &self,
        tenant_id: Uuid,
        space_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String, Uuid)>, DbErr> {
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(space_ids).chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .column(EntryColumn::SpaceId)
                    .column(Column::PathKey)
                    .column(Column::KnowledgeId)
                    .join(JoinType::InnerJoin, Relation::SpaceKnowledge.def())
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(EntryColumn::SpaceId.is_in(chunk.iter().copied()))
                    .filter(Column::PathKey.is_not_null())
                    .order_by_desc(Column::CreatedAt)
                    .order_by_desc(Column::Id)
                    .into_tuple::<(Uuid, String, Uuid)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn find_by_number(&self, entry: &str, version: i64) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::KnowledgeId.eq(stored_id(entry)))
            .filter(Column::Version.eq(version))
            .one(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn identities(&self, entry: Uuid) -> Result<Vec<(Uuid, i64)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::Version])
            .filter(Column::KnowledgeId.eq(entry))
            .filter(Column::ErasedAt.is_null())
            .order_by_desc(Column::Version)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn list(
        &self,
        entry: &str,
        before: Option<i64>,
        limit: u64,
    ) -> Result<Vec<KnowledgeVersionRow>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .columns([
                Column::Version,
                Column::TakesBack,
                Column::RestoredFrom,
                Column::Kind,
                Column::Path,
                Column::PathKey,
                Column::DisplayName,
                Column::Content,
                Column::Rule,
                Column::AppliedBy,
                Column::CreatedAt,
                Column::PersonRequestId,
                Column::ErasedAt,
                Column::ErasedBy,
            ])
            .column_as(PersonRequestColumn::Number, "person_request_number")
            .join(JoinType::LeftJoin, Relation::SpacePersonRequest.def())
            .filter(Column::KnowledgeId.eq(stored_id(entry)));
        if let Some(before) = before {
            query = query.filter(Column::Version.lt(before));
        }
        query
            .order_by_desc(Column::Version)
            .limit(limit)
            .into_model()
            .all(self.connection)
            .await
    }

    pub async fn marks(
        &self,
        tenant_id: Uuid,
        entry_ids: &[Uuid],
    ) -> Result<Vec<KnowledgeVersionMark>, DbErr> {
        let unique: BTreeSet<Uuid> = entry_ids.iter().copied().collect();
        if unique.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<Uuid> = unique.into_iter().collect();
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .columns([
                        Column::KnowledgeId,
                        Column::Version,
                        Column::Kind,
                        Column::TakesBack,
                        Column::RestoredFrom,
                        Column::AppliedBy,
                        Column::CreatedAt,
                        Column::PersonRequestId,
                    ])
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(Column::KnowledgeId.is_in(chunk.iter().copied()))
                    .into_model::<KnowledgeVersionMark>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
}

fn exact_versions(pairs: &[(Uuid, i64)]) -> Condition {
    pairs
        .iter()
        .fold(Condition::any(), |condition, (id, version)| {
            condition.add(
                Condition::all()
                    .add(Column::KnowledgeId.eq(*id))
                    .add(Column::Version.eq(*version)),
            )
        })
}
