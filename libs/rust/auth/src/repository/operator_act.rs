use std::collections::HashMap;

use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ActiveEnum, ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr,
    DeriveActiveEnum, EntityTrait, EnumIter, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait,
};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::account_person::active_tenants_for_account;
use crate::entity::operator_act::{ActiveModel, Column, Entity, Model};
use crate::entity::operator_act_recipient::{Column as RecipientColumn, Entity as Recipients};

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq, Serialize)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "snake_case")]
pub enum OperatorCommand {
    #[sea_orm(string_value = "account_close")]
    AccountClose,
    #[sea_orm(string_value = "account_export")]
    AccountExport,
    #[sea_orm(string_value = "message_send")]
    MessageSend,
    #[sea_orm(string_value = "org_delete")]
    OrgDelete,
    #[sea_orm(string_value = "org_owner")]
    OrgOwner,
    #[sea_orm(string_value = "record_erase")]
    RecordErase,
}

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq, Serialize)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "snake_case")]
pub enum OperatorActState {
    #[sea_orm(string_value = "cancelled")]
    Cancelled,
    #[sea_orm(string_value = "done")]
    Done,
    #[sea_orm(string_value = "finished")]
    Finished,
    #[sea_orm(string_value = "started")]
    Started,
    #[sea_orm(string_value = "waiting")]
    Waiting,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OperatorActActorRow {
    pub id: Uuid,
    pub state: String,
    pub by_name: String,
    pub reason: String,
    pub decided_by_name: Option<String>,
    pub decided_reason: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OperatorActRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> OperatorActRepository<'_, C> {
    pub async fn by_message_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::Command.eq(OperatorCommand::MessageSend.to_value()))
            .filter(Column::MessageHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn insert_if_absent(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn claim_message_lease(
        &self,
        id: Uuid,
        lease: Uuid,
        times: (DateTime<FixedOffset>, DateTime<FixedOffset>),
    ) -> Result<u64, DbErr> {
        let (now, until) = times;
        Ok(Entity::update_many()
            .col_expr(Column::LeaseId, Expr::value(lease))
            .col_expr(Column::LeaseUntil, Expr::value(until))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.eq(id))
            .filter(Column::Command.eq(OperatorCommand::MessageSend.to_value()))
            .filter(
                Condition::any()
                    .add(Column::LeaseId.is_null())
                    .add(Column::LeaseUntil.lte(now)),
            )
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn lock_for_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    pub async fn lock_waiting_for_account(
        &self,
        account_id: Uuid,
        command: OperatorCommand,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .filter(Column::Command.eq(command.to_value()));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    pub async fn has_unmarked_waiting_close(&self, account_id: Uuid) -> Result<bool, DbErr> {
        let row: Option<Uuid> = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .filter(Column::Command.eq(OperatorCommand::AccountClose.to_value()))
            .filter(Column::UsedAt.is_null())
            .into_tuple()
            .one(self.connection)
            .await?;
        Ok(row.is_some())
    }

    /// Call only while holding an `account` row lock to match `finish_account_close`'s order.
    pub async fn mark_waiting_close_used(
        &self,
        account_id: Uuid,
        now: DateTime<FixedOffset>,
    ) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .col_expr(Column::UsedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .filter(Column::Command.eq(OperatorCommand::AccountClose.to_value()))
            .filter(Column::UsedAt.is_null())
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn cancel_waiting(
        &self,
        now: DateTime<FixedOffset>,
        decided_by: &str,
        reason: &str,
    ) -> Result<u64, DbErr> {
        Ok(Entity::update_many()
            .col_expr(
                Column::State,
                Expr::value(OperatorActState::Cancelled.to_value()),
            )
            .col_expr(Column::DecidedByName, Expr::value(decided_by))
            .col_expr(Column::DecidedReason, Expr::value(reason))
            .col_expr(Column::DecidedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn cancel_waiting_for_account(
        &self,
        account_id: Uuid,
        now: DateTime<FixedOffset>,
        decided_by: &str,
        reason: &str,
    ) -> Result<u64, DbErr> {
        let query = Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Command.is_in([
                OperatorCommand::AccountClose.to_value(),
                OperatorCommand::OrgOwner.to_value(),
            ]))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .order_by_asc(Column::Id);
        let rows = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .all(self.connection)
        .await?;
        let ids = rows.into_iter().map(|row| row.id).collect::<Vec<_>>();
        Ok(Entity::update_many()
            .col_expr(
                Column::State,
                Expr::value(OperatorActState::Cancelled.to_value()),
            )
            .col_expr(Column::DecidedByName, Expr::value(decided_by))
            .col_expr(Column::DecidedReason, Expr::value(reason))
            .col_expr(Column::DecidedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.is_in(ids))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn waiting_org_act(
        &self,
        tenant: Uuid,
        command: OperatorCommand,
        account: Option<Uuid>,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Command.eq(command.to_value()))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()));
        query = match account {
            Some(account) => query.filter(Column::AccountId.eq(account)),
            None => query.filter(Column::AccountId.is_null()),
        };
        query.one(self.connection).await
    }

    pub async fn unmarked_org_acts(&self, account: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.in_subquery(active_tenants_for_account(account)))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .filter(Column::UsedAt.is_null())
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn mark_org_act_used(
        &self,
        id: Uuid,
        now: DateTime<FixedOffset>,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::UsedAt, Expr::value(now))
            .col_expr(Column::UpdatedAt, Expr::value(now))
            .filter(Column::Id.eq(id))
            .filter(Column::State.eq(OperatorActState::Waiting.to_value()))
            .filter(Column::UsedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn actor_rows_by_ids(&self, ids: &[Uuid]) -> Result<Vec<OperatorActActorRow>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([
                Column::Id,
                Column::State,
                Column::ByName,
                Column::Reason,
                Column::DecidedByName,
                Column::DecidedReason,
            ])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_model::<OperatorActActorRow>()
            .all(self.connection)
            .await
    }

    pub async fn record_erase(
        &self,
        tenant: Uuid,
        target: Uuid,
        field: &str,
        unjournaled: &[Uuid],
    ) -> Result<Option<Model>, DbErr> {
        let pending = Recipients::find()
            .select_only()
            .column(RecipientColumn::ActId)
            .filter(Expr::col((Recipients, RecipientColumn::ActId)).equals((Entity, Column::Id)))
            .filter(RecipientColumn::State.eq("pending"))
            .into_query();
        let unfinished = Expr::col(Column::Id)
            .is_in(unjournaled.iter().copied())
            .or(Expr::exists(pending));
        let priority = Expr::case(unfinished, 0).finally(1);
        Entity::find()
            .filter(Column::Command.eq(OperatorCommand::RecordErase.to_value()))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::TargetId.eq(target))
            .filter(Column::Field.eq(field))
            .order_by_asc(Expr::expr(priority))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .one(self.connection)
            .await
    }

    pub async fn record_erase_acts_for_target(
        &self,
        target: Uuid,
        field: &str,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::Command.eq(OperatorCommand::RecordErase.to_value()))
            .filter(Column::TargetId.eq(target))
            .filter(Column::Field.eq(field))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn list_all(&self) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn reasons_for_account(
        &self,
        account_id: Uuid,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, String>, DbErr> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(Uuid, String)> = Entity::find()
            .select_only()
            .columns([Column::Id, Column::Reason])
            .filter(
                Column::AccountId.eq(account_id).or(Column::Id.in_subquery(
                    Recipients::find()
                        .select_only()
                        .column(RecipientColumn::ActId)
                        .filter(RecipientColumn::AccountId.eq(account_id))
                        .filter(RecipientColumn::ActId.is_in(ids.iter().copied()))
                        .into_query(),
                )),
            )
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(rows.into_iter().collect())
    }
}
