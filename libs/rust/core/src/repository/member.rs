use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Cond, Expr, ExprTrait, LockType, Order, Query, SelectStatement, UnionType,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveIden, EntityTrait,
    FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_id;
use crate::entity::member::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberRecord {
    pub username: String,
    pub role: String,
    pub agent_name: Option<String>,
    pub kind: String,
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
            .all(self.connection)
            .await
    }

    pub async fn memberships(
        &self,
        account_id: &str,
        after: Option<(DateTimeWithTimeZone, Uuid)>,
        limit: Option<u64>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(Column::AccountId.eq(stored_id(account_id)));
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
            .filter(Column::AccountId.is_in(ids.iter().filter_map(|id| stored_id(id))))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Roster {
    AgentName,
    Kind,
    Role,
    Table,
    Username,
}

fn roster_query(tenant: &str, space_id: &str) -> SelectStatement {
    let mut people = Query::select();
    people
        .column((SpacePerson::Table, SpacePerson::Username))
        .column((Entity, Column::Role))
        .expr_as(Expr::val(Option::<String>::None), Roster::AgentName)
        .expr_as(Expr::val("human"), Roster::Kind)
        .from(Entity)
        .inner_join(
            SpacePerson::Table,
            Expr::col((Entity, Column::AccountId)).equals((SpacePerson::Table, SpacePerson::Id)),
        )
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(space_id)))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::TenantId)).eq(stored_id(tenant)));
    let mut agents = Query::select();
    agents
        .column((SpacePerson::Table, SpacePerson::Username))
        .column((Entity, Column::Role))
        .expr_as(
            Expr::col((AgentSignIn::Table, AgentSignIn::Name)),
            Roster::AgentName,
        )
        .expr_as(Expr::val("agent"), Roster::Kind)
        .from(Entity)
        .inner_join(
            SpacePerson::Table,
            Expr::col((Entity, Column::AccountId)).equals((SpacePerson::Table, SpacePerson::Id)),
        )
        .inner_join(
            AccountPerson::Table,
            Expr::col((AccountPerson::Table, AccountPerson::PersonId))
                .equals((SpacePerson::Table, SpacePerson::Id))
                .and(
                    Expr::col((AccountPerson::Table, AccountPerson::TenantId))
                        .equals((SpacePerson::Table, SpacePerson::TenantId)),
                ),
        )
        .inner_join(
            AgentSignIn::Table,
            Expr::col((AccountPerson::Table, AccountPerson::AccountId))
                .equals((AgentSignIn::Table, AgentSignIn::AccountId)),
        )
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(space_id)))
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null())
        .and_where(Expr::col((SpacePerson::Table, SpacePerson::TenantId)).eq(stored_id(tenant)));
    people.union(UnionType::All, agents).to_owned()
}

#[derive(DeriveIden)]
enum SpacePerson {
    Id,
    RemovedAt,
    Table,
    TenantId,
    Username,
}

// agent_sign_in belongs to the sign-in schema; naming it here keeps Core off lorebay-auth.
#[derive(DeriveIden)]
enum AgentSignIn {
    AccountId,
    Name,
    Table,
}

#[derive(DeriveIden)]
enum AccountPerson {
    AccountId,
    PersonId,
    Table,
    TenantId,
}
