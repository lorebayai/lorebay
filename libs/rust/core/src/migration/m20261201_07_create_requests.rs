use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::*;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(person_request()).await?;
        manager.create_table(knowledge_version()).await?;
        manager
            .create_index(index(
                "space_person_request_space_status",
                SpacePersonRequest::Table,
                [
                    SpacePersonRequest::SpaceId,
                    SpacePersonRequest::Status,
                    SpacePersonRequest::CreatedAt,
                ],
            ))
            .await?;
        manager
            .create_index(index(
                "space_person_request_knowledge",
                SpacePersonRequest::Table,
                [SpacePersonRequest::KnowledgeId],
            ))
            .await?;
        Ok(())
    }
}

fn person_request() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpacePersonRequest::Table)
        .col(uuid(SpacePersonRequest::Id).primary_key())
        .col(uuid(SpacePersonRequest::SpaceId))
        .col(big_integer(SpacePersonRequest::Number))
        .col(text(SpacePersonRequest::Action))
        .col(uuid_null(SpacePersonRequest::KnowledgeId))
        .col(big_integer_null(SpacePersonRequest::BaseVersion))
        .col(text_null(SpacePersonRequest::BaseName))
        .col(big_integer(SpacePersonRequest::Revision).default(1))
        .col(text_null(SpacePersonRequest::ReviserAgentName))
        .col(uuid_null(SpacePersonRequest::RevisedBy))
        .col(timestamp_with_time_zone_null(SpacePersonRequest::RevisedAt))
        .col(text_null(SpacePersonRequest::NewName))
        .col(text_null(SpacePersonRequest::NewSummary))
        .col(text_null(SpacePersonRequest::NewContent))
        .col(uuid(SpacePersonRequest::RequestedBy))
        .col(text_null(SpacePersonRequest::RequesterAgentName))
        .col(uuid_null(SpacePersonRequest::FromTaskId))
        .col(text(SpacePersonRequest::Status))
        .col(uuid_null(SpacePersonRequest::DecidedBy))
        .col(timestamp_with_time_zone_null(SpacePersonRequest::DecidedAt))
        .col(text_null(SpacePersonRequest::RejectReason))
        .col(timestamp_with_time_zone(SpacePersonRequest::CreatedAt))
        .index(
            Index::create()
                .name("space_person_request_space_number")
                .unique()
                .col(SpacePersonRequest::SpaceId)
                .col(SpacePersonRequest::Number),
        )
        .to_owned();
    person_request_checks(&mut table);
    person_request_foreign_keys(&mut table);
    table
}

fn person_request_checks(table: &mut TableCreateStatement) {
    table
        .check(Expr::col(SpacePersonRequest::Action).is_in(["create", "change", "delete"]))
        .check(Expr::col(SpacePersonRequest::Status).is_in(["pending", "approved", "rejected"]))
        .check(person_request_action())
        .check(Expr::col(SpacePersonRequest::Revision).gte(1))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::Status).eq("pending"))
                        .add(Expr::col(SpacePersonRequest::DecidedBy).is_null())
                        .add(Expr::col(SpacePersonRequest::DecidedAt).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::Status).ne("pending"))
                        .add(Expr::col(SpacePersonRequest::DecidedBy).is_not_null())
                        .add(Expr::col(SpacePersonRequest::DecidedAt).is_not_null()),
                ),
        )
        .check(
            Cond::any()
                .add(Expr::col(SpacePersonRequest::Status).ne("rejected"))
                .add(Expr::col(SpacePersonRequest::RejectReason).is_not_null()),
        );
}

fn person_request_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(
            ForeignKey::create()
                .from(SpacePersonRequest::Table, SpacePersonRequest::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpacePersonRequest::Table, SpacePersonRequest::KnowledgeId)
                .to(SpaceKnowledge::Table, SpaceKnowledge::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpacePersonRequest::Table, SpacePersonRequest::FromTaskId)
                .to(SpaceTask::Table, SpaceTask::Id)
                .on_delete(ForeignKeyAction::SetNull),
        );
}

fn person_request_action() -> Condition {
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Action).eq("create"))
                .add(Expr::col(SpacePersonRequest::BaseVersion).is_null())
                .add(Expr::col(SpacePersonRequest::BaseName).is_null())
                .add(Expr::col(SpacePersonRequest::NewName).is_not_null())
                .add(Expr::col(SpacePersonRequest::NewSummary).is_not_null())
                .add(Expr::col(SpacePersonRequest::NewContent).is_not_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Action).eq("change"))
                .add(Expr::col(SpacePersonRequest::KnowledgeId).is_not_null())
                .add(Expr::col(SpacePersonRequest::BaseVersion).is_not_null())
                .add(Expr::col(SpacePersonRequest::BaseName).is_not_null())
                .add(
                    Cond::any()
                        .add(Expr::col(SpacePersonRequest::NewName).is_not_null())
                        .add(Expr::col(SpacePersonRequest::NewSummary).is_not_null())
                        .add(Expr::col(SpacePersonRequest::NewContent).is_not_null()),
                ),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Action).eq("delete"))
                .add(Expr::col(SpacePersonRequest::KnowledgeId).is_not_null())
                .add(Expr::col(SpacePersonRequest::BaseVersion).is_not_null())
                .add(Expr::col(SpacePersonRequest::BaseName).is_not_null())
                .add(Expr::col(SpacePersonRequest::NewName).is_null())
                .add(Expr::col(SpacePersonRequest::NewSummary).is_null())
                .add(Expr::col(SpacePersonRequest::NewContent).is_null()),
        )
}

fn knowledge_version() -> TableCreateStatement {
    Table::create()
        .table(SpaceKnowledgeVersion::Table)
        .col(uuid(SpaceKnowledgeVersion::Id).primary_key())
        .col(uuid(SpaceKnowledgeVersion::KnowledgeId))
        .col(big_integer(SpaceKnowledgeVersion::Version))
        .col(text(SpaceKnowledgeVersion::Kind))
        .col(text_null(SpaceKnowledgeVersion::Content))
        .col(text_null(SpaceKnowledgeVersion::Summary))
        .col(uuid(SpaceKnowledgeVersion::AppliedBy))
        .col(uuid_null(SpaceKnowledgeVersion::PersonRequestId))
        .col(timestamp_with_time_zone(SpaceKnowledgeVersion::CreatedAt))
        .index(
            Index::create()
                .name("space_knowledge_version_knowledge_version")
                .unique()
                .col(SpaceKnowledgeVersion::KnowledgeId)
                .col(SpaceKnowledgeVersion::Version),
        )
        .check(Expr::col(SpaceKnowledgeVersion::Kind).is_in(["content", "deletion"]))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("content"))
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_not_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_not_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("deletion"))
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_null()),
                ),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeVersion::Table,
                    SpaceKnowledgeVersion::KnowledgeId,
                )
                .to(SpaceKnowledge::Table, SpaceKnowledge::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeVersion::Table,
                    SpaceKnowledgeVersion::PersonRequestId,
                )
                .to(SpacePersonRequest::Table, SpacePersonRequest::Id),
        )
        .to_owned()
}
