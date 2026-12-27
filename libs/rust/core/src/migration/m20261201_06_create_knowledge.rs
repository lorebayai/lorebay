use lorebay_types::{INDEXED_LINE_CEILING, TEXT_CEILING};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, text, text_null, text_uniq, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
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
