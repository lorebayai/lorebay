use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_messages::Catalogs;
use lorebay_storage::{ScopeKind, non_removal_tombstones, scope_has_tombstone};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Cond, Expr, ExprTrait, IntoColumnRef, JoinType, LockType, Query, SelectStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, FromQueryResult,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SearchNameRepository;
use super::knowledge::{collated, folded_words_condition};
use super::member::reader_active_spaces;
use super::tenant::live_tenant_ids;
use crate::domain::stored::stored_id;
use crate::entity::space::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::{member, space_hold, space_person, space_slug, space_tenant};
use crate::{MembershipPosition, SpaceIdentity, SpaceRole, SpaceVisibility, TaskKeyword};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutsideSpaces<'a> {
    pub tenant: &'a str,
    pub person: Uuid,
    pub reach: bool,
    pub open: bool,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OutsideSpaceRow {
    pub id: Uuid,
    pub name: String,
    pub name_folded: String,
    pub slug: String,
    pub visibility: String,
    pub about: Option<String>,
    pub joinable: bool,
}

pub(super) fn active_space_ids() -> SelectStatement {
    Query::select()
        .column((Entity, Column::Id))
        .from(Entity)
        .inner_join(
            space_tenant::Entity,
            Expr::col((Entity, Column::TenantId))
                .equals((space_tenant::Entity, space_tenant::Column::Id)),
        )
        .and_where(Column::State.eq("active"))
        .and_where(space_tenant::Column::DeletedAt.is_null())
        .to_owned()
}

