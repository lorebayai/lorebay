use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, json_binary, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};
use sea_orm_migration::sea_query::Cond;

use crate::domain::person_actor;

use super::identifiers::CatchUp::{self, *};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in [
            instance(),
            card(),
            change(),
            seen(),
            look(),
            position(),
            mute(),
        ] {
            manager.create_table(table).await?;
        }
        indexes(manager).await?;
        manager
            .exec_stmt(
                Query::insert()
                    .into_table(ChangeIndexInstance)
                    .columns([Number, Consumer, State, CreatedAt])
                    .values_panic([
                        1_i64.into(),
                        "catch_up".into(),
                        "live".into(),
                        Expr::current_timestamp(),
                    ])
                    .to_owned(),
            )
            .await
    }
}

fn instance() -> TableCreateStatement {
    Table::create()
        .table(ChangeIndexInstance)
        .col(big_integer(Number).primary_key())
        .col(text(Consumer).unique_key())
        .col(text(State))
        .check(Expr::col(State).is_in(["building", "live", "retired"]))
        .col(big_integer(NextWriteOrder).default(0))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(timestamp_with_time_zone_null(SwitchedAt))
        .to_owned()
}

fn card() -> TableCreateStatement {
    Table::create()
        .table(ChangeCard)
        .col(big_integer(InstanceNumber))
        .col(uuid(Id))
        .primary_key(
            Index::create()
                .name("change_card_pkey")
                .col(InstanceNumber)
                .col(Id),
        )
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(text(AnchorKind))
        .check(Expr::col(AnchorKind).is_in(["goal", "task", "space"]))
        .col(uuid(AnchorId))
        .col(timestamp_with_time_zone(FirstAt))
        .col(timestamp_with_time_zone(LastAt))
        .col(uuid_null(MergedInto))
        .to_owned()
}

fn change() -> TableCreateStatement {
    Table::create()
        .table(IndexedChange)
        .col(big_integer(InstanceNumber))
        .col(uuid(ChangeId))
        .primary_key(
            Index::create()
                .name("indexed_change_pkey")
                .col(InstanceNumber)
                .col(ChangeId),
        )
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(text(Kind))
        .col(text(Subkind))
        .col(json_binary(CatchUp::Values))
        .col(uuid_null(GoalId))
        .col(uuid_null(TaskId))
        .col(text(RecordKind))
        .col(uuid(RecordId))
        .col(uuid_null(VersionId))
        .col(big_integer_null(VersionNumber))
        .col(text_null(OutermostKind))
        .col(uuid_null(OutermostId))
        .col(text(ObjectKind))
        .col(uuid(ObjectId))
        .col(uuid_null(RequestId))
        .col(text_null(ActorKind))
        .col(uuid_null(ActorPersonId))
        .col(uuid_null(ActorAgentId))
        .col(timestamp_with_time_zone(EventTime))
        .col(uuid(CardId))
        .col(big_integer(WriteOrder))
        .to_owned()
}

fn seen() -> TableCreateStatement {
    Table::create()
        .table(SeenChange)
        .col(uuid(TenantId))
        .col(uuid(PersonId))
        .col(uuid(AccountId))
        .col(uuid(ChangeId))
        .col(uuid(SpaceId))
        .col(timestamp_with_time_zone(EventTime))
        .col(timestamp_with_time_zone(SeenAt))
        .primary_key(
            Index::create()
                .name("seen_change_pkey")
                .col(TenantId)
                .col(PersonId)
                .col(ChangeId),
        )
        .to_owned()
}

fn look() -> TableCreateStatement {
    Table::create()
        .table(LastLook)
        .col(uuid(TenantId))
        .col(uuid(PersonId))
        .col(uuid(AccountId))
        .col(uuid(ObjectId))
        .col(uuid(SpaceId))
        .col(uuid(OutermostId))
        .col(timestamp_with_time_zone(LookedAt))
        .primary_key(
            Index::create()
                .name("last_look_pkey")
                .col(TenantId)
                .col(PersonId)
                .col(ObjectId),
        )
        .to_owned()
}

fn position() -> TableCreateStatement {
    Table::create()
        .table(SeenPosition)
        .col(uuid(Id).primary_key())
        .col(uuid(PositionId))
        .col(uuid_null(AccountId))
        .col(uuid(TenantId))
        .col(uuid_null(SpaceId))
        .col(uuid_null(Examined))
        .col(timestamp_with_time_zone(CreatedAt))
        .col(json_binary(Changes))
        .to_owned()
}

fn mute() -> TableCreateStatement {
    Table::create()
        .table(Mute)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(PersonId))
        .col(uuid(AccountId))
        .col(uuid_null(AgentId))
        .col(uuid_null(GoalId))
        .col(uuid_null(SpaceId))
        .col(timestamp_with_time_zone(CreatedAt))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(AgentId).is_not_null())
                        .add(Expr::col(GoalId).is_null())
                        .add(Expr::col(SpaceId).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(AgentId).is_null())
                        .add(Expr::col(GoalId).is_not_null())
                        .add(Expr::col(SpaceId).is_not_null()),
                ),
        )
        .to_owned()
}

