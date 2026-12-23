use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, boolean, json_binary, text, timestamp_with_time_zone, uuid, uuid_null,
};

use super::identifiers::{Space, SpacePerson as Person, SpaceTenant as Tenant};
use super::{composite_fk, index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [state(), widget(), pin(), open()] {
            manager.create_table(table).await?;
        }
        for entry in [
            index(
                "home_state_account_id_idx",
                HomeState::Table,
                [HomeState::AccountId],
            ),
            index(
                "home_widget_tenant_id_home_id_idx",
                HomeWidget::Table,
                [HomeWidget::TenantId, HomeWidget::HomeId],
            ),
            index(
                "home_widget_from_space_idx",
                HomeWidget::Table,
                [HomeWidget::FromSpace],
            ),
            index(
                "home_pin_tenant_id_home_id_idx",
                HomePin::Table,
                [HomePin::TenantId, HomePin::HomeId],
            ),
            index("home_pin_space_id_idx", HomePin::Table, [HomePin::SpaceId]),
            index("home_pin_outer_id_idx", HomePin::Table, [HomePin::OuterId]),
            index(
                "home_open_tenant_id_home_id_idx",
                HomeOpen::Table,
                [HomeOpen::TenantId, HomeOpen::HomeId],
            ),
            index(
                "home_open_opened_at_idx",
                HomeOpen::Table,
                [HomeOpen::OpenedAt],
            ),
        ] {
            manager.create_index(entry).await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden, Clone, Copy)]
enum HomeState {
    AccountId,
    CreatedAt,
    Id,
    PersonId,
    Revision,
    SetupLineHidden,
    Table,
    Template,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden, Clone, Copy)]
enum HomeWidget {
    CreatedAt,
    Filters,
    FromSpace,
    HomeId,
    Id,
    Kind,
    Place,
    Size,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
enum HomePin {
    CreatedAt,
    HomeId,
    Id,
    ObjectId,
    ObjectKind,
    OuterId,
    Place,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden, Clone, Copy)]
enum HomeOpen {
    HomeId,
    Id,
    Kind,
    OpenedAt,
    Table,
    TenantId,
}

fn state() -> TableCreateStatement {
    Table::create()
        .table(HomeState::Table)
        .col(uuid(HomeState::Id).primary_key())
        .col(uuid(HomeState::TenantId))
        .col(uuid(HomeState::PersonId))
        .col(uuid(HomeState::AccountId))
        .col(big_integer(HomeState::Revision))
        .col(text(HomeState::Template))
        .check((
            "home_state_template_check",
            Expr::col(HomeState::Template).is_in([
                "balanced",
                "decide",
                "lead_goals",
                "run_agents",
                "follow_along",
            ]),
        ))
        .col(boolean(HomeState::SetupLineHidden))
        .col(timestamp_with_time_zone(HomeState::CreatedAt))
        .col(timestamp_with_time_zone(HomeState::UpdatedAt))
        .index(
            Index::create()
                .unique()
                .name("home_state_tenant_id_person_id_key")
                .col(HomeState::TenantId)
                .col(HomeState::PersonId),
        )
        .index(
            Index::create()
                .unique()
                .name("home_state_tenant_id_id_key")
                .col(HomeState::TenantId)
                .col(HomeState::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("home_state_tenant_id_fkey")
                .from(HomeState::Table, HomeState::TenantId)
                .to(Tenant::Table, Tenant::Id),
        )
        .foreign_key(&mut composite_fk(
            "home_state_tenant_id_person_id_fkey",
            HomeState::Table,
            (HomeState::TenantId, HomeState::PersonId),
            Person::Table,
            (Person::TenantId, Person::Id),
        ))
        .to_owned()
}

fn widget() -> TableCreateStatement {
    Table::create()
        .table(HomeWidget::Table)
        .col(uuid(HomeWidget::Id).primary_key())
        .col(uuid(HomeWidget::TenantId))
        .col(uuid(HomeWidget::HomeId))
        .col(big_integer(HomeWidget::Place))
        .col(text(HomeWidget::Kind))
        .check((
            "home_widget_kind_check",
            length(HomeWidget::Kind).between(1, 100),
        ))
        .col(text(HomeWidget::Size))
        .check((
            "home_widget_size_check",
            Expr::col(HomeWidget::Size).is_in(["s", "m", "l"]),
        ))
        .col(json_binary(HomeWidget::Filters))
        .col(uuid_null(HomeWidget::FromSpace))
        .col(timestamp_with_time_zone(HomeWidget::CreatedAt))
        .foreign_key(&mut composite_fk(
            "home_widget_tenant_id_home_id_fkey",
            HomeWidget::Table,
            (HomeWidget::TenantId, HomeWidget::HomeId),
            HomeState::Table,
            (HomeState::TenantId, HomeState::Id),
        ))
        .foreign_key(&mut composite_fk(
            "home_widget_tenant_id_from_space_fkey",
            HomeWidget::Table,
            (HomeWidget::TenantId, HomeWidget::FromSpace),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

fn pin() -> TableCreateStatement {
    Table::create()
        .table(HomePin::Table)
        .col(uuid(HomePin::Id).primary_key())
        .col(uuid(HomePin::TenantId))
        .col(uuid(HomePin::HomeId))
        .col(big_integer(HomePin::Place))
        .col(text(HomePin::ObjectKind))
        .check((
            "home_pin_object_kind_check",
            Expr::col(HomePin::ObjectKind).is_in(["entry", "goal"]),
        ))
        .col(uuid(HomePin::ObjectId))
        .col(uuid(HomePin::SpaceId))
        .col(uuid(HomePin::OuterId))
        .col(timestamp_with_time_zone(HomePin::CreatedAt))
        .index(
            Index::create()
                .unique()
                .name("home_pin_home_id_object_kind_object_id_key")
                .col(HomePin::HomeId)
                .col(HomePin::ObjectKind)
                .col(HomePin::ObjectId),
        )
        .foreign_key(&mut composite_fk(
            "home_pin_tenant_id_home_id_fkey",
            HomePin::Table,
            (HomePin::TenantId, HomePin::HomeId),
            HomeState::Table,
            (HomeState::TenantId, HomeState::Id),
        ))
        .foreign_key(&mut composite_fk(
            "home_pin_tenant_id_space_id_fkey",
            HomePin::Table,
            (HomePin::TenantId, HomePin::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

fn open() -> TableCreateStatement {
    Table::create()
        .table(HomeOpen::Table)
        .col(uuid(HomeOpen::Id).primary_key())
        .col(uuid(HomeOpen::TenantId))
        .col(uuid(HomeOpen::HomeId))
        .col(text(HomeOpen::Kind))
        .check((
            "home_open_kind_check",
            Expr::col(HomeOpen::Kind).is_in([
                "request",
                "goal",
                "task",
                "entry",
                "file",
                "live_view",
                "agent",
                "space",
            ]),
        ))
        .col(timestamp_with_time_zone(HomeOpen::OpenedAt))
        .foreign_key(&mut composite_fk(
            "home_open_tenant_id_home_id_fkey",
            HomeOpen::Table,
            (HomeOpen::TenantId, HomeOpen::HomeId),
            HomeState::Table,
            (HomeState::TenantId, HomeState::Id),
        ))
        .to_owned()
}