fn private_spaces_in(tenant: Uuid) -> Select<Entity> {
    Entity::find()
        .filter(addressable_space((Entity, Column::Id)))
        .filter(Column::TenantId.eq(tenant))
        .filter(Column::Visibility.eq(SpaceVisibility::Private.as_str()))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SpaceRepository<'_, C> {
    pub async fn count_private(&self, tenant: Uuid) -> Result<u64, DbErr> {
        private_spaces_in(tenant).count(self.connection).await
    }

    pub async fn private_ids_in(&self, tenant: Uuid) -> Result<Vec<Uuid>, DbErr> {
        private_spaces_in(tenant)
            .select_only()
            .column(Column::Id)
            .order_by_asc(Column::Id)
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn first_id_in(&self, tenant: Uuid) -> Result<Option<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .order_by_asc(Column::Id)
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await
    }

    /// The active space of this name where the person is an Owner and their agent a member.
    pub async fn owned_with_agent(
        &self,
        tenant: Uuid,
        (person, agent): (Uuid, Uuid),
        name: &str,
    ) -> Result<Option<Uuid>, DbErr> {
        let memberships = Query::select()
            .column(member::Column::SpaceId)
            .from(member::Entity)
            .and_where(member::Column::TenantId.eq(tenant))
            .and_where(member::Column::AccountId.eq(person))
            .and_where(member::Column::State.eq("active"))
            .to_owned();
        let owned = memberships
            .clone()
            .and_where(member::Column::AgentId.is_null())
            .and_where(member::Column::Role.eq(SpaceRole::Owner.as_str()))
            .to_owned();
        let joined = memberships
            .to_owned()
            .and_where(member::Column::AgentId.eq(agent))
            .to_owned();
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.in_subquery(owned))
            .filter(Column::Id.in_subquery(joined))
            .filter(Column::State.eq("active"))
            .filter(Column::Name.eq(name))
            .order_by_asc(Column::Id)
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await
    }

    pub async fn by_join_code(&self, tenant: Uuid, code: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::JoinCode.eq(code))
            .one(self.connection)
            .await
    }

    pub async fn in_tenant(&self, tenant: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .all(self.connection)
            .await
    }

    /// Open spaces the person could join, which they can find before they are in them.
    pub async fn joinable_ids(&self, tenant: &str, person: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::State.eq("active"))
            .filter(joinable_outside(person))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn joinable_by_id(
        &self,
        tenant: Uuid,
        space: Uuid,
        person: Uuid,
    ) -> Result<bool, DbErr> {
        Ok(Entity::find_by_id(space)
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::State.eq("active"))
            .filter(addressable_space((Entity, Column::Id)))
            .filter(joinable_outside(person))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?
            .is_some())
    }

    /// The tenant's Open spaces, by name, then ID.
    pub async fn open_ids_in_tenant(&self, tenant: Uuid) -> Result<Vec<Uuid>, DbErr> {
        let backend = self.connection.get_database_backend();
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Visibility.eq(SpaceVisibility::Open.as_str()))
            .order_by_asc(collated(backend, Expr::col((Entity, Column::NameFolded))))
            .order_by_asc(Column::Id)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn active_open_ids_in_tenant(
        &self,
        tenant: Uuid,
        ids: impl IntoIterator<Item = Uuid>,
    ) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::Id.is_in(ids))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::State.eq("active"))
            .filter(Column::Visibility.eq(SpaceVisibility::Open.as_str()))
            .filter(addressable_space((Entity, Column::Id)))
            .filter(scope_has_tombstone(ScopeKind::Tenant, Expr::val(tenant)).not())
            .filter(Expr::exists(
                live_tenant_ids()
                    .and_where(space_tenant::Column::Id.eq(tenant))
                    .to_owned(),
            ))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn outside_page(
        &self,
        outside: OutsideSpaces<'_>,
        after: Option<MembershipPosition<'_>>,
        limit: u64,
        filters: (Option<&TaskKeyword>, Option<SpaceVisibility>),
    ) -> Result<Vec<OutsideSpaceRow>, DbErr> {
        let joinable = if outside.open {
            joinable_outside(outside.person)
        } else {
            Expr::val(false)
        };
        let query = outside_spaces(outside)
            .select_only()
            .columns([Column::Id, Column::Name, Column::NameFolded])
            .columns([Column::Visibility, Column::About])
            .column(space_slug::Column::Slug)
            .expr_as(joinable, "joinable");
        space_page_query(
            self.connection.get_database_backend(),
            query,
            after,
            limit,
            filters,
        )?
        .into_model::<OutsideSpaceRow>()
        .all(self.connection)
        .await
    }

    pub async fn live_by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .filter(addressable_space((Entity, Column::Id)))
            .one(self.connection)
            .await
    }

    pub async fn by_id_including_deleted(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn live_by_ids(&self, ids: Vec<String>) -> Result<Vec<Model>, DbErr> {
        let ids = ids
            .into_iter()
            .filter_map(|id| stored_id(&id))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(addressable_space((Entity, Column::Id)))
            .filter(Column::Id.is_in(ids))
            .all(self.connection)
            .await
    }

    pub async fn live_by_ids_in_tenant(
        &self,
        tenant: Uuid,
        ids: Vec<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let live_tenant = live_tenant_ids()
            .and_where(space_tenant::Column::Id.eq(tenant))
            .to_owned();
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids))
            .filter(Expr::exists(live_tenant))
            .filter(scope_has_tombstone(ScopeKind::Tenant, Expr::val(tenant)).not())
            .filter(addressable_space((Entity, Column::Id)))
            .all(self.connection)
            .await
    }

    pub async fn names_in(&self, tenant: &str, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::Name])
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub(crate) async fn current_addresses_in(
        &self,
        tenant: &str,
        ids: BTreeSet<Uuid>,
    ) -> Result<Vec<(Uuid, String, String)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        current_identity_query()
            .filter(Column::TenantId.eq(stored_id(tenant)))
            .filter(Column::Id.is_in(ids))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn identity(
        &self,
        id: &str,
        catalogs: &Catalogs,
    ) -> Result<Option<SpaceIdentity>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        Ok(self
            .read_identities(None, &[id], None, catalogs)
            .await?
            .0
            .remove(&id))
    }

    pub async fn identities(
        &self,
        tenant: &str,
        ids: &[Uuid],
        catalogs: &Catalogs,
    ) -> Result<HashMap<Uuid, SpaceIdentity>, DbErr> {
        Ok(self.identities_with_private(tenant, ids, catalogs).await?.0)
    }

    /// The identities, and which of those spaces are Private.
    pub async fn identities_with_private(
        &self,
        tenant: &str,
        ids: &[Uuid],
        catalogs: &Catalogs,
    ) -> Result<(HashMap<Uuid, SpaceIdentity>, HashSet<Uuid>), DbErr> {
        let Some(tenant) = stored_id(tenant) else {
            return Ok((HashMap::new(), HashSet::new()));
        };
        self.read_identities(Some(tenant), ids, None, catalogs)
            .await
    }

    /// Current identities of `ids` where `(tenant, sponsor, agent)` still holds an active membership.
    pub async fn identities_for_active_agent(
        &self,
        tenant: &str,
        ids: &[Uuid],
        active_agent: (Uuid, Uuid),
        catalogs: &Catalogs,
    ) -> Result<(HashMap<Uuid, SpaceIdentity>, HashSet<Uuid>), DbErr> {
        let Some(tenant) = stored_id(tenant) else {
            return Ok((HashMap::new(), HashSet::new()));
        };
        self.read_identities(Some(tenant), ids, Some(active_agent), catalogs)
            .await
    }

    async fn read_identities(
        &self,
        tenant: Option<Uuid>,
        ids: &[Uuid],
        active_agent: Option<(Uuid, Uuid)>,
        catalogs: &Catalogs,
    ) -> Result<(HashMap<Uuid, SpaceIdentity>, HashSet<Uuid>), DbErr> {
        if ids.is_empty() {
            return Ok((HashMap::new(), HashSet::new()));
        }
        let mut query = current_identity_query()
            .columns([Column::State, Column::ArchivedAt, Column::TenantId])
            .column(Column::Visibility)
            .column(space_person::Column::Name)
            .join(JoinType::LeftJoin, Relation::SpacePerson.def())
            .filter(Column::Id.is_in(ids.iter().copied()));
        if let Some(tenant) = tenant {
            query = query.filter(Column::TenantId.eq(tenant));
        }
        if let (Some(tenant), Some((sponsor, agent))) = (tenant, active_agent) {
            query = query
                .filter(Column::Id.in_subquery(super::agent_active_spaces(tenant, sponsor, agent)));
        }
        let rows = query
            .into_tuple::<(
                Uuid,
                String,
                String,
                String,
                Option<DateTimeWithTimeZone>,
                Uuid,
                Option<String>,
                Option<String>,
            )>()
            .all(self.connection)
            .await?;
        let mut holds = super::space_hold::active_space_holds(
            self.connection,
            rows.iter()
                .map(|(id, _, _, _, _, tenant, ..)| (*tenant, *id)),
        )
        .await?;
        let private = private_ids(rows.iter().map(|row| (row.0, row.6.as_deref())));
        let identities = rows
            .into_iter()
            .map(|(id, name, slug, state, archived_at, _, _, archived_by)| {
                (
                    id,
                    SpaceIdentity {
                        id: id.to_string(),
                        name,
                        slug,
                        state,
                        archived_at: archived_at.map(|at| ApiTime(at.with_timezone(&Utc))),
                        archived_by,
                        hold: holds
                            .remove(&id)
                            .map(|row| crate::SpaceHold::from_row(row, catalogs)),
                    },
                )
            })
            .collect();
        Ok((identities, private))
    }

    pub async fn lock_by_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        let Some(id) = stored_id(id) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn lock_by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn take_number(&self, id: &str, counter: Column) -> Result<i64, DbErr> {
        self.take_numbers(id, counter, 1).await
    }

    /// Reserves `count` consecutive numbers and returns the first.
    pub async fn take_numbers(&self, id: &str, counter: Column, count: i64) -> Result<i64, DbErr> {
        let row = self
            .connection
            .query_one(
                Query::update()
                    .table(Entity)
                    .value(counter, Expr::col(counter).add(count))
                    .and_where(Column::Id.eq(stored_id(id)))
                    .and_where(counter.lte(i64::MAX - count))
                    .returning_col(counter),
            )
            .await?
            .ok_or_else(|| DbErr::Type("Space counter exhausted or missing".into()))?;
        let next: i64 = row.try_get_by_index(0)?;
        next.checked_sub(count)
            .ok_or_else(|| DbErr::Type("Invalid space counter".into()))
    }

    pub async fn key_share_by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::KeyShare);
        }
        query.one(self.connection).await
    }

    pub async fn share_by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Share);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        let row = model.insert(self.connection).await?;
        SearchNameRepository(self.connection).insert(&row).await?;
        Ok(row)
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        let row = model.update(self.connection).await?;
        SearchNameRepository(self.connection).rename(&row).await?;
        Ok(row)
    }
}

