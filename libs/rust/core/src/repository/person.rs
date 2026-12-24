use std::collections::{BTreeSet, HashSet};

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    CaseStatement, Condition, Expr, ExprTrait, Func, JoinType, LikeExpr, LockType, OnConflict,
    Order, Query, SelectStatement, SimpleExpr,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveIden, EntityTrait,
    FromQueryResult, QueryFilter, QueryOrder, QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::person_name_search_key;
use crate::domain::stored::stored_id;
use crate::entity::space_person::{ActiveModel, Column, Entity, Model};
use crate::{OrgRole, PeopleSort};

use super::knowledge::collated;

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonListRow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub username: String,
    pub name: String,
    pub created_at: DateTimeWithTimeZone,
    pub removed_at: Option<DateTimeWithTimeZone>,
    pub left: bool,
    pub takes_ownerless: Option<String>,
    pub reach: bool,
    pub space_role_cap: Option<String>,
    pub space_role_cap_set_by: Option<String>,
    pub role: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum PeopleAfter {
    Name { name: String, id: Uuid },
    Role { rank: i32, name: String, id: Uuid },
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PeopleQuery<'a> {
    pub tenant: &'a str,
    pub former: bool,
    pub find: Option<&'a str>,
    pub role: Option<OrgRole>,
    pub person_ids: Option<&'a BTreeSet<Uuid>>,
    pub sort: PeopleSort,
    pub after: Option<PeopleAfter>,
    pub limit: u64,
    pub role_source: Option<SelectStatement>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonQueryPage {
    pub items: Vec<PersonListRow>,
    pub total: u64,
}

#[derive(DeriveIden)]
enum Roles {
    PersonId,
    Role,
    Table,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonRepository<'_, C> {
    pub async fn all(&self, tenant: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .order_by_asc(Column::Username)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn ownerless_candidates(&self, tenant: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::RemovedAt.is_null())
            .filter(Column::TakesOwnerless.is_in(["first", "fallback"]))
            .order_by_asc(Column::Username)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn active_names(&self, tenant: &str) -> Result<Vec<(String, String)>, DbErr> {
        Entity::find()
            .select_only()
            .columns([Column::Name, Column::Username])
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::RemovedAt.is_null())
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .one(self.connection)
            .await
    }

    pub async fn identity_matches(&self, id: &str, username: Option<&str>) -> Result<bool, DbErr> {
        let query = Entity::find()
            .filter(Column::Id.eq(stored_id(id)))
            .filter(Column::RemovedAt.is_null());
        let query = if let Some(username) = username {
            query.filter(Column::Username.eq(username))
        } else {
            query
        };
        Ok(query.one(self.connection).await?.is_some())
    }

    pub async fn active_by_username(
        &self,
        tenant: &str,
        username: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Username.eq(username))
            .filter(Column::RemovedAt.is_null())
            .one(self.connection)
            .await
    }

    pub async fn active_by_usernames(
        &self,
        tenant: &str,
        usernames: &[String],
    ) -> Result<Vec<Model>, DbErr> {
        let mut names = usernames.to_vec();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let mut people = Vec::new();
        for batch in names.chunks(500) {
            people.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(stored_id(tenant)))
                    .filter(Column::Username.is_in(batch.iter().cloned()))
                    .filter(Column::RemovedAt.is_null())
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(people)
    }

    pub async fn by_username(&self, tenant: &str, username: &str) -> Result<Option<Model>, DbErr> {
        let mut people = Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Username.eq(username))
            .order_by_desc(Column::RemovedAt.is_null())
            .limit(2)
            .all(self.connection)
            .await?;
        let unique = people.len() == 1
            || people
                .first()
                .is_some_and(|person| person.removed_at.is_none());
        Ok(unique.then(|| people.remove(0)))
    }

    pub async fn by_ids(&self, tenant: &str, ids: &[String]) -> Result<Vec<Model>, DbErr> {
        let parsed: HashSet<Uuid> = ids.iter().filter_map(|id| stored_id(id)).collect();
        let parsed: Vec<_> = parsed.into_iter().collect();
        let mut people = Vec::new();
        for batch in parsed.chunks(500) {
            people.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(stored_id(tenant)))
                    .filter(Column::Id.is_in(batch.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(people)
    }

    pub async fn query_page(&self, request: PeopleQuery<'_>) -> Result<PersonQueryPage, DbErr> {
        if (request.role_source.is_none() && request.role.is_some())
            || request.person_ids.is_some_and(BTreeSet::is_empty)
            || request.find.is_some_and(|find| find.contains('\0'))
        {
            return Ok(PersonQueryPage::builder()
                .items(Vec::new())
                .total(0_u64)
                .build());
        }
        let backend = self.connection.get_database_backend();
        let base = base_people_query(backend, &request);
        let mut count_query = base.clone();
        count_query.expr(Func::count(Expr::col((Entity, Column::Id))));
        let count: i64 = self
            .connection
            .query_one(&count_query)
            .await?
            .ok_or_else(|| DbErr::Custom("people list requires a count".into()))?
            .try_get_by_index(0)?;
        let total = u64::try_from(count).map_err(|error| DbErr::Custom(error.to_string()))?;
        let page_query = build_page_query(base, backend, request);
        let items = self
            .connection
            .query_all(&page_query)
            .await?
            .iter()
            .map(|row| PersonListRow::from_query_result(row, ""))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PersonQueryPage::builder().items(items).total(total).build())
    }

    pub async fn share_ids(&self, tenant: &str, ids: &[String]) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(
                Column::Id.is_in(
                    ids.iter()
                        .filter_map(|id| stored_id(id))
                        .collect::<BTreeSet<_>>(),
                ),
            )
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // SHARE conflicts with removal's NO KEY UPDATE, unlike KEY SHARE.
            query = query.lock(LockType::Share);
        }
        query.all(self.connection).await
    }

    pub async fn lock_by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(stored_id(tenant)));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn lock_active_by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        self.lock_active(Entity::find_by_id(id).filter(Column::TenantId.eq(stored_id(tenant))))
            .await
    }

    pub async fn lock_active_by_username(
        &self,
        tenant: &str,
        username: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.lock_active(
            Entity::find()
                .filter(Column::TenantId.eq(stored_id(tenant)))
                .filter(Column::Username.eq(username)),
        )
        .await
    }

    async fn lock_active(&self, query: Select<Entity>) -> Result<Option<Model>, DbErr> {
        let mut query = query.filter(Column::RemovedAt.is_null());
        if self.connection.get_database_backend() == DbBackend::Postgres {
            // `FOR NO KEY UPDATE` serializes with removal without blocking foreign-key checks.
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<u64, DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await
    }

    pub async fn share_by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Share);
        }
        query.one(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}

