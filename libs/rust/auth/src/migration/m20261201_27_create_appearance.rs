use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{boolean, text, text_null, timestamp_with_time_zone, uuid};

use super::identifiers::{Account, Appearance};
use super::length;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(appearance()).await
    }
}

fn appearance() -> TableCreateStatement {
    Table::create()
        .table(Appearance::Table)
        .col(uuid(Appearance::AccountId))
        .primary_key(
            Index::create()
                .name("appearance_pkey")
                .col(Appearance::AccountId),
        )
        .col(text(Appearance::Theme))
        .check((
            "appearance_theme_check",
            Expr::col(Appearance::Theme).is_in(["dark", "device", "light"]),
        ))
        .col(text(Appearance::Motion))
        .check((
            "appearance_motion_check",
            Expr::col(Appearance::Motion).is_in(["device", "less"]),
        ))
        .col(text(Appearance::Text))
        .check((
            "appearance_text_check",
            Expr::col(Appearance::Text).is_in(["larger", "standard"]),
        ))
        .col(boolean(Appearance::UnderlineLinks))
        .col(boolean(Appearance::SingleKeyShortcuts))
        .col(text_null(Appearance::TimeZoneOffered))
        .check((
            "appearance_time_zone_offered_check",
            Expr::col(Appearance::TimeZoneOffered)
                .is_null()
                .or(length(Appearance::TimeZoneOffered).between(1, 64)),
        ))
        .col(timestamp_with_time_zone(Appearance::CreatedAt))
        .col(timestamp_with_time_zone(Appearance::UpdatedAt))
        .foreign_key(
            ForeignKey::create()
                .name("appearance_account_id_fkey")
                .from(Appearance::Table, Appearance::AccountId)
                .to(Account::Table, Account::Id),
        )
        .to_owned()
}