/// The IDs of the spaces the directory shows a person who isn't their member.
pub(crate) fn outside_space_ids(outside: OutsideSpaces<'_>) -> SelectStatement {
    outside_spaces(outside)
        .select_only()
        .column(Column::Id)
        .into_query()
}

/// Active spaces a person sees from outside: the ones they may join, and every one with Reach.
fn outside_spaces(outside: OutsideSpaces<'_>) -> Select<Entity> {
    let visible = if outside.open {
        joinable_outside(outside.person).or(Expr::val(outside.reach))
    } else {
        Expr::val(outside.reach)
    };
    Entity::find()
        .join(JoinType::InnerJoin, Relation::SpaceSlug.def())
        .filter(addressable_space((Entity, Column::Id)))
        .filter(Column::TenantId.eq(stored_id(outside.tenant)))
        .filter(Column::State.eq("active"))
        .filter(space_slug::Column::RetainedAt.is_null())
        .filter(visible)
        .filter(Column::Id.not_in_subquery(reader_active_spaces(outside.person)))
}

pub(crate) fn current_identity_query() -> Select<Entity> {
    Entity::find()
        .select_only()
        .columns([Column::Id, Column::Name])
        .column(space_slug::Column::Slug)
        .join(JoinType::InnerJoin, Relation::SpaceSlug.def())
        .filter(space_slug::Column::RetainedAt.is_null())
}

