use std::collections::BTreeMap;

use lorebay_database::one_unless_held;
use sea_orm::sea_query::{Expr, LockBehavior, LockType, Query};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr,
    DeriveActiveEnum, EntityTrait, EnumIter, ExprTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{stored_id, stored_time};
use crate::entity::agent_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::{agent_sign_in_agent as link, oauth_client};
use crate::migration::identifiers::Space;

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum PostsSetBy {
    #[sea_orm(string_value = "person")]
    Person,
    #[sea_orm(string_value = "tool")]
    Tool,
}

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum SignInKind {
    #[sea_orm(string_value = "tool")]
    Tool,
    #[sea_orm(string_value = "unattended_run")]
    UnattendedRun,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSignInRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentSignInRepository<'_, C> {
    pub async fn list(
        &self,
        (account_id, tenant_id): (&str, &str),
        cutoff: i64,
    ) -> Result<Vec<(Model, Option<oauth_client::Model>)>, DbErr> {
        let cutoff = stored_time(cutoff)?;
        Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::TenantId.eq(stored_id(tenant_id)))
            .filter(
                Condition::any()
                    .add(Column::EndedAt.is_null())
                    .add(Column::EndedAt.gte(cutoff)),
            )
            .find_also_related(oauth_client::Entity)
            .all(self.connection)
            .await
    }

    /// The account's sign-ins in every namespace.
    pub async fn for_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .all(self.connection)
            .await
    }

    /// The account's sign-ins in every namespace, paired with each OAuth client.
    pub async fn for_account_with_client(
        &self,
        account_id: Uuid,
    ) -> Result<Vec<(Model, Option<oauth_client::Model>)>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::Id)
            .find_also_related(oauth_client::Entity)
            .all(self.connection)
            .await
    }

    pub async fn count_non_ended_for_account_tenant(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<u64, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::EndedAt.is_null())
            .count(self.connection)
            .await
    }

    pub async fn count_non_ended_by_tenant_kind(
        &self,
        account_id: Uuid,
        tenant_ids: &[Uuid],
        kind: SignInKind,
    ) -> Result<BTreeMap<Uuid, u64>, DbErr> {
        if tenant_ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let rows: Vec<(Uuid, i64)> = Entity::find()
            .select_only()
            .column(Column::TenantId)
            .column_as(Column::Id.count(), "count")
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::TenantId.is_in(tenant_ids.iter().copied()))
            .filter(Column::Kind.eq(kind.to_value()))
            .filter(Column::EndedAt.is_null())
            .group_by(Column::TenantId)
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(tenant, count)| (tenant, u64::try_from(count).unwrap_or(0)))
            .collect())
    }

    pub async fn live_for_person(
        &self,
        tenant: Uuid,
        person: Uuid,
        now: i64,
    ) -> Result<Vec<Model>, DbErr> {
        Self::live_for_sponsor(tenant, person, now)?
            .all(self.connection)
            .await
    }

    pub async fn live_for_agent(
        &self,
        (tenant, account, person, agent): (Uuid, Uuid, Uuid, Uuid),
        now: i64,
    ) -> Result<Vec<Model>, DbErr> {
        let links = Query::select()
            .expr(Expr::val(1))
            .from(link::Entity)
            .and_where(link::Column::TenantId.eq(tenant))
            .and_where(
                Expr::col((link::Entity, link::Column::AgentSignInId)).equals((Entity, Column::Id)),
            )
            .and_where(link::Column::AgentId.eq(agent))
            .and_where(link::Column::EndedAt.is_null())
            .to_owned();
        Self::live_for_sponsor(tenant, person, now)?
            .filter(Column::AccountId.eq(account))
            .filter(Expr::exists(links))
            .all(self.connection)
            .await
    }

    fn live_for_sponsor(tenant: Uuid, person: Uuid, now: i64) -> Result<Select<Entity>, DbErr> {
        Ok(Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SponsorPersonId.eq(person))
            .filter(Column::EndedAt.is_null())
            .filter(Column::RefreshExpiresAt.gt(stored_time(now)?)))
    }

    pub async fn read_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn tool_names_by_ids(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::ToolName])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// Each sign-in's `(id, vendor_code)`, where it has one.
    pub async fn vendor_codes_by_ids(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::VendorCode])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::VendorCode.is_not_null())
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn by_ids_with_client(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<(Model, Option<oauth_client::Model>)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id)
            .find_also_related(oauth_client::Entity)
            .all(self.connection)
            .await
    }

    pub async fn read_by_refresh_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RefreshTokenHash.eq(hash))
            .one(self.connection)
            .await
    }

    /// The sign-in still waiting for this code to be exchanged.
    pub async fn read_waiting_by_code_hash(
        &self,
        hash: &str,
        now: i64,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RunCodeHash.eq(hash))
            .filter(Column::EndedAt.is_null())
            .filter(Column::RunCodeExpiresAt.gt(stored_time(now)?))
            .one(self.connection)
            .await
    }

    pub async fn lapsed_code_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = lapsed_codes(now)?;
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    /// Those of `ids` whose code is still lapsed, locked for deletion.
    pub async fn lock_lapsed_codes(&self, ids: &[Uuid], now: i64) -> Result<Vec<Uuid>, DbErr> {
        let query = lapsed_codes(now)?
            .select_only()
            .column(Column::Id)
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .into_tuple::<Uuid>()
        .all(self.connection)
        .await
    }

    /// Unbinds at most `limit` of a space's runs.
    pub async fn clear_space(&self, space: Uuid, limit: u64) -> Result<u64, DbErr> {
        let tenant = Query::select()
            .column(Space::TenantId)
            .from(Space::Table)
            .and_where(Expr::col(Space::Id).eq(space))
            .to_owned();
        let bound = Query::select()
            .column(Column::Id)
            .from(Entity)
            .and_where(Column::TenantId.in_subquery(tenant))
            .and_where(Column::SpaceId.eq(space))
            .limit(limit)
            .to_owned();
        Ok(Entity::update_many()
            .col_expr(Column::SpaceId, Expr::value(None::<Uuid>))
            .filter(Column::Id.in_subquery(bound))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn read_by_renewal_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RenewalTokenHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn set_renewal_token(&self, row: &Model, hash: String) -> Result<i64, DbErr> {
        use sea_orm::{IntoActiveModel, Set};
        let generation = row
            .renewal_token_generation
            .checked_add(1)
            .ok_or_else(|| DbErr::Type("renewal_token_generation overflow".into()))?;
        let mut model = row.clone().into_active_model();
        model.renewal_token_hash = Set(Some(hash));
        model.renewal_token_generation = Set(generation);
        model.update(self.connection).await?;
        Ok(generation)
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn touch(&self, row: &Model, now: i64, expires_at: i64) -> Result<(), DbErr> {
        use sea_orm::{IntoActiveModel, Set};
        let now = stored_time(now)?;
        // A save that lands late leaves a later use, its expiry and its unused notice alone.
        let newer = row.last_used_at.is_none_or(|used| used < now);
        if !newer && row.first_used_at.is_some() {
            return Ok(());
        }
        let mut model = row.clone().into_active_model();
        model.first_used_at = Set(Some(row.first_used_at.unwrap_or(now)));
        if newer {
            model.unused_notified_at = Set(None);
            model.last_used_at = Set(Some(now));
            model.refresh_expires_at = Set(Some(stored_time(expires_at)?));
        }
        model.update(self.connection).await?;
        Ok(())
    }

    pub async fn end_by_ids(
        &self,
        ids: &[Uuid],
        ending: super::super::domain::agent_ending::AgentEnding,
    ) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::EndedAt, Expr::value(stored_time(ending.at)?))
            .col_expr(Column::EndReason, Expr::value(ending.reason))
            .col_expr(Column::EndActorId, Expr::value(ending.actor))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::EndedAt.is_null())
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn lifecycle_page(
        &self,
        unused: i64,
        disconnect: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let unused = stored_time(unused)?;
        let disconnect = stored_time(disconnect)?;
        let activity = |before| {
            Condition::any().add(Column::LastUsedAt.lte(before)).add(
                Condition::all()
                    .add(Column::LastUsedAt.is_null())
                    .add(Column::CreatedAt.lte(before)),
            )
        };
        // A waiting run has nothing to use yet; its code's expiry removes it instead.
        let credentialed = Entity::find()
            .filter(Column::EndedAt.is_null())
            .filter(Column::RefreshTokenHash.is_not_null());
        let mut query = credentialed.filter(
            Condition::any()
                .add(
                    Condition::all()
                        .add(Column::UnusedNotifiedAt.is_null())
                        .add(activity(unused)),
                )
                .add(activity(disconnect)),
        );
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn lock_owner_rows(
        &self,
        account: Uuid,
        tenant: Uuid,
        ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(account))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    pub async fn lock_expired_for_no_key_update(
        &self,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::Id.is_in(ids))
            .filter(Column::RefreshExpiresAt.lte(stored_time(now)?))
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.into_tuple::<Uuid>().all(self.connection).await
    }

    /// Locks a sign-in that hasn't ended for a write; none when another transaction holds its row.
    pub async fn lock_unless_held(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let live = Entity::find_by_id(id).filter(Column::EndedAt.is_null());
        one_unless_held(self.connection, live).await
    }

    /// Locks every pending Codex offer for the account, or skips the claim if any row is held.
    pub async fn lock_pending_plugin_offers(&self, account: Uuid) -> Result<Vec<Model>, DbErr> {
        let pending = Entity::find()
            .filter(Column::AccountId.eq(account))
            .filter(Column::PluginOfferPending.eq(true));
        if self.connection.get_database_backend() != DbBackend::Postgres {
            return pending.all(self.connection).await;
        }
        let expected = pending.clone().count(self.connection).await?;
        let rows = pending
            .lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked)
            .all(self.connection)
            .await?;
        // Clearing just the available rows would offer again from a row that was skipped.
        if rows.len() as u64 != expected {
            return Ok(Vec::new());
        }
        Ok(rows)
    }

    pub async fn clear_pending_plugin_offers(&self, rows: &[Model]) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::PluginOfferPending, Expr::val(false))
            .filter(Column::Id.is_in(rows.iter().map(|row| row.id)))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn mark_plugin_offer_pending(&self, row: Model) -> Result<(), DbErr> {
        use sea_orm::{IntoActiveModel, Set};
        let mut model = row.into_active_model();
        model.plugin_offer_pending = Set(true);
        self.update(model).await?;
        Ok(())
    }

    pub async fn lock_for_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::Id.eq(id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    pub async fn lock_in_tenant_for_update(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_tenant_connections(tenant_id, account_id, false, None)
            .await
    }

    pub async fn lock_live_in_tenant_for_update(
        &self,
        tenant_id: Uuid,
        account_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_tenant_connections(tenant_id, Some(account_id), true, None)
            .await
    }

    pub async fn lock_live_or_id_in_tenant_for_update(
        &self,
        tenant_id: Uuid,
        account_id: Uuid,
        sign_in_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_tenant_connections(tenant_id, Some(account_id), true, Some(sign_in_id))
            .await
    }

    async fn lock_tenant_connections(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
        live_only: bool,
        include_id: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .order_by_asc(Column::Id);
        if let Some(account_id) = account_id {
            query = query.filter(Column::AccountId.eq(account_id));
        }
        if live_only {
            query = query.filter(match include_id {
                Some(id) => Condition::any()
                    .add(Column::EndedAt.is_null())
                    .add(Column::Id.eq(id)),
                None => Condition::all().add(Column::EndedAt.is_null()),
            });
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .all(self.connection)
        .await
    }

    pub async fn lock_for_no_key_update_in(&self, ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let mut locked = Vec::new();
        for chunk in sorted.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let query = Entity::find()
                .select_only()
                .column(Column::Id)
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .order_by_asc(Column::Id);
            let mut batch = if self.connection.get_database_backend() == DbBackend::Postgres {
                query.lock(LockType::NoKeyUpdate)
            } else {
                query
            }
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
            locked.append(&mut batch);
        }
        Ok(locked)
    }

    pub async fn delete_by_ids(&self, ids: &[Uuid]) -> Result<u64, DbErr> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut deleted = 0_u64;
        for chunk in ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let result = Entity::delete_many()
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
            deleted = deleted.saturating_add(result.rows_affected);
        }
        Ok(deleted)
    }
}

fn lapsed_codes(now: i64) -> Result<Select<Entity>, DbErr> {
    Ok(Entity::find()
        .filter(Column::EndedAt.is_null())
        .filter(Column::RunCodeExpiresAt.lte(stored_time(now)?)))
}
