use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{ConnectionTrait, DbErr, EntityTrait, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::sign_in_attempt_receipt::{ActiveModel, Column, Entity};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignInAttemptReceiptRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SignInAttemptReceiptRepository<'_, C> {
    /// Whether this call won the key: it is new, or was last claimed at or before `cutoff`.
    pub async fn claim(
        &self,
        key: Uuid,
        now: DateTimeWithTimeZone,
        cutoff: DateTimeWithTimeZone,
    ) -> Result<bool, DbErr> {
        let claimed = Entity::insert(ActiveModel {
            key: Set(key),
            received_at: Set(now),
        })
        .on_conflict(
            OnConflict::column(Column::Key)
                .update_column(Column::ReceivedAt)
                .action_and_where(Expr::col((Entity, Column::ReceivedAt)).lte(cutoff))
                .to_owned(),
        )
        .exec_without_returning(self.connection)
        .await?;
        Ok(claimed > 0)
    }
}
