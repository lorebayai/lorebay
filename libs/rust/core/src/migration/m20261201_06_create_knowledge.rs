use lorebay_types::{INDEXED_LINE_CEILING, TEXT_CEILING};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, date, date_null, integer, text, text_null, text_uniq,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};
use sea_orm_migration::sea_orm::DbBackend;

use super::identifiers::*;
use super::{composite_fk, index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(knowledge(manager.get_database_backend()))
            .await?;
        manager.create_table(knowledge_mark()).await?;
        manager.create_index(knowledge_mark_index()).await?;
        manager.create_table(knowledge_mark_outcome()).await?;
        manager.create_index(knowledge_mark_outcome_index()).await?;
        manager.create_table(knowledge_read()).await?;
        manager.create_index(knowledge_read_space_index()).await?;
        manager.create_table(task_knowledge()).await?;
        manager.create_table(personal_context()).await?;
        for definition in personal_context_indexes() {
            manager.create_index(definition).await?;
        }
        manager.create_table(personal_context_proposal()).await?;
        for definition in personal_context_proposal_indexes() {
            manager.create_index(definition).await?;
        }
        Ok(())
    }
}

fn knowledge(backend: DbBackend) -> TableCreateStatement {
    let mut path_key = text_null(SpaceKnowledge::PathKey);
    if backend == DbBackend::Postgres {
        path_key.extra("COLLATE \"C\"");
    }
    let mut table = Table::create()
        .table(SpaceKnowledge::Table)
        .col(uuid(SpaceKnowledge::Id).primary_key())
        .col(uuid(SpaceKnowledge::TenantId))
        .col(uuid(SpaceKnowledge::SpaceId))
        .col(big_integer(SpaceKnowledge::Number))
        .col(text_uniq(SpaceKnowledge::LinkToken))
        .col(text(SpaceKnowledge::Path))
        .col(text_null(SpaceKnowledge::DisplayName))
        .col(text_null(SpaceKnowledge::DerivedDisplayName))
        .col(text(SpaceKnowledge::NameFolded).default(""))
        .col(text_null(SpaceKnowledge::TextFolded))
        .col(path_key)
        .col(big_integer_null(SpaceKnowledge::LatestVersion))
        .col(date_null(SpaceKnowledge::ReviewDate))
        .col(big_integer_null(SpaceKnowledge::ReviewDateVersion))
        .col(uuid_null(SpaceKnowledge::ReviewDateId))
        .col(boolean(SpaceKnowledge::Rule).default(false))
        .col(timestamp_with_time_zone_null(SpaceKnowledge::DeletedAt))
        .col(timestamp_with_time_zone(SpaceKnowledge::CreatedAt))
        .col(timestamp_with_time_zone(SpaceKnowledge::UpdatedAt))
        .index(
            Index::create()
                .name("space_knowledge_tenant_id_id_key")
                .unique()
                .col(SpaceKnowledge::TenantId)
                .col(SpaceKnowledge::Id),
        )
        .index(
            Index::create()
                .name("space_knowledge_tenant_id_space_id_id_key")
                .unique()
                .col(SpaceKnowledge::TenantId)
                .col(SpaceKnowledge::SpaceId)
                .col(SpaceKnowledge::Id),
        )
        .index(
            Index::create()
                .name("space_knowledge_space_number")
                .unique()
                .col(SpaceKnowledge::SpaceId)
                .col(SpaceKnowledge::Number),
        )
        .index(
            Index::create()
                .name("space_knowledge_space_path_key")
                .unique()
                .col(SpaceKnowledge::SpaceId)
                .col(SpaceKnowledge::PathKey),
        )
        .to_owned();
    knowledge_checks_and_keys(&mut table);
    knowledge_text_checks(&mut table);
    table
}

