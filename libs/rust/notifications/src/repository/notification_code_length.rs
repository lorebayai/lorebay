use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Asterisk, Expr, ExprTrait, Func, Query};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use uuid::Uuid;

use crate::entity::notification_code::{Column as CodeColumn, Entity as CodeEntity};
use crate::entity::notification_code_length::{Column, Entity};

pub(crate) struct NotificationCodeLengthRows<'a, C> {
    connection: &'a C,
}

impl<'a, C: ConnectionTrait> NotificationCodeLengthRows<'a, C> {
    pub(crate) fn new(connection: &'a C) -> Self {
        Self { connection }
    }

    pub(crate) async fn recount(
        &self,
        accounts: impl IntoIterator<Item = Uuid>,
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let held = Query::select()
            .expr(Func::count(Expr::col(Asterisk)))
            .from(CodeEntity)
            .and_where(
                Expr::col((CodeEntity, CodeColumn::AccountId))
                    .eq(Expr::col((Entity, Column::AccountId))),
            )
            .take();
        Entity::update_many()
            .col_expr(Column::Held, held.into())
            .col_expr(Column::UpdatedAt, Expr::val(now))
            .filter(Column::AccountId.is_in(accounts))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
