use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, JoinType, LockType, Order};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::reader_active_spaces;
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::stored::stored_id;
use crate::entity::space_goal::{ActiveModel, Column, Entity, Model};
use crate::entity::space_goal_terms as terms;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPageQuery<'a> {
    pub spaces: &'a [Uuid],
    pub states: &'a [&'a str],
    pub owner: Option<Uuid>,
    pub health: Option<&'a str>,
    pub standing: bool,
    pub deadline: bool,
    pub after: Option<(String, i64, Uuid)>,
    pub limit: u64,
}

impl<C: ConnectionTrait> GoalRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Id.eq(stored_id(id)))
            .one(self.connection)
            .await
    }

    pub async fn by_space_and_number(
        &self,
        space: Uuid,
        reference: &str,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) =
            ItemRef::parse(KeyKind::Goal, reference).condition(Column::Number, Column::Id)
        else {
            return Ok(None);
        };
        Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(condition)
            .one(self.connection)
            .await
    }

    pub async fn namespace_spaces(&self, tenant: Uuid, person: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::SpaceId)
            .distinct()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::OwnerPersonId.eq(person))
            .filter(Column::SpaceId.in_subquery(reader_active_spaces(person)))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn owned_in_spaces(
        &self,
        spaces: &[Uuid],
        people: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::OwnerPersonId.is_in(people.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn pass_owner(
        &self,
        ids: &[Uuid],
        (to, from): (Uuid, Uuid),
        cause: &str,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .col_expr(Column::OwnerPersonId, Expr::value(to))
            .col_expr(Column::PassedFromPersonId, Expr::value(from))
            .col_expr(Column::PassedCause, Expr::value(cause))
            .col_expr(Column::PassedAt, Expr::value(at))
            .col_expr(Column::UpdatedAt, Expr::value(at))
            .col_expr(Column::Revision, Expr::col(Column::Revision).add(1))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn page(&self, input: GoalPageQuery<'_>) -> Result<Vec<Model>, DbErr> {
        let sort = if input.deadline {
            Expr::col((terms::Entity, terms::Column::Deadline))
        } else {
            health_rank()
        };
        let number = Expr::col((Entity, Column::Number));
        let id = Expr::col((Entity, Column::Id));
        let mut query = page_query()
            .filter(Column::SpaceId.is_in(input.spaces.iter().copied()))
            .filter(Column::State.is_in(input.states.iter().copied()));
        if let Some(owner) = input.owner {
            query = query.filter(Column::OwnerPersonId.eq(owner));
        }
        if let Some(health) = input.health {
            query = query.filter(Column::Health.eq(health));
        }
        if input.standing {
            query = query.filter(Column::Kind.eq("standing"));
        }
        if let Some((value, after_number, after_id)) = input.after {
            let value = if input.deadline {
                Expr::val(value)
            } else {
                Expr::val(
                    value
                        .parse::<i32>()
                        .map_err(|e| DbErr::Custom(e.to_string()))?,
                )
            };
            query = query.filter(
                Condition::any()
                    .add(sort.clone().gt(value.clone()))
                    .add(
                        sort.clone()
                            .eq(value.clone())
                            .and(number.clone().gt(after_number)),
                    )
                    .add(
                        sort.clone()
                            .eq(value)
                            .and(number.eq(after_number))
                            .and(id.gt(after_id)),
                    ),
            );
        }
        query
            .order_by(sort, Order::Asc)
            .order_by_asc(Column::Number)
            .order_by_asc(Column::Id)
            .limit(input.limit)
            .all(self.connection)
            .await
    }
}

fn health_rank() -> Expr {
    let health = Expr::col((Entity, Column::Health));
    Expr::case(health.clone().eq("off_track"), 0)
        .case(health.clone().eq("blocked_goal"), 1)
        .case(health.clone().eq("at_risk"), 2)
        .case(health.clone().eq("update_missing"), 3)
        .case(health.eq("proposed"), 5)
        .finally(4)
        .into()
}

fn page_query() -> sea_orm::Select<Entity> {
    let mut query = Entity::find();
    QuerySelect::query(&mut query).join(
        JoinType::InnerJoin,
        terms::Entity,
        Expr::col((terms::Entity, terms::Column::GoalId))
            .eq(Expr::col((Entity, Column::Id)))
            .and(
                Expr::col((terms::Entity, terms::Column::Version))
                    .eq(Expr::col((Entity, Column::TermsVersion))),
            ),
    );
    query
}
