use std::collections::{BTreeMap, BTreeSet, HashMap};

use lorebay_storage::{ScopeKind, scope_has_tombstone};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Alias, CaseStatement, Cond, Expr, ExprTrait, Func, IntoIden, JoinType, LockType, NullOrdering,
    Order, Query, SelectStatement, WindowStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, DeriveIden,
    EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationTrait,
    Select,
};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::DepartureSpaces;
use super::knowledge::{collated, folded_words_condition};
use super::space::{addressable_space, space_page_query};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::member::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::{space, space_person, space_tenant};
use crate::members::PersonMemberRoles;
use crate::{
    MembershipPage, SpaceMemberFilters, SpaceMemberKind, SpaceMemberPreview, SpaceRole,
    SpaceRoleCounts, fold_letters,
};

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberCounts {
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

#[derive(Debug, FromQueryResult)]
struct SpaceMemberPreviewRow {
    space_id: Uuid,
    person_id: Uuid,
    name: String,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GroupedPersonRecord {
    pub id: Uuid,
    pub username: String,
    pub name: String,
    pub name_folded: String,
    pub own_role: String,
    pub through_reach: bool,
    pub space_role_cap: Option<String>,
    pub space_role_cap_set_by: Option<String>,
    pub state: String,
    pub created_at: DateTimeWithTimeZone,
    pub removed_at: Option<DateTimeWithTimeZone>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub connection: &'a C,
}

pub(crate) enum MemberRemovalActor {
    Lead,
    SelfDeparture,
    Server,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GroupedRosterAfter {
    pub name: String,
    pub id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GroupedRosterQuery<'a> {
    pub tenant: &'a str,
    pub space_id: &'a str,
    pub filters: &'a SpaceMemberFilters,
    pub after: Option<&'a GroupedRosterAfter>,
    pub limit: u64,
}

impl<C: ConnectionTrait> MemberRepository<'_, C> {
    pub async fn lock_space(&self, space_id: &str) -> Result<(), DbErr> {
        self.lock_spaces(&stored_id(space_id).into_iter().collect::<Vec<_>>())
            .await
    }

    pub async fn lock_spaces(&self, spaces: &[Uuid]) -> Result<(), DbErr> {
        self.lock_space_rows(spaces, None).await
    }

    pub async fn lock_spaces_in_tenant(&self, tenant: Uuid, spaces: &[Uuid]) -> Result<(), DbErr> {
        self.lock_space_rows(spaces, Some(tenant)).await
    }

    async fn lock_space_rows(&self, spaces: &[Uuid], tenant: Option<Uuid>) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            Entity::find()
                .filter(Column::SpaceId.is_in(spaces.iter().copied()))
                .apply_if(tenant, |query, tenant| {
                    query.filter(Column::TenantId.eq(tenant))
                })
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

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(addressable_space((Entity, Column::SpaceId)))
            .all(self.connection)
            .await
    }

    pub async fn active_in_space(&self, tenant: &str, space_id: &str) -> Result<Vec<Model>, DbErr> {
        self.active_in_spaces(tenant, &stored_id(space_id).into_iter().collect::<Vec<_>>())
            .await
    }

    pub async fn for_space(&self, tenant: Uuid, space: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::AccountId)
            .all(self.connection)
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

    pub async fn person_roles_in_spaces(
        &self,
        person: Uuid,
        spaces: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, DbErr> {
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::SpaceId, Column::Role])
            .filter(Column::AccountId.eq(person))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn list_grouped_people(
        &self,
        roster: GroupedRosterQuery<'_>,
    ) -> Result<Vec<GroupedPersonRecord>, DbErr> {
        let backend = self.connection.get_database_backend();
        let mut query = grouped_people_query(backend, &roster);
        let name = collated(
            backend,
            Expr::col((SpacePerson::Table, SpacePerson::NameFolded)),
        );
        if let Some(after) = roster.after {
            query.cond_where(
                Cond::any().add(name.clone().gt(&after.name)).add(
                    Cond::all()
                        .add(name.clone().eq(&after.name))
                        .add(Expr::col((SpacePerson::Table, SpacePerson::Id)).gt(after.id)),
                ),
            );
        }
        query
            .order_by_expr(name, Order::Asc)
            .order_by((SpacePerson::Table, SpacePerson::Id), Order::Asc)
            .limit(roster.limit);
        GroupedPersonRecord::find_by_statement(backend.build(&query))
            .all(self.connection)
            .await
    }

    pub async fn agents_for_people(
        &self,
        space_id: &str,
        people: &[Uuid],
        former: bool,
    ) -> Result<Vec<Model>, DbErr> {
        if people.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(Column::AccountId.is_in(people.iter().copied()))
            .filter(Column::AgentId.is_not_null())
            .filter(agent_states(former, Entity))
            .order_by(
                collated(
                    self.connection.get_database_backend(),
                    Expr::col(Column::AgentNameFolded),
                ),
                Order::Asc,
            )
            .order_by_asc(Column::AgentId)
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

    pub async fn clear_archive_cause(&self, space: Uuid) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::RemovedCause, Expr::value("agent_removed"))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::RemovedCause.eq("space_archived"))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn end_agents_with_cause(
        &self,
        ids: &[Uuid],
        (cause, return_needs_ok): (&str, bool),
        actor: Option<String>,
        now: i64,
    ) -> Result<(), DbErr> {
        let actor = if return_needs_ok {
            Expr::value(actor)
        } else {
            Expr::case(
                Expr::col(Column::ReturnNeedsOk).eq(true),
                Expr::col(Column::RemovedActorName),
            )
            .finally(Expr::value(actor))
            .into()
        };
        let mut update = Entity::update_many()
            .col_expr(Column::State, Expr::value("removed"))
            .col_expr(Column::SessionStartDue, Expr::value(false))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .col_expr(Column::RemovedCause, Expr::value(cause))
            .col_expr(Column::RemovedActorName, actor)
            .col_expr(
                Column::ReturnNeedsOk,
                Expr::col(Column::ReturnNeedsOk).or(Expr::value(return_needs_ok)),
            )
            .col_expr(
                Column::RemovedAt,
                // A waiting rejoin keeps its admission date, so no leave date lists it as former.
                Expr::case(
                    Expr::col(Column::State).eq("pending"),
                    Expr::col(Column::RemovedAt),
                )
                .finally(stored_time(now)?)
                .into(),
            )
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::AgentId.is_not_null())
            .filter(Column::State.is_in(["active", "pending"]));
        if return_needs_ok {
            update = update
                .col_expr(Column::OwnRole, Expr::col(Column::Role))
                .col_expr(Column::RemovedActorAt, Expr::value(stored_time(now)?));
        }
        update.exec(self.connection).await?;
        Ok(())
    }

    pub async fn end_agents(&self, ids: &[Uuid], now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::State, Expr::value("removed"))
            .col_expr(Column::SessionStartDue, Expr::value(false))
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

    pub async fn lock_ids(&self, ids: &[Uuid]) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres && !ids.is_empty() {
            Entity::find()
                .filter(Column::Id.is_in(ids.iter().copied()))
                .order_by_asc(Column::Id)
                .lock(LockType::NoKeyUpdate)
                .all(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn rename_agent(&self, members: &[Uuid], name: &str, now: i64) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::AgentName, Expr::value(name))
            .col_expr(Column::AgentNameFolded, Expr::value(fold_letters(name)))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(Column::Id.is_in(members.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    /// The person's active agent in the namespace: one in `here` first, then the latest admitted.
    pub async fn sponsored_agent(
        &self,
        (tenant, person): (Uuid, Uuid),
        here: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AccountId.eq(person))
            .filter(Column::AgentId.is_not_null())
            .filter(Column::State.eq("active"))
            .filter(addressable_space((Entity, Column::SpaceId)))
            .order_by_desc(Column::SpaceId.eq(here))
            .order_by_with_nulls(Column::AdmittedAt, Order::Desc, NullOrdering::Last)
            .order_by_asc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn by_agent(&self, space: Uuid, agent: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::AgentId.eq(agent))
            .one(self.connection)
            .await
    }

    /// Locks candidate human (`FOR NO KEY UPDATE`) and optional agent (`FOR SHARE`) member rows in ascending ID order.
    pub async fn lock_personal_context_members(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        person_id: Uuid,
        agent_id: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_member_pair(
            (tenant_id, space_id),
            (person_id, agent_id),
            (LockType::NoKeyUpdate, LockType::Share),
        )
        .await
    }

    /// Locks candidate sponsor (`FOR SHARE`) and agent (`FOR UPDATE`) member rows in ascending ID order.
    pub async fn lock_delivery_members(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        person_id: Uuid,
        agent_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_member_pair(
            (tenant_id, space_id),
            (person_id, Some(agent_id)),
            (LockType::Share, LockType::Update),
        )
        .await
    }

    async fn lock_member_pair(
        &self,
        (tenant_id, space_id): (Uuid, Uuid),
        (person_id, agent_id): (Uuid, Option<Uuid>),
        (human_lock, agent_lock): (LockType, LockType),
    ) -> Result<Vec<Model>, DbErr> {
        let mut filter = Condition::any().add(
            Condition::all()
                .add(Column::AccountId.eq(person_id))
                .add(Column::AgentId.is_null()),
        );
        if let Some(agent_id) = agent_id {
            filter = filter.add(Column::AgentId.eq(agent_id));
        }
        self.lock_member_subset(tenant_id, space_id, Some(filter), move |_, row_agent| {
            if row_agent.is_some() {
                agent_lock
            } else {
                human_lock
            }
        })
        .await
    }

    pub async fn lock_space_for_personal_context_promotion(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        person_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_member_subset(tenant_id, space_id, None, |row_account, row_agent| {
            if row_account == person_id && row_agent.is_none() {
                LockType::NoKeyUpdate
            } else {
                LockType::Share
            }
        })
        .await
    }

    async fn lock_member_subset(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        filter: Option<Condition>,
        mode: impl Fn(Uuid, Option<Uuid>) -> LockType,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .columns([Column::Id, Column::AccountId, Column::AgentId])
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SpaceId.eq(space_id));
        if let Some(filter) = filter {
            query = query.filter(filter);
        }
        let candidates: Vec<(Uuid, Uuid, Option<Uuid>)> = query
            .order_by_asc(Column::Id)
            .into_tuple()
            .all(self.connection)
            .await?;
        let postgres = self.connection.get_database_backend() == DbBackend::Postgres;
        let mut locked = Vec::with_capacity(candidates.len());
        for (member_id, row_account, row_agent) in candidates {
            let mut query = Entity::find_by_id(member_id).filter(Column::TenantId.eq(tenant_id));
            if postgres {
                query = query.lock(mode(row_account, row_agent));
            }
            if let Some(row) = query.one(self.connection).await? {
                locked.push(row);
            }
        }
        Ok(locked)
    }

    pub async fn clear_session_start_due(
        &self,
        tenant_id: Uuid,
        member_id: Uuid,
    ) -> Result<bool, DbErr> {
        let updated = Entity::update_many()
            .col_expr(Column::SessionStartDue, Expr::value(false))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::Id.eq(member_id))
            .filter(Column::SessionStartDue.eq(true))
            .exec(self.connection)
            .await?;
        Ok(updated.rows_affected > 0)
    }

    pub async fn rotate_context_revision(
        &self,
        tenant_id: Uuid,
        member_id: Uuid,
        new_revision: Uuid,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::Id.eq(member_id))
            .col_expr(Column::ContextRevision, Expr::value(new_revision))
            .exec(self.connection)
            .await?;
        Ok(())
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

    /// The spaces the person themselves is in, their agents' memberships aside.
    pub async fn space_ids_of_person(
        &self,
        tenant: Uuid,
        account: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        let rows = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AccountId.eq(account))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .all(self.connection)
            .await?;
        Ok(rows.into_iter().map(|row| row.space_id).collect())
    }

    pub async fn agents_in_spaces(&self, spaces: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        let unique: Vec<_> = spaces
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut rows = Vec::new();
        for chunk in unique.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::AgentId.is_not_null())
                    .filter(Column::SpaceId.is_in(chunk.iter().copied()))
                    .order_by_asc(Column::SpaceId)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn current_agents_in_spaces(
        &self,
        spaces: &[Uuid],
        agents: Option<&[Uuid]>,
        sponsor: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        self.current_agents(DepartureSpaces::Selected(spaces), agents, sponsor)
            .await
    }

    pub async fn current_agents(
        &self,
        spaces: DepartureSpaces<'_>,
        agents: Option<&[Uuid]>,
        sponsor: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        if agents.is_some_and(<[Uuid]>::is_empty) {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::AgentId.is_not_null())
            .filter(spaces.filter(Column::TenantId, Column::SpaceId))
            .filter(addressable_space((Entity, Column::SpaceId)))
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

    pub async fn active_agents_for_sponsor(
        &self,
        space: Uuid,
        sponsor: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::AccountId.eq(sponsor))
            .filter(Column::AgentId.is_not_null())
            .filter(Column::State.eq("active"))
            .all(self.connection)
            .await
    }

    pub async fn for_agents_in_spaces(
        &self,
        spaces: &[Uuid],
        agents: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AgentId.is_in(agents.iter().copied()))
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

    pub async fn pending_for_agents(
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
            .filter(Column::State.eq("pending"))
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

    pub async fn update_person_roles(
        &self,
        members: &[(Uuid, PersonMemberRoles)],
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for &(id, roles) in members {
            groups
                .entry((
                    roles.authorized().as_str(),
                    roles.own().as_str(),
                    roles.through_reach(),
                ))
                .or_default()
                .push(id);
        }
        for ((authorized, own, through_reach), ids) in groups {
            Entity::update_many()
                .col_expr(Column::OwnRole, Expr::value(own))
                .col_expr(Column::ThroughReach, Expr::value(through_reach))
                .col_expr(Column::Role, Expr::value(authorized))
                .col_expr(Column::UpdatedAt, Expr::value(now))
                .filter(Column::Id.is_in(ids))
                .exec(self.connection)
                .await?;
        }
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

    pub async fn remove_person(
        &self,
        id: Uuid,
        now: i64,
        actor: MemberRemovalActor,
    ) -> Result<(), DbErr> {
        let cause = match actor {
            MemberRemovalActor::Lead => Some("lead_removed"),
            MemberRemovalActor::SelfDeparture | MemberRemovalActor::Server => None,
        };
        self.remove_people(Cond::all().add(Column::Id.eq(id)), now, cause)
            .await
    }

    pub async fn any_by_space_and_account(
        &self,
        space: &str,
        person: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::AccountId.eq(stored_id(person)))
            .filter(Column::AgentId.is_null())
            .one(self.connection)
            .await
    }

    /// Every person membership of these accounts in these spaces, whatever its state.
    pub async fn people_in_spaces(
        &self,
        tenant: Uuid,
        spaces: &[Uuid],
        accounts: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() || accounts.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AccountId.is_in(accounts.iter().copied()))
            .filter(Column::AgentId.is_null())
            .all(self.connection)
            .await
    }

    pub async fn removed_people_in_spaces(
        &self,
        spaces: &[Uuid],
        accounts: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() || accounts.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::AccountId.is_in(accounts.iter().copied()))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("removed"))
            .all(self.connection)
            .await
    }

    pub async fn reactivate_owners(
        &self,
        members: &[(Uuid, PersonMemberRoles)],
        time: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for &(id, roles) in members {
            groups
                .entry((
                    roles.authorized().as_str(),
                    roles.own().as_str(),
                    roles.through_reach(),
                ))
                .or_default()
                .push(id);
        }
        for ((authorized, own, through_reach), ids) in groups {
            // Each reactivated owner needs a fresh revision to isolate retired history.
            let mut revisions = CaseStatement::new();
            for &id in &ids {
                revisions = revisions.case(Expr::col(Column::Id).eq(id), Uuid::now_v7());
            }
            Entity::update_many()
                .col_expr(Column::State, Expr::value("active"))
                .col_expr(Column::OwnRole, Expr::value(own))
                .col_expr(Column::ThroughReach, Expr::value(through_reach))
                .col_expr(Column::Role, Expr::value(authorized))
                .col_expr(Column::CreatedAt, Expr::value(time))
                .col_expr(Column::UpdatedAt, Expr::value(time))
                .col_expr(Column::RemovedAt, Expr::value(None::<DateTimeWithTimeZone>))
                .col_expr(Column::RemovedCause, Expr::value(None::<String>))
                .col_expr(
                    Column::OwnerTransferredAt,
                    Expr::value(None::<DateTimeWithTimeZone>),
                )
                .col_expr(
                    Column::ContextRevision,
                    revisions.finally(Expr::col(Column::ContextRevision)).into(),
                )
                .filter(Column::Id.is_in(ids))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn mark_owner_transferred(
        &self,
        tenant: Uuid,
        account: Uuid,
        spaces: &BTreeSet<Uuid>,
        now: i64,
    ) -> Result<(), DbErr> {
        if spaces.is_empty() {
            return Ok(());
        }
        let private_spaces = space::Entity::find()
            .select_only()
            .column(space::Column::Id)
            .filter(space::Column::TenantId.eq(tenant))
            .filter(space::Column::Id.is_in(spaces.iter().copied()))
            .filter(space::Column::Visibility.eq("private"))
            .filter(space::Column::State.eq("active"))
            .filter(addressable_space((space::Entity, space::Column::Id)))
            .into_query();
        Entity::update_many()
            .col_expr(
                Column::OwnerTransferredAt,
                Expr::value(Some(stored_time(now)?)),
            )
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AccountId.eq(account))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("removed"))
            .filter(Column::SpaceId.in_subquery(private_spaces))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn take_former_private_owner_spaces(
        &self,
        tenant: Uuid,
        account: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AccountId.eq(account))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("removed"))
            .filter(Column::OwnerTransferredAt.is_not_null())
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        let rows = query.all(self.connection).await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let member_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let space_ids: BTreeSet<Uuid> = rows.iter().map(|row| row.space_id).collect();
        Entity::update_many()
            .col_expr(
                Column::OwnerTransferredAt,
                Expr::value(None::<DateTimeWithTimeZone>),
            )
            .filter(Column::Id.is_in(member_ids))
            .exec(self.connection)
            .await?;
        space::Entity::find()
            .select_only()
            .column(space::Column::Id)
            .filter(space::Column::TenantId.eq(tenant))
            .filter(space::Column::Id.is_in(space_ids))
            .filter(space::Column::Visibility.eq("private"))
            .filter(space::Column::State.eq("active"))
            .filter(addressable_space((space::Entity, space::Column::Id)))
            .order_by_asc(space::Column::Id)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn active_owner_ids(
        &self,
        tenant: Uuid,
        spaces: &[Uuid],
        exclude: Uuid,
    ) -> Result<BTreeMap<Uuid, Vec<Uuid>>, DbErr> {
        let unique: BTreeSet<Uuid> = spaces.iter().copied().collect();
        if unique.is_empty() {
            return Ok(BTreeMap::new());
        }
        let active_people = space_person::Entity::find()
            .select_only()
            .column(space_person::Column::Id)
            .filter(space_person::Column::TenantId.eq(tenant))
            .filter(space_person::Column::RemovedAt.is_null())
            .filter(space_person::Column::Left.eq(false))
            .into_query();
        let rows: Vec<(Uuid, Uuid)> = Entity::find()
            .select_only()
            .columns([Column::SpaceId, Column::AccountId])
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.is_in(unique))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .filter(Column::Role.eq("owner"))
            .filter(Column::AccountId.ne(exclude))
            .filter(Column::AccountId.in_subquery(active_people))
            .order_by_asc(Column::SpaceId)
            .order_by_asc(Column::AccountId)
            .into_tuple()
            .all(self.connection)
            .await?;
        let mut by_space: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
        for (space_id, account_id) in rows {
            by_space.entry(space_id).or_default().push(account_id);
        }
        for owners in by_space.values_mut() {
            owners.dedup();
        }
        Ok(by_space)
    }

    pub async fn active_space_people_matching(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        usernames_lower: &[String],
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String, String)>, DbErr> {
        use space_person::Column as Person;

        let base = active_people(tenant_id, space_id)
            .columns([Person::Id, Person::Username])
            .column(Column::Role);
        let names = usernames_lower.chunks(500).map(|batch| {
            let username = Expr::col((space_person::Entity, Person::Username));
            Func::lower(collated(self.connection.get_database_backend(), username))
                .is_in(batch.iter().cloned())
        });
        let ids = ids
            .chunks(500)
            .map(|batch| Person::Id.is_in(batch.iter().copied()));
        let mut people = Vec::new();
        for filter in names.chain(ids) {
            people.extend(
                base.clone()
                    .filter(filter)
                    .into_tuple()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(people)
    }

    /// The IDs, usernames, names and roles of those in `ids` who are active members of the space.
    pub async fn active_space_viewers(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String, String, String)>, DbErr> {
        use space_person::Column as Person;

        let base = active_people(tenant_id, space_id)
            .filter(Person::TenantId.eq(tenant_id))
            .columns([Person::Id, Person::Username, Person::Name])
            .column(Column::Role);
        let mut people = Vec::new();
        for batch in ids.chunks(500) {
            people.extend(
                base.clone()
                    .filter(Column::AccountId.is_in(batch.iter().copied()))
                    .into_tuple()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(people)
    }

    pub async fn by_space_and_account(
        &self,
        space_id: &str,
        account_id: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.active_person(stored_id(space_id), account_id, false)
            .await
    }

    pub async fn share_person(
        &self,
        space_id: Uuid,
        account_id: &str,
    ) -> Result<Option<Model>, DbErr> {
        self.active_person(Some(space_id), account_id, true).await
    }

    async fn active_person(
        &self,
        space_id: Option<Uuid>,
        account_id: &str,
        share: bool,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"));
        let query = if share && self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::Share)
        } else {
            query
        };
        query.one(self.connection).await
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
            .filter(self.token_space.map_or_else(Condition::all, |id| {
                Condition::all().add(Column::SpaceId.eq(id))
            }))
            .filter(Column::State.eq("active"))
            .all(self.connection)
            .await
    }

    pub async fn active_roles_in_spaces(
        &self,
        tenant: Uuid,
        person: Uuid,
        spaces: Vec<Uuid>,
    ) -> Result<Option<Vec<(Uuid, String)>>, DbErr> {
        let memberships = Entity::find()
            .select_only()
            .columns([Column::TenantId, Column::SpaceId, Column::Role])
            .join(JoinType::InnerJoin, Relation::Space.def())
            .join(JoinType::InnerJoin, Relation::SpacePerson.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AccountId.eq(person))
            .filter(Column::SpaceId.is_in(spaces))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .filter(space_person::Column::RemovedAt.is_null())
            .filter(addressable_space((Entity, Column::SpaceId)))
            .into_query();
        let roles = Alias::new("roles");
        let mut query = space_tenant::Entity::find_by_id(tenant)
            .filter(space_tenant::Column::DeletedAt.is_null())
            .filter(scope_has_tombstone(ScopeKind::Tenant, Expr::val(tenant)).not())
            .select_only()
            .column_as(Expr::col((roles.clone(), Column::SpaceId)), Column::SpaceId)
            .column_as(Expr::col((roles.clone(), Column::Role)), Column::Role);
        QuerySelect::query(&mut query).join_subquery(
            JoinType::LeftJoin,
            memberships,
            roles.clone(),
            Expr::col((roles, Column::TenantId))
                .equals((space_tenant::Entity, space_tenant::Column::Id)),
        );
        let rows = query
            .into_tuple::<(Option<Uuid>, Option<String>)>()
            .all(self.connection)
            .await?;
        Ok((!rows.is_empty()).then(|| {
            rows.into_iter()
                .filter_map(|(id, role)| id.zip(role))
                .collect()
        }))
    }

    pub async fn agent_membership_page(
        &self,
        request: MembershipPage<'_>,
        agent: &str,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(stored_id(request.tenant_id)))
            .filter(space::Column::State.eq(request.view.as_str()))
            .filter(Column::AccountId.eq(stored_id(request.person_id)))
            .filter(Column::AgentId.eq(stored_id(agent)))
            .filter(Column::State.eq("active"))
            .filter(Column::SpaceId.in_subquery(readable_spaces_subquery(
                request.person_id,
                None,
                self.token_space,
            )));
        finish_membership_page(self.connection, query, request).await
    }

    pub async fn agent_spaces(
        &self,
        tenant_id: &str,
        person_id: &str,
        agent_id: &str,
    ) -> Result<Vec<(Uuid, String, String, Option<DateTimeWithTimeZone>)>, DbErr> {
        Entity::find()
            .select_only()
            .column(space::Column::Id)
            .column(space::Column::Name)
            .column(Column::State)
            .column(Column::AdmittedAt)
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(stored_id(tenant_id)))
            .filter(space::Column::State.eq("active"))
            .filter(Column::AccountId.eq(stored_id(person_id)))
            .filter(Column::AgentId.eq(stored_id(agent_id)))
            .filter(Column::State.is_in(["active", "pending"]))
            .filter(Column::SpaceId.in_subquery(readable_spaces_subquery(
                person_id,
                None,
                self.token_space,
            )))
            .filter(addressable_space((Entity, Column::SpaceId)))
            .order_by_asc(collated(
                self.connection.get_database_backend(),
                Expr::case(
                    Expr::col((Entity, Column::State))
                        .eq("pending")
                        .and(Expr::col((Entity, Column::AdmittedAt)).is_not_null()),
                    "",
                )
                .finally(Expr::col((space::Entity, space::Column::NameFolded)))
                .into(),
            ))
            .order_by_asc(space::Column::Id)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn person_membership_page(
        &self,
        request: MembershipPage<'_>,
    ) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(self.token_space.map_or_else(Condition::all, |id| {
                Condition::all().add(Column::SpaceId.eq(id))
            }))
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(stored_id(request.tenant_id)))
            .filter(space::Column::State.eq(request.view.as_str()))
            .filter(Column::AccountId.eq(stored_id(request.person_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"));
        finish_membership_page(self.connection, query, request).await
    }

    pub async fn memberships(&self, account_id: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .filter(addressable_space((Entity, Column::SpaceId)))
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

    /// The first four active people of each space, by own role, name and person ID.
    pub async fn space_member_previews(
        &self,
        tenant: &str,
        spaces: &[Uuid],
    ) -> Result<HashMap<Uuid, Vec<SpaceMemberPreview>>, DbErr> {
        if spaces.is_empty() {
            return Ok(HashMap::new());
        }
        let backend = self.connection.get_database_backend();
        let position = Alias::new("position");
        let mut ranked = active_roster_base(tenant);
        ranked
            .column((Entity, Column::SpaceId))
            .expr_as(
                Expr::col((SpacePerson::Table, SpacePerson::Id)),
                Alias::new("person_id"),
            )
            .column((SpacePerson::Table, SpacePerson::Name))
            .expr_window_as(
                Func::cust(Alias::new("row_number")),
                WindowStatement::partition_by((Entity, Column::SpaceId))
                    .order_by_expr(own_role_rank(), Order::Asc)
                    .order_by_expr(
                        collated(
                            backend,
                            Expr::col((SpacePerson::Table, SpacePerson::NameFolded)),
                        ),
                        Order::Asc,
                    )
                    .order_by((SpacePerson::Table, SpacePerson::Id), Order::Asc)
                    .take(),
                position.clone(),
            )
            .and_where(Expr::col((Entity, Column::SpaceId)).is_in(spaces.iter().copied()))
            .and_where(Expr::col((Entity, Column::AgentId)).is_null());
        let mut query = Query::select();
        query
            .columns([
                Alias::new("space_id"),
                Alias::new("person_id"),
                Alias::new("name"),
            ])
            .from_subquery(ranked, Alias::new("ranked"))
            .and_where(Expr::col(position.clone()).lte(4))
            .order_by(Alias::new("space_id"), Order::Asc)
            .order_by(position, Order::Asc);
        let rows = SpaceMemberPreviewRow::find_by_statement(backend.build(&query))
            .all(self.connection)
            .await?;
        let mut previews = HashMap::<Uuid, Vec<SpaceMemberPreview>>::new();
        for row in rows {
            previews.entry(row.space_id).or_default().push(
                SpaceMemberPreview::builder()
                    .id(row.person_id.to_string())
                    .name(row.name)
                    .build(),
            );
        }
        Ok(previews)
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn remove_people_for_space(&self, id: Uuid, now: i64) -> Result<(), DbErr> {
        self.remove_people(Cond::all().add(Column::SpaceId.eq(id)), now, None)
            .await
    }

    pub async fn remove_people_by_accounts(&self, ids: &[String], now: i64) -> Result<(), DbErr> {
        self.remove_people(
            Cond::all()
                .add(Column::AccountId.is_in(ids.iter().filter_map(|id| stored_id(id))))
                .add(addressable_space((Entity, Column::SpaceId))),
            now,
            None,
        )
        .await
    }

    pub async fn latest_agent_spaces(
        &self,
        (tenant, sponsor): (Uuid, Uuid),
        agent: Uuid,
        limit: u64,
    ) -> Result<Vec<space::Model>, DbErr> {
        let spaces = space::Entity::find()
            .select_only()
            .column(space::Column::Id)
            .filter(space::Column::TenantId.eq(tenant))
            .filter(addressable_space((space::Entity, space::Column::Id)))
            .into_query();
        let rows = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AccountId.eq(sponsor))
            .filter(Column::AgentId.eq(agent))
            .filter(Column::State.eq("active"))
            .filter(Column::SpaceId.in_subquery(spaces))
            .filter(Column::SpaceId.in_subquery(reader_spaces_within(sponsor, self.token_space)))
            .order_by(
                Func::coalesce([
                    Expr::col((Entity, Column::AdmittedAt)),
                    Expr::col((Entity, Column::CreatedAt)),
                ]),
                Order::Desc,
            )
            .order_by_desc(Column::SpaceId)
            .find_also_related(space::Entity)
            .limit(limit)
            .all(self.connection)
            .await?;
        Ok(rows.into_iter().filter_map(|(_, space)| space).collect())
    }
    async fn remove_people(
        &self,
        condition: Condition,
        now: i64,
        cause: Option<&str>,
    ) -> Result<(), DbErr> {
        let mut update = Entity::update_many();
        if let Some(cause) = cause {
            update = update.col_expr(Column::RemovedCause, Expr::value(cause));
        }
        update
            .col_expr(Column::State, Expr::value("removed"))
            .col_expr(Column::RemovedAt, Expr::value(stored_time(now)?))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(now)?))
            .filter(condition)
            .filter(Column::AgentId.is_null())
            .filter(Column::State.eq("active"))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

pub(crate) fn reader_spaces_within(person: Uuid, token_space: Option<Uuid>) -> SelectStatement {
    let mut query = reader_active_spaces(person);
    if let Some(id) = token_space {
        query.and_where(Column::SpaceId.eq(id));
    }
    query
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

pub(crate) fn agent_active_spaces(tenant: Uuid, sponsor: Uuid, agent: Uuid) -> SelectStatement {
    Query::select()
        .column(Column::SpaceId)
        .from(Entity)
        .and_where(Column::TenantId.eq(tenant))
        .and_where(Column::AccountId.eq(sponsor))
        .and_where(Column::AgentId.eq(agent))
        .and_where(Column::State.eq("active"))
        .to_owned()
}

async fn finish_membership_page<C: ConnectionTrait>(
    connection: &C,
    query: sea_orm::Select<Entity>,
    request: MembershipPage<'_>,
) -> Result<Vec<Model>, DbErr> {
    space_page_query(
        connection.get_database_backend(),
        query.filter(addressable_space((Entity, Column::SpaceId))),
        request.after,
        request.limit,
        (request.q, request.visibility),
    )?
    .all(connection)
    .await
}

#[derive(DeriveIden)]
enum Roster {
    Kind,
    Total,
}

fn grouped_people_query(backend: DbBackend, roster: &GroupedRosterQuery<'_>) -> SelectStatement {
    let mut query = Query::select();
    query
        .from(Entity)
        .inner_join(
            SpacePerson::Table,
            Expr::col((Entity, Column::AccountId)).equals((SpacePerson::Table, SpacePerson::Id)),
        )
        .column((SpacePerson::Table, SpacePerson::Id))
        .column((SpacePerson::Table, SpacePerson::Username))
        .column((SpacePerson::Table, SpacePerson::Name))
        .column((SpacePerson::Table, SpacePerson::NameFolded))
        .column((SpacePerson::Table, SpacePerson::SpaceRoleCap))
        .column((SpacePerson::Table, SpacePerson::SpaceRoleCapSetBy))
        .columns(
            [
                Column::OwnRole,
                Column::ThroughReach,
                Column::State,
                Column::CreatedAt,
                Column::RemovedAt,
            ]
            .map(|column| (Entity, column)),
        )
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(roster.space_id)))
        .and_where(Expr::col((Entity, Column::AgentId)).is_null())
        .and_where(
            Expr::col((SpacePerson::Table, SpacePerson::TenantId)).eq(stored_id(roster.tenant)),
        )
        .cond_where(grouped_match(backend, roster));
    query
}

fn grouped_match(backend: DbBackend, roster: &GroupedRosterQuery<'_>) -> Condition {
    let filters = roster.filters;
    let mut names = Cond::all();
    if let Some(q) = &filters.q {
        let column = (SpacePerson::Table, SpacePerson::NameFolded);
        names = names.add(folded_words_condition(backend, q.as_str(), column));
    }
    let mut person = Cond::all()
        .add(Expr::col((Entity, Column::State)).is_in(["active", "removed"]))
        .add(names.clone());
    if filters.former {
        person = person.add(Expr::col((Entity, Column::State)).eq("removed"));
    }
    if let Some(role) = filters.role {
        person = person.add(capped_role_condition(role));
    }
    let agents = agent_match_query(backend, roster, names);
    let matches = match filters.kind {
        Some(SpaceMemberKind::Person) => person,
        Some(SpaceMemberKind::Agent) => Cond::all().add(Expr::exists(agents)),
        None => Cond::any().add(person).add(Expr::exists(agents)),
    };
    let mut allowed = Cond::all()
        .add(Expr::col((Entity, Column::State)).is_in(["active", "removed"]))
        .add(matches);
    if !filters.former {
        allowed = allowed
            .add(Expr::col((Entity, Column::State)).eq("active"))
            .add(Expr::col((SpacePerson::Table, SpacePerson::RemovedAt)).is_null());
    }
    allowed
}

fn agent_match_query(
    backend: DbBackend,
    roster: &GroupedRosterQuery<'_>,
    names: Condition,
) -> SelectStatement {
    let filters = roster.filters;
    let mut agents = roster_agents(filters.former);
    if let Some(role) = filters.role {
        agents.cond_where(agent_role_condition(role));
    }
    if let Some(q) = &filters.q {
        // A matching person includes all role-matching agents when kind is unset.
        let column = (RosterAgents::Table, Column::AgentNameFolded);
        let agent_names = folded_words_condition(backend, q.as_str(), column);
        agents.cond_where(if filters.kind.is_none() {
            Cond::any().add(names).add(agent_names)
        } else {
            agent_names
        });
    }
    agents
}

// A former member's `role` column keeps its value from when they left, so the cap is applied here.
fn capped_role_condition(role: SpaceRole) -> Condition {
    let own_role = Expr::col((Entity, Column::OwnRole));
    let cap = Expr::col((SpacePerson::Table, SpacePerson::SpaceRoleCap));
    let (below, above): (Vec<_>, Vec<_>) = [
        SpaceRole::Owner,
        SpaceRole::Admin,
        SpaceRole::Contributor,
        SpaceRole::Viewer,
    ]
    .into_iter()
    .filter(|other| *other != role)
    .partition(|other| other.rank() < role.rank());
    Cond::any()
        .add(
            Cond::all().add(own_role.clone().eq(role.as_str())).add(
                Cond::any().add(cap.clone().is_null()).add(
                    cap.clone()
                        .is_not_in(below.into_iter().map(SpaceRole::as_str)),
                ),
            ),
        )
        .add(
            Cond::all()
                .add(cap.eq(role.as_str()))
                .add(own_role.is_in(above.into_iter().map(SpaceRole::as_str))),
        )
}

fn agent_role_condition(role: SpaceRole) -> Condition {
    let viewer = SpaceRole::Viewer.as_str();
    let own_role = Expr::col((Entity, Column::OwnRole));
    let cap = Expr::col((SpacePerson::Table, SpacePerson::SpaceRoleCap));
    let stored = Expr::col((RosterAgents::Table, Column::Role)).eq(role.as_str());
    if role == SpaceRole::Viewer {
        Cond::any()
            .add(stored)
            .add(own_role.eq(viewer))
            .add(cap.eq(viewer))
    } else {
        Cond::all()
            .add(stored)
            .add(own_role.ne(viewer))
            .add(Cond::any().add(cap.clone().is_null()).add(cap.ne(viewer)))
    }
}

fn roster_agents(former: bool) -> SelectStatement {
    let mut agents = Query::select();
    agents
        .expr(Expr::val(1))
        .from_as(Entity, RosterAgents::Table)
        .and_where(
            Expr::col((RosterAgents::Table, Column::SpaceId)).equals((Entity, Column::SpaceId)),
        )
        .and_where(
            Expr::col((RosterAgents::Table, Column::AccountId)).equals((Entity, Column::AccountId)),
        )
        .and_where(Expr::col((RosterAgents::Table, Column::AgentId)).is_not_null())
        .cond_where(agent_states(former, RosterAgents::Table));
    agents
}

fn agent_states(table_former: bool, table: impl IntoIden) -> Condition {
    let table = table.into_iden();
    if table_former {
        Cond::all()
            .add(Expr::col((table.clone(), Column::State)).eq("removed"))
            .add(Expr::col((table.clone(), Column::AdmittedAt)).is_not_null())
            .add(Expr::col((table, Column::RemovedAt)).is_not_null())
    } else {
        Cond::all().add(Expr::col((table, Column::State)).is_in(["active", "pending"]))
    }
}

#[derive(DeriveIden)]
enum RosterAgents {
    Table,
}

fn own_role_rank() -> Expr {
    let own_role = Expr::col((Entity, Column::OwnRole));
    CaseStatement::new()
        .case(own_role.clone().eq(SpaceRole::Owner.as_str()), 0)
        .case(own_role.clone().eq(SpaceRole::Admin.as_str()), 1)
        .case(own_role.eq(SpaceRole::Contributor.as_str()), 2)
        .finally(3)
        .into()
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
    NameFolded,
    RemovedAt,
    SpaceRoleCap,
    SpaceRoleCapSetBy,
    Table,
    TenantId,
    Username,
}

#[derive(DeriveIden)]
enum SponsorMember {
    Table,
}

pub(crate) fn readable_spaces_subquery(
    person_id: &str,
    agent_id: Option<Uuid>,
    token_space: Option<Uuid>,
) -> SelectStatement {
    let mut query = Entity::find()
        .select_only()
        .column(Column::SpaceId)
        .filter(Column::AccountId.eq(stored_id(person_id)))
        .filter(Column::State.eq("active"));
    query = if let Some(agent_id) = agent_id {
        query.filter(Column::AgentId.eq(agent_id)).filter(
            Column::SpaceId.in_subquery(readable_spaces_subquery(person_id, None, token_space)),
        )
    } else {
        query.filter(Column::AgentId.is_null())
    };
    if let Some(id) = token_space {
        query = query.filter(Column::SpaceId.eq(id));
    }
    query.into_query()
}

/// A space's active, unremoved people, joined to their member rows, with no column selected yet.
fn active_people(tenant_id: Uuid, space_id: Uuid) -> Select<Entity> {
    Entity::find()
        .join(JoinType::InnerJoin, Relation::SpacePerson.def())
        .filter(Column::TenantId.eq(tenant_id))
        .filter(Column::SpaceId.eq(space_id))
        .filter(Column::AgentId.is_null())
        .filter(Column::State.eq("active"))
        .filter(space_person::Column::RemovedAt.is_null())
        .select_only()
}

pub(super) fn active_writer_ids(tenant: Uuid, space: Uuid) -> SelectStatement {
    active_people(tenant, space)
        .filter(Column::Role.ne("viewer"))
        .column(Column::AccountId)
        .into_query()
}