type IndexColumns = (&'static str, &'static [CatchUp]);
const INDEXES: &[(CatchUp, &[IndexColumns])] = &[
    (
        SeenPosition,
        &[
            ("position", &[PositionId, Id]),
            ("account", &[AccountId, TenantId, PositionId, Id]),
            ("tenant", &[TenantId, PositionId, Id]),
            ("space", &[SpaceId, TenantId, PositionId, Id]),
            ("created_at", &[CreatedAt]),
        ],
    ),
    (
        ChangeCard,
        &[
            (
                "anchor",
                &[InstanceNumber, TenantId, AnchorKind, AnchorId, FirstAt],
            ),
            ("merge", &[InstanceNumber, MergedInto]),
        ],
    ),
    (
        IndexedChange,
        &[
            ("card", &[InstanceNumber, CardId, EventTime, ChangeId]),
            (
                "object",
                &[InstanceNumber, TenantId, SpaceId, ObjectId, EventTime],
            ),
            (
                "task",
                &[InstanceNumber, TenantId, SpaceId, TaskId, EventTime],
            ),
            (
                "goal",
                &[InstanceNumber, TenantId, SpaceId, GoalId, EventTime],
            ),
            ("request", &[InstanceNumber, TenantId, RequestId, EventTime]),
            ("record", &[RecordId, InstanceNumber, ChangeId]),
            ("outermost", &[OutermostId, InstanceNumber, ChangeId]),
            ("version", &[VersionId, InstanceNumber, ChangeId]),
            ("space", &[SpaceId, InstanceNumber, ChangeId]),
            ("tenant_purge", &[TenantId, InstanceNumber, ChangeId]),
        ],
    ),
    (
        SeenChange,
        &[
            ("change", &[ChangeId, TenantId, PersonId]),
            ("account", &[AccountId, TenantId, PersonId, ChangeId]),
            ("event_time", &[EventTime]),
            ("space", &[TenantId, SpaceId, PersonId, EventTime]),
            ("space_purge", &[SpaceId, ChangeId, TenantId, PersonId]),
        ],
    ),
    (
        LastLook,
        &[
            ("object", &[ObjectId, TenantId, PersonId]),
            ("outermost", &[OutermostId, ObjectId, TenantId, PersonId]),
            ("account", &[AccountId, TenantId, PersonId, ObjectId]),
            ("space", &[TenantId, SpaceId, PersonId, ObjectId]),
            ("space_purge", &[SpaceId, ObjectId, TenantId, PersonId]),
            ("looked_at", &[LookedAt]),
        ],
    ),
    (
        Mute,
        &[
            ("account", &[AccountId, TenantId, PersonId, Id]),
            ("tenant", &[TenantId, PersonId, Id]),
            ("space", &[SpaceId, TenantId, PersonId, Id]),
            ("agent_purge", &[AgentId, TenantId, PersonId, Id]),
            ("goal_purge", &[GoalId, TenantId, PersonId, Id]),
        ],
    ),
];

async fn indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for &(table, indexes) in INDEXES {
        for (index, columns) in indexes {
            manager
                .create_index(super::index(
                    &format!("{}_{index}_idx", table.unquoted()),
                    table,
                    columns.iter().copied(),
                ))
                .await?;
        }
    }
    for (table, time, id) in [
        (ChangeCard, LastAt, Id),
        (IndexedChange, EventTime, ChangeId),
    ] {
        let index = super::index(
            &format!("{}_space_time_idx", table.unquoted()),
            table,
            [InstanceNumber, TenantId, SpaceId],
        )
        .col((time, IndexOrder::Desc))
        .col((id, IndexOrder::Desc))
        .to_owned();
        manager.create_index(index).await?;
    }
    let attribution = person_actor(Expr::col(ActorKind), Expr::col(ActorPersonId));
    let scope = [InstanceNumber, TenantId, SpaceId];
    let mut people = super::index(
        "indexed_change_space_person_actor_idx",
        IndexedChange,
        scope,
    );
    people.col(ActorPersonId).cond_where(attribution.clone());
    let mut other = super::index("indexed_change_space_other_actor_idx", IndexedChange, scope);
    other.cond_where(attribution.not());
    for mut index in [people, other] {
        index.col(RecordKind).col(RecordId).col(EventTime);
        manager.create_index(index).await?;
    }
    let mut agent_key = super::index("mute_agent_key", Mute, [TenantId, PersonId, AgentId]);
    agent_key
        .unique()
        .cond_where(Expr::col(AgentId).is_not_null());
    manager.create_index(agent_key).await?;
    let mut goal_key = super::index("mute_goal_key", Mute, [TenantId, PersonId, GoalId]);
    goal_key
        .unique()
        .cond_where(Expr::col(GoalId).is_not_null());
    manager.create_index(goal_key).await?;
    let mut person_created = super::index("mute_person_created_idx", Mute, [TenantId, PersonId]);
    person_created
        .col((CreatedAt, IndexOrder::Desc))
        .col((Id, IndexOrder::Desc));
    manager.create_index(person_created).await?;
    Ok(())
}
