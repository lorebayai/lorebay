use std::collections::HashMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    CaseStatement, Cond, Expr, ExprTrait, Func, IntoColumnRef, JoinType, LockType, Order, Query,
    SelectStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, DeriveIden,
    EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::knowledge::{collated, keyword_condition};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::member::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::space;
use crate::{MembershipPage, MembershipPosition, SpaceRoleCounts, TaskKeyword};

#[derive(Clone, Debug, Default)]
pub(crate) struct SpaceMemberCounts {
    pub people: u64,
    pub agents: u64,
    pub by_role: SpaceRoleCounts,
}

#[derive(Debug, FromQueryResult)]
struct SpaceMemberCountRow {
    space_id: Uuid,
    role: String,
    kind: String,
    total: i64,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberRecord {
    pub username: String,
    pub name: String,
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RosterQuery<'a> {
    pub tenant: &'a str,
    pub space_id: &'a str,
    pub kind: Option<&'a str>,
    pub after: Option<&'a RosterAfter>,
    pub limit: u64,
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

    pub async fn list(&self, roster: RosterQuery<'_>) -> Result<Vec<MemberRecord>, DbErr> {
        let mut query = Query::select();
        query
            .columns([
                Roster::Username,
                Roster::Name,
                Roster::Role,
                Roster::AgentName,
                Roster::AgentId,
                Roster::Kind,
            ])
            .from_subquery(roster_query(roster.tenant, roster.space_id), Roster::Table);
        if let Some(kind) = roster.kind {
            query.and_where(Expr::col(Roster::Kind).eq(kind));
        }
        if let Some(position) = roster.after {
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
            .limit(roster.limit);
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
        cause: &str,
        actor: Option<String>,
        now: i64,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::State, Expr::value("removed"))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .col_expr(Column::RemovedCause, Expr::value(cause))
            .col_expr(Column::RemovedActorName, Expr::value(actor))
            .col_expr(Column::RemovedAt, Expr::value(stored_time(now)?))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::AgentId.is_not_null())
            .filter(Column::State.is_in(["active", "pending"]))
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

    pub async fn current_agents_in_spaces(
        &self,
        spaces: &[Uuid],
        agents: Option<&[Uuid]>,
        sponsor: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AgentId.is_not_null())
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::State.is_in(["active", "pending"]));
        if let Some(agents) = agents {
            query = query.filter(Column::AgentId.is_in(agents.iter().copied()));
        }
        if let Some(sponsor) = sponsor {
            query = query.filter(Column::AccountId.eq(sponsor));
        }
        query
            .order_by_asc(Column::SpaceId)
            .all(self.connection)
            .await
    }

    pub async fn active_for_agents(
        &self,
        spaces: &[Uuid],
        agents: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() || agents.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AgentId.is_in(agents.iter().copied()))
            .filter(Column::State.eq("active"))
            .order_by_asc(Column::SpaceId)
            .order_by_asc(Column::AgentId)
            .all(self.connection)
            .await
    }

    pub async fn active_sponsors_in_spaces(
        &self,
        spaces: &[Uuid],
        sponsors: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() || sponsors.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AccountId.is_in(sponsors.iter().copied()))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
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
        let query = Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(stored_id(request.tenant_id)))
            .filter(Column::AccountId.eq(stored_id(request.person_id)))
            .filter(Column::AgentId.eq(stored_id(agent)))
            .filter(Column::State.eq("active"))
            .filter(Column::SpaceId.in_subquery(readable_spaces_subquery(request.person_id, None)));
        finish_membership_page(
            self.connection,
            query,
            request.after,
            request.limit,
            request.q,
        )
        .await
    }

    pub async fn person_membership_page(
        &self,
        request: MembershipPage<'_>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(stored_id(request.tenant_id)))
            .filter(Column::AccountId.eq(stored_id(request.person_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"));
        finish_membership_page(
            self.connection,
            query,
            request.after,
            request.limit,
            request.q,
        )
        .await
    }

    pub async fn memberships(&self, account_id: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::SpaceId)
            .all(self.connection)
            .await
    }

    /// Counts active people (total and by role) and active sponsored agents per space.
    pub async fn space_member_counts(
        &self,
        tenant: &str,
        spaces: &[Uuid],
    ) -> Result<HashMap<Uuid, SpaceMemberCounts>, DbErr> {
        if spaces.is_empty() {
            return Ok(HashMap::new());
        }
        let mut query = active_roster_base(tenant);
        query
            .column((Entity, Column::SpaceId))
            .column((Entity, Column::Role))
            .expr_as(
                CaseStatement::new()
                    .case(
                        Expr::col((Entity, Column::AgentId)).is_null(),
                        Expr::val("human"),
                    )
                    .finally(Expr::val("agent")),
                Roster::Kind,
            )
            .expr_as(Expr::col((Entity, Column::Id)).count(), Roster::Total)
            .and_where(Expr::col((Entity, Column::SpaceId)).is_in(spaces.iter().copied()))
            .group_by_columns([(Entity, Column::SpaceId), (Entity, Column::Role)])
            .group_by_col(Roster::Kind);
        let rows = SpaceMemberCountRow::find_by_statement(
            self.connection.get_database_backend().build(&query),
        )
        .all(self.connection)
        .await?;
        let mut counts = HashMap::<Uuid, SpaceMemberCounts>::new();
        for row in rows {
            let total = row.total as u64;
            let entry = counts.entry(row.space_id).or_default();
            if row.kind == "human" {
                entry.people += total;
                match row.role.as_str() {
                    "owner" => entry.by_role.owner += total,
                    "admin" => entry.by_role.admin += total,
                    "contributor" => entry.by_role.contributor += total,
                    "viewer" => entry.by_role.viewer += total,
                    _ => {}
                }
            } else {
                entry.agents += total;
            }
        }
        Ok(counts)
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

    pub async fn latest_agent_space(
        &self,
        tenant: Uuid,
        sponsor: Uuid,
        agent: Uuid,
    ) -> Result<Option<space::Model>, DbErr> {
        let spaces = space::Entity::find()
            .select_only()
            .column(space::Column::Id)
            .filter(space::Column::TenantId.eq(tenant))
            .into_query();
        let row = Entity::find()
            .filter(Column::AccountId.eq(sponsor))
            .filter(Column::AgentId.eq(agent))
            .filter(Column::State.eq("active"))
            .filter(Column::SpaceId.in_subquery(spaces))
            .filter(Column::SpaceId.in_subquery(reader_active_spaces(sponsor)))
            .order_by(
                Func::coalesce([
                    Expr::col((Entity, Column::AdmittedAt)),
                    Expr::col((Entity, Column::CreatedAt)),
                ]),
                Order::Desc,
            )
            .order_by_desc(Column::SpaceId)
            .find_also_related(space::Entity)
            .limit(1)
            .one(self.connection)
            .await?;
        Ok(row.and_then(|(_, space)| space))
    }
}

pub(crate) fn reader_active_spaces(person: Uuid) -> SelectStatement {
    Query::select()
        .column(Column::SpaceId)
        .from(Entity)
        .and_where(Expr::col(Column::AccountId).eq(person))
        .and_where(Column::AgentId.is_null())
        .and_where(Column::State.eq("active"))
        .to_owned()
}

async fn finish_membership_page<C: ConnectionTrait>(
    connection: &C,
    mut query: sea_orm::Select<Entity>,
    after: Option<MembershipPosition<'_>>,
    limit: u64,
    q: Option<&TaskKeyword>,
) -> Result<Vec<Model>, DbErr> {
    let backend = connection.get_database_backend();
    if let Some(q) = q {
        let space_name = (space::Entity, space::Column::Name).into_column_ref();
        let mut condition = Condition::all();
        for word in q.as_str().split_whitespace() {
            condition = condition.add(keyword_condition(backend, word, [space_name.clone()]));
        }
        query = query.filter(condition);
    }
    let space_name = collated(backend, Expr::col((space::Entity, space::Column::Name)));
    if let Some(after) = after {
        let after_id =
            stored_id(after.space_id).ok_or_else(|| DbErr::Type("Invalid space ID".into()))?;
        query = query.filter(
            Cond::any()
                .add(space_name.clone().gt(after.space_name))
                .add(
                    Cond::all()
                        .add(space_name.clone().eq(after.space_name))
                        .add(space::Column::Id.gt(after_id)),
                ),
        );
    }
    query
        .order_by_asc(space_name)
        .order_by_asc(space::Column::Id)
        .limit(limit)
        .all(connection)
        .await
}

#[derive(DeriveIden)]
enum Roster {
    AgentId,
    AgentName,
    Kind,
    Name,
    Role,
    Table,
    Total,
    Username,
}

fn roster_query(tenant: &str, space_id: &str) -> SelectStatement {
    let mut query = active_roster_base(tenant);
    query
        .column((SpacePerson::Table, SpacePerson::Username))
        .column((SpacePerson::Table, SpacePerson::Name))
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
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(space_id)));
    query
}

fn active_roster_base(tenant: &str) -> SelectStatement {
    let mut query = Query::select();
    query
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
        .and_where(Expr::col((Entity, Column::State)).eq("active"))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::TenantId)).eq(stored_id(tenant)));
    query
}

#[derive(DeriveIden)]
enum SpacePerson {
    Id,
    Name,
    RemovedAt,
    Table,
    TenantId,
    Username,
}

#[derive(DeriveIden)]
enum SponsorMember {
    Table,
}

pub(crate) fn readable_spaces_subquery(person_id: &str, agent_id: Option<Uuid>) -> SelectStatement {
    let mut query = Entity::find()
        .select_only()
        .column(Column::SpaceId)
        .filter(Column::AccountId.eq(stored_id(person_id)))
        .filter(Column::State.eq("active"));
    query = if let Some(agent_id) = agent_id {
        query
            .filter(Column::AgentId.eq(agent_id))
            .filter(Column::SpaceId.in_subquery(readable_spaces_subquery(person_id, None)))
    } else {
        query.filter(Column::AgentId.is_null())
    };
    query.into_query()
}