fn base_people_query(backend: DbBackend, request: &PeopleQuery<'_>) -> SelectStatement {
    let mut query = Query::select();
    query.from(Entity);
    if let Some(role_source) = &request.role_source {
        query.join_subquery(
            JoinType::LeftJoin,
            role_source.clone(),
            Roles::Table,
            Expr::col((Entity, Column::Id)).eq(Expr::col((Roles::Table, Roles::PersonId))),
        );
    }
    let mut condition =
        Condition::all().add(Expr::col((Entity, Column::TenantId)).eq(stored_id(request.tenant)));
    if !request.former {
        condition = condition.add(Expr::col((Entity, Column::RemovedAt)).is_null());
    }
    if let Some(find) = request.find {
        let escaped = person_name_search_key(find)
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = LikeExpr::new(format!("%{escaped}%")).escape('\\');
        condition =
            condition.add(collated(backend, Expr::col((Entity, Column::NameFolded))).like(pattern));
    }
    if let Some(role) = request.role {
        condition = condition.add(Expr::col((Roles::Table, Roles::Role)).eq(role.as_str()));
    }
    if let Some(person_ids) = request.person_ids {
        condition =
            condition.add(Expr::col((Entity, Column::Id)).is_in(person_ids.iter().copied()));
    }
    query.cond_where(condition);
    query
}

fn build_page_query(
    mut query: SelectStatement,
    backend: DbBackend,
    request: PeopleQuery<'_>,
) -> SelectStatement {
    query
        .column((Entity, Column::Id))
        .column((Entity, Column::TenantId))
        .column((Entity, Column::Username))
        .column((Entity, Column::Name))
        .column((Entity, Column::CreatedAt))
        .column((Entity, Column::RemovedAt))
        .column((Entity, Column::Left))
        .column((Entity, Column::TakesOwnerless))
        .column((Entity, Column::Reach))
        .column((Entity, Column::SpaceRoleCap))
        .column((Entity, Column::SpaceRoleCapSetBy));
    let has_roles = request.role_source.is_some();
    if has_roles {
        query.column((Roles::Table, Roles::Role));
    } else {
        query.expr_as(Expr::val(None::<String>), Roles::Role);
    }
    if let Some(after) = request.after {
        query.cond_where(after_condition(backend, after, has_roles));
    }
    let name_expr = collated(backend, Expr::col((Entity, Column::Name)));
    if request.sort == PeopleSort::Role {
        query.order_by_expr(role_rank_expr(has_roles), Order::Asc);
    }
    query
        .order_by_expr(name_expr, Order::Asc)
        .order_by((Entity, Column::Id), Order::Asc)
        .limit(request.limit);
    query
}

fn role_rank_expr(has_roles: bool) -> SimpleExpr {
    if !has_roles {
        return Expr::val(2);
    }
    CaseStatement::new()
        .case(Expr::col((Roles::Table, Roles::Role)).eq("admin"), 0)
        .case(Expr::col((Roles::Table, Roles::Role)).eq("member"), 1)
        .finally(2)
        .into()
}

fn after_condition(backend: DbBackend, after: PeopleAfter, has_roles: bool) -> Condition {
    let name_expr = collated(backend, Expr::col((Entity, Column::Name)));
    let id_expr = Expr::col((Entity, Column::Id));
    match after {
        PeopleAfter::Name { name, id } => name_after_condition(name_expr, id_expr, name, id),
        PeopleAfter::Role { rank, name, id } => {
            let rank_expr = role_rank_expr(has_roles);
            let name_after = name_after_condition(name_expr, id_expr, name, id);
            Condition::any()
                .add(rank_expr.clone().gt(rank))
                .add(Condition::all().add(rank_expr.eq(rank)).add(name_after))
        }
    }
}

fn name_after_condition(name_expr: Expr, id_expr: Expr, name: String, id: Uuid) -> Condition {
    Condition::any()
        .add(name_expr.clone().gt(name.as_str()))
        .add(Condition::all().add(name_expr.eq(name)).add(id_expr.gt(id)))
}
