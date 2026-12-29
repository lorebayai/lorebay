use std::collections::HashMap;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, DeriveActiveEnum,
    EntityTrait, EnumIter, QueryFilter, QueryOrder, QuerySelect,
};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::operator_act::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq, Serialize)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "snake_case")]
pub enum OperatorCommand {
    #[sea_orm(string_value = "account_export")]
    AccountExport,
}

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq, Serialize)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "snake_case")]
pub enum OperatorActState {
    #[sea_orm(string_value = "done")]
    Done,
    #[sea_orm(string_value = "started")]
    Started,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OperatorActRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> OperatorActRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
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
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(rows.into_iter().collect())
    }
}
