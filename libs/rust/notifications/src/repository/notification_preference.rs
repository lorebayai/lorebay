use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use uuid::Uuid;

use crate::entity::notification_preference::{ActiveModel, Column, Entity, Model};

pub(crate) struct NotificationPreferenceRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> NotificationPreferenceRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn delete(&self, account_id: Uuid, category: &str) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Category.eq(category))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub(crate) async fn find_for_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .all(self.connection)
            .await
    }

    pub(crate) async fn find_for_accounts(
        &self,
        account_ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in account_ids.chunks(900) {
            rows.extend(
                Entity::find()
                    .filter(Column::AccountId.is_in(batch.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub(crate) async fn upsert(&self, row: ActiveModel) -> Result<(), DbErr> {
        let choice = row.choice.as_ref().as_str();
        let conflict = OnConflict::columns([Column::AccountId, Column::Category])
            .update_columns([Column::Choice, Column::UpdatedAt])
            .action_and_where(Column::Choice.ne(choice))
            .to_owned();
        Entity::insert(row)
            .on_conflict(conflict)
            .try_insert()
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }
}