fn knowledge_mark() -> TableCreateStatement {
    use SpaceKnowledgeMark as M;
    Table::create()
        .table(M::Table)
        .col(uuid(M::Id).primary_key())
        .col(uuid(M::TenantId))
        .col(uuid(M::SpaceId))
        .col(uuid(M::KnowledgeId))
        .col(big_integer(M::Version))
        .col(uuid(M::MarkedBy))
        .col(boolean(M::OwnParty).default(false))
        .col(date_null(M::ReviewDate))
        .col(uuid_null(M::ReviewDateId))
        .col(boolean(M::ClearedReviewDate).default(false))
        .col(boolean(M::ClearedChanged).default(false))
        .col(timestamp_with_time_zone(M::CreatedAt))
        .check((
            "space_knowledge_mark_version_check",
            Expr::col(M::Version).gte(1),
        ))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(M::ReviewDate).is_null())
                        .add(Expr::col(M::ReviewDateId).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(M::ReviewDate).is_not_null())
                        .add(Expr::col(M::ReviewDateId).is_not_null()),
                ),
        )
        .foreign_key(&mut composite_fk(
            "space_knowledge_mark_tenant_id_space_id_knowledge_id_fkey",
            M::Table,
            (M::TenantId, M::SpaceId, M::KnowledgeId),
            SpaceKnowledge::Table,
            (
                SpaceKnowledge::TenantId,
                SpaceKnowledge::SpaceId,
                SpaceKnowledge::Id,
            ),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_mark_tenant_id_marked_by_fkey",
            M::Table,
            (M::TenantId, M::MarkedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

fn knowledge_mark_index() -> IndexCreateStatement {
    use SpaceKnowledgeMark as M;
    index(
        "space_knowledge_mark_tenant_id_knowledge_id_version_idx",
        M::Table,
        [M::TenantId, M::KnowledgeId, M::Version, M::CreatedAt],
    )
}

fn knowledge_mark_outcome() -> TableCreateStatement {
    use SpaceKnowledgeMarkOutcome as O;
    Table::create()
        .table(O::Table)
        .col(uuid(O::Id).primary_key())
        .col(uuid(O::TenantId))
        .col(uuid(O::SpaceId))
        .col(uuid(O::RunId))
        .col(integer(O::Position))
        .col(uuid_null(O::EntryId))
        .col(uuid_null(O::MarkId))
        .col(text_null(O::RefusalCode))
        .col(timestamp_with_time_zone(O::CreatedAt))
        .check((
            "space_knowledge_mark_outcome_position_check",
            Expr::col(O::Position).gte(0),
        ))
        .check((
            "space_knowledge_mark_outcome_refusal_code_check",
            Expr::col(O::RefusalCode)
                .is_null()
                .or(length(O::RefusalCode).between(1, INDEXED_LINE_CEILING)),
        ))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(O::MarkId).is_not_null())
                        .add(Expr::col(O::RefusalCode).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(O::MarkId).is_null())
                        .add(Expr::col(O::RefusalCode).is_not_null()),
                ),
        )
        .foreign_key(&mut composite_fk(
            "space_knowledge_mark_outcome_tenant_id_space_id_fkey",
            O::Table,
            (O::TenantId, O::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

fn knowledge_mark_outcome_index() -> IndexCreateStatement {
    use SpaceKnowledgeMarkOutcome as O;
    index(
        "space_knowledge_mark_outcome_tenant_id_run_id_position_idx",
        O::Table,
        [O::TenantId, O::RunId, O::Position],
    )
}

fn knowledge_read() -> TableCreateStatement {
    use SpaceKnowledgeRead as R;
    Table::create()
        .table(R::Table)
        .col(uuid(R::TenantId))
        .col(uuid(R::SpaceId))
        .col(uuid(R::KnowledgeId))
        .col(date(R::Day))
        .col(uuid(R::ReaderId))
        .col(uuid(R::TaskKey))
        .col(boolean(R::ByAgent).default(false))
        .col(timestamp_with_time_zone(R::CreatedAt))
        .primary_key(
            Index::create()
                .name("space_knowledge_read_pkey")
                .col(R::TenantId)
                .col(R::KnowledgeId)
                .col(R::Day)
                .col(R::ReaderId)
                .col(R::TaskKey),
        )
        .foreign_key(&mut composite_fk(
            "space_knowledge_read_tenant_id_space_id_knowledge_id_fkey",
            R::Table,
            (R::TenantId, R::SpaceId, R::KnowledgeId),
            SpaceKnowledge::Table,
            (
                SpaceKnowledge::TenantId,
                SpaceKnowledge::SpaceId,
                SpaceKnowledge::Id,
            ),
        ))
        .to_owned()
}

fn knowledge_read_space_index() -> IndexCreateStatement {
    use SpaceKnowledgeRead as R;
    index(
        "space_knowledge_read_tenant_id_space_id_idx",
        R::Table,
        [R::TenantId, R::SpaceId],
    )
}

fn task_knowledge() -> TableCreateStatement {
    use SpaceTaskKnowledge as L;
    Table::create()
        .table(L::Table)
        .col(uuid(L::TenantId))
        .col(uuid(L::SpaceId))
        .col(uuid(L::TaskId))
        .col(uuid(L::KnowledgeId))
        .col(big_integer(L::Position))
        .col(timestamp_with_time_zone(L::CreatedAt))
        .primary_key(
            Index::create()
                .name("space_task_knowledge_pkey")
                .col(L::TenantId)
                .col(L::TaskId)
                .col(L::KnowledgeId),
        )
        .foreign_key(&mut composite_fk(
            "space_task_knowledge_tenant_id_space_id_task_id_fkey",
            L::Table,
            (L::TenantId, L::SpaceId, L::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_knowledge_tenant_id_space_id_knowledge_id_fkey",
            L::Table,
            (L::TenantId, L::SpaceId, L::KnowledgeId),
            SpaceKnowledge::Table,
            (
                SpaceKnowledge::TenantId,
                SpaceKnowledge::SpaceId,
                SpaceKnowledge::Id,
            ),
        ))
        .to_owned()
}

fn knowledge_checks_and_keys(table: &mut TableCreateStatement) {
    table
        .check(
            Cond::any()
                .add(Expr::col(SpaceKnowledge::LatestVersion).is_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledge::LatestVersion).gte(1))
                        .add(Expr::col(SpaceKnowledge::PathKey).is_not_null()),
                ),
        )
        .check(
            Cond::any()
                .add(Expr::col(SpaceKnowledge::PathKey).is_not_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledge::LatestVersion).is_null())
                        .add(Expr::col(SpaceKnowledge::DeletedAt).is_not_null()),
                ),
        )
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledge::ReviewDate).is_null())
                        .add(Expr::col(SpaceKnowledge::ReviewDateVersion).is_null())
                        .add(Expr::col(SpaceKnowledge::ReviewDateId).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledge::ReviewDate).is_not_null())
                        .add(Expr::col(SpaceKnowledge::ReviewDateVersion).is_not_null())
                        .add(Expr::col(SpaceKnowledge::ReviewDateVersion).gte(1))
                        .add(Expr::col(SpaceKnowledge::ReviewDateId).is_not_null()),
                ),
        )
        .foreign_key(&mut composite_fk(
            "space_knowledge_tenant_id_space_id_fkey",
            SpaceKnowledge::Table,
            (SpaceKnowledge::TenantId, SpaceKnowledge::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ));
}

