use sea_orm::sea_query::OnConflict;
use sea_orm::{ConnectionTrait, DbErr, DeriveActiveEnum, EntityTrait, EnumIter};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::appearance::{ActiveModel, Column, Entity, Model};

#[derive(
    Clone, Copy, Debug, Default, DeriveActiveEnum, Deserialize, EnumIter, Eq, PartialEq, Serialize,
)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "lowercase")]
pub(crate) enum Theme {
    #[sea_orm(string_value = "dark")]
    Dark,
    #[default]
    #[sea_orm(string_value = "device")]
    Device,
    #[sea_orm(string_value = "light")]
    Light,
}

#[derive(
    Clone, Copy, Debug, Default, DeriveActiveEnum, Deserialize, EnumIter, Eq, PartialEq, Serialize,
)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "lowercase")]
pub(crate) enum Motion {
    #[default]
    #[sea_orm(string_value = "device")]
    Device,
    #[sea_orm(string_value = "less")]
    Less,
}

#[derive(
    Clone, Copy, Debug, Default, DeriveActiveEnum, Deserialize, EnumIter, Eq, PartialEq, Serialize,
)]
#[sea_orm(rs_type = "String", db_type = "Text")]
#[serde(rename_all = "lowercase")]
pub(crate) enum TextSize {
    #[sea_orm(string_value = "larger")]
    Larger,
    #[default]
    #[sea_orm(string_value = "standard")]
    Standard,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppearanceRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AppearanceRepository<'_, C> {
    pub async fn by_account(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn upsert(&self, model: ActiveModel) -> Result<(), DbErr> {
        Entity::insert(model)
            .on_conflict(
                OnConflict::column(Column::AccountId)
                    .update_columns([
                        Column::Theme,
                        Column::Motion,
                        Column::Text,
                        Column::UnderlineLinks,
                        Column::SingleKeyShortcuts,
                        Column::TimeZoneOffered,
                        Column::UpdatedAt,
                    ])
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_by_account(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }
}