pub(super) fn space_page_query<E: EntityTrait>(
    backend: DbBackend,
    mut query: Select<E>,
    after: Option<MembershipPosition<'_>>,
    limit: u64,
    (q, visibility): (Option<&TaskKeyword>, Option<SpaceVisibility>),
) -> Result<Select<E>, DbErr> {
    if let Some(q) = q {
        let column = (Entity, Column::NameFolded);
        query = query.filter(folded_words_condition(backend, q.as_str(), column));
    }
    if let Some(visibility) = visibility {
        query = query.filter(Column::Visibility.eq(visibility.as_str()));
    }
    let name = collated(backend, Expr::col((Entity, Column::NameFolded)));
    if let Some(after) = after {
        let id = stored_id(after.space_id).ok_or_else(|| DbErr::Type("Invalid space ID".into()))?;
        query = query.filter(
            Cond::any().add(name.clone().gt(after.space_name)).add(
                Cond::all()
                    .add(name.clone().eq(after.space_name))
                    .add(Column::Id.gt(id)),
            ),
        );
    }
    Ok(query
        .order_by_asc(name)
        .order_by_asc(Column::Id)
        .limit(limit))
}

pub(crate) fn addressable_space(id: impl IntoColumnRef) -> Expr {
    Expr::not_exists(non_removal_tombstones(ScopeKind::Space, Expr::col(id)))
}

fn joinable_outside(person: Uuid) -> Expr {
    let removed = Query::select()
        .column(member::Column::Id)
        .from(member::Entity)
        .and_where(member::Column::AccountId.eq(person))
        .and_where(member::Column::AgentId.is_null())
        .and_where(member::Column::RemovedCause.eq("lead_removed"))
        .and_where(
            Expr::col((member::Entity, member::Column::SpaceId)).equals((Entity, Column::Id)),
        )
        .to_owned();
    let held = Query::select()
        .column(space_hold::Column::Id)
        .from(space_hold::Entity)
        .and_where(space_hold::Column::EndedAt.is_null())
        .and_where(
            Expr::col((space_hold::Entity, space_hold::Column::TenantId))
                .equals((Entity, Column::TenantId)),
        )
        .and_where(
            space_hold::Column::SpaceId.is_null().or(Expr::col((
                space_hold::Entity,
                space_hold::Column::SpaceId,
            ))
            .equals((Entity, Column::Id))),
        )
        .to_owned();
    Column::Visibility
        .eq(SpaceVisibility::Open.as_str())
        .and(Expr::not_exists(removed))
        .and(Expr::not_exists(held))
}

fn private_ids<'a>(spaces: impl Iterator<Item = (Uuid, Option<&'a str>)>) -> HashSet<Uuid> {
    spaces
        .filter(|(_, visibility)| *visibility == Some(SpaceVisibility::Private.as_str()))
        .map(|(id, _)| id)
        .collect()
}
