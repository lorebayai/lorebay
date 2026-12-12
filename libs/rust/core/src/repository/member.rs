use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    CaseStatement, Cond, Expr, ExprTrait, JoinType, LockType, Order, Query, SelectStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveIden, EntityTrait,
    FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::MembershipPage;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::member::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberRecord {
    pub username: String,
    pub role: String,
    pub agent_name: Option<String>,
    pub kind: String,
    pub agent_id: Option<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RosterAfter {
    pub username: String,
    pub kind: String,
    pub agent_name: String,
}

impl<C: ConnectionTrait> MemberRepository<'_, C> {
    pub async fn lock_space(&self, space_id: &str) -> Result<(), DbErr> {
        self.lock_spaces(&stored_id(space_id).into_iter().collect::<Vec<_>>())
            .await
    }

    pub async fn lock_spaces(&self, spaces: &[Uuid]) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // Space IDs then membership IDs give all departure writers the same lock order.
            Entity::find()
                .filter(Column::SpaceId.is_in(spaces.iter().copied()))
                .order_by_asc(Column::SpaceId)
                .order_by_asc(Column::Id)
                .lock_exclusive()
                .all(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn share_space(&self, space_id: &str) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            Entity::find()
                .filter(Column::SpaceId.eq(stored_id(space_id)))
                .order_by_asc(Column::Id)
                .lock(LockType::Share)
                .all(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn active_in_space(&self, tenant: &str, space_id: &str) -> Result<Vec<Model>, DbErr> {
        self.active_in_spaces(tenant, &stored_id(space_id).into_iter().collect::<Vec<_>>())
            .await
    }

    pub async fn active_in_spaces(
        &self,
        tenant: &str,
        spaces: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        use crate::entity::space_person;
        let active = space_person::Entity::find()
            .select_only()
            .column(space_person::Column::Id)
            .filter(space_person::Column::TenantId.eq(stored_id(tenant)))
            .filter(space_person::Column::RemovedAt.is_null())
            .into_query();
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AccountId.in_subquery(active))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .order_by_asc(Column::SpaceId)
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::AccountId)
            .all(self.connection)
            .await
    }

    pub async fn list(
        &self,
        tenant: &str,
        space_id: &str,
        after: Option<&RosterAfter>,
        limit: u64,
    ) -> Result<Vec<MemberRecord>, DbErr> {
        let mut query = Query::select();
        query
            .columns([
                Roster::Username,
                Roster::Role,
                Roster::AgentName,
                Roster::AgentId,
                Roster::Kind,
            ])
            .from_subquery(roster_query(tenant, space_id), Roster::Table);
        if let Some(position) = after {
            query.cond_where(
                Cond::any()
                    .add(Expr::col(Roster::Username).gt(&position.username))
                    .add(
                        Cond::all()
                            .add(Expr::col(Roster::Username).eq(&position.username))
                            .add(Expr::col(Roster::Kind).lt(&position.kind)),
                    )
                    .add(
                        Cond::all()
                            .add(Expr::col(Roster::Username).eq(&position.username))
                            .add(Expr::col(Roster::Kind).eq(&position.kind))
                            .add(Expr::col(Roster::AgentName).gt(&position.agent_name)),
                    ),
            );
        }
        query
            .order_by(Roster::Username, Order::Asc)
            .order_by(Roster::Kind, Order::Desc)
            .order_by(Roster::AgentName, Order::Asc)
            .limit(limit);
        MemberRecord::find_by_statement(self.connection.get_database_backend().build(&query))
            .all(self.connection)
            .await
    }

    pub async fn share_agent(&self, space: Uuid, agent: Uuid) -> Result<(), DbErr> {
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::AgentId.eq(agent));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Share);
        }
        query.one(self.connection).await?;
        Ok(())
    }

    pub async fn end_agents_with_cause(
        &self,
        ids: &[Uuid],
        input: &crate::AgentDepartureInput,
        actor: Option<String>,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::State, Expr::value("removed"))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(input.now)?))
            .col_expr(
                Column::RemovedCause,
                Expr::value(match input.cause.as_str() {
                    "sponsor_left" => "sponsor_left",
                    "sponsor_removed" => "sponsor_removed",
                    _ => "agent_removed",
                }),
            )
            .col_expr(Column::RemovedActorName, Expr::value(actor))
            .col_expr(Column::RemovedAt, Expr::value(stored_time(input.now)?))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::AgentId.is_not_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn end_agents(&self, ids: &[Uuid], now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::State, Expr::value("removed"))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::AgentId.is_not_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn rename_agent(
        &self,
        spaces: &[Uuid],
        agent: Uuid,
        name: &str,
        now: i64,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::AgentName, Expr::value(name))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AgentId.eq(agent))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn by_agent(&self, space: Uuid, agent: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::AgentId.eq(agent))
            .one(self.connection)
            .await
    }

    pub async fn agent_memberships(
        &self,
        agent: Uuid,
        spaces: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AgentId.eq(agent))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .order_by_asc(Column::SpaceId)
            .all(self.connection)
            .await
    }

    pub async fn agents_in_spaces(&self, spaces: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AgentId.is_not_null())
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .order_by_asc(Column::SpaceId)
            .all(self.connection)
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn promote_owners(
        &self,
        ids: &[Uuid],
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .col_expr(Column::Role, Expr::value("owner"))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert_many(&self, models: Vec<ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        Entity::insert_many(models)
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }

    pub async fn by_space_and_account(
        &self,
        space_id: &str,
        account_id: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .one(self.connection)
            .await
    }

    pub async fn by_spaces_and_account(
        &self,
        space_ids: &[Uuid],
        account_id: &str,
    ) -> Result<Vec<Model>, DbErr> {
        if space_ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.is_in(space_ids.iter().copied()))
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .all(self.connection)
            .await
    }

    pub async fn agent_membership_page(
        &self,
        request: MembershipPage<'_>,
        agent: &str,
    ) -> Result<Vec<Model>, DbErr> {
        let MembershipPage {
            tenant_id: tenant,
            person_id: sponsor,
            after,
            limit,
        } = request;
        let after = after
            .map(|at| {
                Ok::<_, DbErr>((
                    stored_time(at.joined_at)?,
                    stored_id(at.space_id).ok_or_else(|| DbErr::Type("Invalid space ID".into()))?,
                ))
            })
            .transpose()?;
        use crate::entity::space;
        let spaces = space::Entity::find()
            .select_only()
            .column(space::Column::Id)
            .filter(space::Column::TenantId.eq(stored_id(tenant)))
            .into_query();
        let sponsored = Entity::find()
            .select_only()
            .column(Column::SpaceId)
            .filter(Column::AccountId.eq(stored_id(sponsor)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .into_query();
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(stored_id(sponsor)))
            .filter(Column::AgentId.eq(stored_id(agent)))
            .filter(Column::State.eq("active"))
            .filter(Column::SpaceId.in_subquery(spaces))
            .filter(Column::SpaceId.in_subquery(sponsored));
        if let Some((at, id)) = after {
            query = query.filter(
                Cond::any().add(Column::CreatedAt.gt(at)).add(
                    Cond::all()
                        .add(Column::CreatedAt.eq(at))
                        .add(Column::SpaceId.gt(id)),
                ),
            );
        }
        query
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::SpaceId)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn memberships(
        &self,
        account_id: &str,
        after: Option<(DateTimeWithTimeZone, Uuid)>,
        limit: Option<u64>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"));
        if let Some((at, id)) = after {
            query = query.filter(
                Cond::any().add(Column::CreatedAt.gt(at)).add(
                    Cond::all()
                        .add(Column::CreatedAt.eq(at))
                        .add(Column::SpaceId.gt(id)),
                ),
            );
        }
        let query = query
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::SpaceId);
        let query = if let Some(limit) = limit {
            query.limit(limit)
        } else {
            query
        };
        query.all(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_by_accounts(&self, ids: &[String]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AgentId.is_null())
            .filter(Column::AccountId.is_in(ids.iter().filter_map(|id| stored_id(id))))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Roster {
    AgentId,
    AgentName,
    Kind,
    Role,
    Table,
    Username,
}

fn roster_query(tenant: &str, space_id: &str) -> SelectStatement {
    let mut query = Query::select();
    query
        .column((SpacePerson::Table, SpacePerson::Username))
        .expr_as(
            CaseStatement::new()
                .case(
                    Expr::col((SponsorMember::Table, Column::Role)).eq("viewer"),
                    Expr::val("viewer"),
                )
                .finally(Expr::col((Entity, Column::Role))),
            Roster::Role,
        )
        .expr_as(Expr::col((Entity, Column::AgentName)), Roster::AgentName)
        .expr_as(Expr::col((Entity, Column::AgentId)), Roster::AgentId)
        .expr_as(
            CaseStatement::new()
                .case(
                    Expr::col((Entity, Column::AgentId)).is_null(),
                    Expr::val("human"),
                )
                .finally(Expr::val("agent")),
            Roster::Kind,
        )
        .from(Entity)
        .join_as(
            JoinType::InnerJoin,
            Entity,
            SponsorMember::Table,
            Cond::all()
                .add(
                    Expr::col((SponsorMember::Table, Column::SpaceId))
                        .equals((Entity, Column::SpaceId)),
                )
                .add(
                    Expr::col((SponsorMember::Table, Column::AccountId))
                        .equals((Entity, Column::AccountId)),
                )
                .add(Expr::col((SponsorMember::Table, Column::AgentId)).is_null())
                .add(Expr::col((SponsorMember::Table, Column::State)).eq("active")),
        )
        .inner_join(
            SpacePerson::Table,
            Expr::col((Entity, Column::AccountId)).equals((SpacePerson::Table, SpacePerson::Id)),
        )
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(space_id)))
        .and_where(Expr::col((Entity, Column::State)).eq("active"))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::TenantId)).eq(stored_id(tenant)));
    query
}

#[derive(DeriveIden)]
enum SpacePerson {
    Id,
    RemovedAt,
    Table,
    TenantId,
    Username,
}

#[derive(DeriveIden)]
enum SponsorMember {
    Table,
}