fn knowledge_text_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_link_token_check",
            length(SpaceKnowledge::LinkToken).eq(8),
        ))
        .check((
            "space_knowledge_path_check",
            length(SpaceKnowledge::Path).between(1, INDEXED_LINE_CEILING),
        ))
        .check((
            "space_knowledge_display_name_check",
            Expr::col(SpaceKnowledge::DisplayName)
                .is_null()
                .or(length(SpaceKnowledge::DisplayName).between(1, INDEXED_LINE_CEILING)),
        ))
        .check((
            "space_knowledge_derived_display_name_check",
            Expr::col(SpaceKnowledge::DerivedDisplayName)
                .is_null()
                .or(length(SpaceKnowledge::DerivedDisplayName).between(1, INDEXED_LINE_CEILING)),
        ));
}

fn personal_context() -> TableCreateStatement {
    use SpacePersonalContext as P;
    Table::create()
        .table(P::Table)
        .col(uuid(P::Id).primary_key())
        .col(uuid(P::TenantId))
        .col(uuid(P::SpaceId))
        .col(uuid(P::PersonId))
        .col(uuid(P::ContextOwner))
        .col(uuid(P::Revision))
        .col(text(P::Text))
        .col(uuid_null(P::WriterAgentId))
        .col(uuid_null(P::ApprovedByPersonId))
        .col(timestamp_with_time_zone(P::CreatedAt))
        .col(timestamp_with_time_zone(P::UpdatedAt))
        .check((
            "space_personal_context_text_check",
            length(P::Text).between(1, TEXT_CEILING),
        ))
        .index(
            Index::create()
                .name("space_personal_context_tenant_id_space_id_person_id_key")
                .unique()
                .col(P::TenantId)
                .col(P::SpaceId)
                .col(P::PersonId),
        )
        .index(
            Index::create()
                .name("space_personal_context_tenant_id_id_key")
                .unique()
                .col(P::TenantId)
                .col(P::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_personal_context_tenant_id_space_id_fkey",
            P::Table,
            (P::TenantId, P::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_personal_context_tenant_id_person_id_fkey",
            P::Table,
            (P::TenantId, P::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_personal_context_tenant_id_approved_by_person_id_fkey",
            P::Table,
            (P::TenantId, P::ApprovedByPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

fn personal_context_indexes() -> [IndexCreateStatement; 3] {
    use SpacePersonalContext as P;
    [
        index(
            "space_personal_context_tenant_id_context_owner_id_idx",
            P::Table,
            [P::TenantId, P::ContextOwner, P::Id],
        ),
        index(
            "space_personal_context_tenant_id_revision_id_idx",
            P::Table,
            [P::TenantId, P::Revision, P::Id],
        ),
        index(
            "space_personal_context_tenant_id_space_id_id_idx",
            P::Table,
            [P::TenantId, P::SpaceId, P::Id],
        ),
    ]
}

fn personal_context_proposal() -> TableCreateStatement {
    use SpacePersonalContextProposal as P;
    Table::create()
        .table(P::Table)
        .col(uuid(P::Id).primary_key())
        .col(uuid(P::TenantId))
        .col(uuid(P::SpaceId))
        .col(uuid(P::PersonId))
        .col(uuid(P::ContextOwner))
        .col(uuid(P::Revision))
        .col(text(P::Text))
        .col(uuid(P::WriterAgentId))
        .col(timestamp_with_time_zone(P::CreatedAt))
        .check((
            "space_personal_context_proposal_text_check",
            length(P::Text).between(1, TEXT_CEILING),
        ))
        .index(
            Index::create()
                .name("space_personal_context_proposal_tenant_space_person_rev_key")
                .unique()
                .col(P::TenantId)
                .col(P::SpaceId)
                .col(P::PersonId)
                .col(P::Revision),
        )
        .index(
            Index::create()
                .name("space_personal_context_proposal_tenant_id_id_key")
                .unique()
                .col(P::TenantId)
                .col(P::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_personal_context_proposal_tenant_id_space_id_fkey",
            P::Table,
            (P::TenantId, P::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_personal_context_proposal_tenant_id_person_id_fkey",
            P::Table,
            (P::TenantId, P::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

fn personal_context_proposal_indexes() -> [IndexCreateStatement; 3] {
    use SpacePersonalContextProposal as P;
    [
        index(
            "space_personal_context_proposal_tenant_id_context_owner_id_idx",
            P::Table,
            [P::TenantId, P::ContextOwner, P::Id],
        ),
        index(
            "space_personal_context_proposal_tenant_id_revision_id_idx",
            P::Table,
            [P::TenantId, P::Revision, P::Id],
        ),
        index(
            "space_personal_context_proposal_tenant_id_space_id_id_idx",
            P::Table,
            [P::TenantId, P::SpaceId, P::Id],
        ),
    ]
}
