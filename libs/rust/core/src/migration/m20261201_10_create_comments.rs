use lorebay_types::TEXT_CEILING;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, json_binary_null, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::{Space, SpaceComment, SpaceCommentTarget};
use super::{composite_fk, index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(comment_target()).await?;
        manager.create_table(comment()).await?;
        for entry in comment_indexes() {
            manager.create_index(entry).await?;
        }
        Ok(())
    }
}

fn comment_target() -> TableCreateStatement {
    use SpaceCommentTarget as Target;

    Table::create()
        .table(Target::Table)
        .col(text(Target::RecordKind))
        .col(uuid(Target::RecordId))
        .col(uuid(Target::TenantId))
        .col(uuid(Target::SpaceId))
        .col(uuid(Target::OuterId))
        .col(big_integer(Target::NextNumber))
        .col(timestamp_with_time_zone(Target::CreatedAt))
        .col(timestamp_with_time_zone(Target::UpdatedAt))
        .primary_key(
            Index::create()
                .name("space_comment_target_pkey")
                .col(Target::RecordKind)
                .col(Target::RecordId),
        )
        .foreign_key(&mut composite_fk(
            "space_comment_target_tenant_id_space_id_fkey",
            Target::Table,
            (Target::TenantId, Target::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .check((
            "space_comment_target_next_number_check",
            Expr::col(Target::NextNumber).gte(1),
        ))
        .to_owned()
}

fn comment() -> TableCreateStatement {
    use SpaceComment as Comment;

    let mut table = Table::create()
        .table(Comment::Table)
        .col(uuid(Comment::Id).primary_key())
        .col(uuid(Comment::TenantId))
        .col(uuid(Comment::SpaceId))
        .col(text(Comment::RecordKind))
        .col(uuid(Comment::RecordId))
        .col(uuid(Comment::OuterId))
        .col(uuid_null(Comment::VersionId))
        .col(big_integer_null(Comment::VersionNumber))
        .col(big_integer(Comment::Number))
        .col(uuid_null(Comment::ThreadId))
        .col(uuid(Comment::AuthorId))
        .col(text_null(Comment::Body))
        .col(json_binary_null(Comment::Mentions))
        .col(text(Comment::State))
        .col(timestamp_with_time_zone(Comment::CreatedAt))
        .col(timestamp_with_time_zone(Comment::UpdatedAt))
        .col(timestamp_with_time_zone_null(Comment::EditedAt))
        .col(timestamp_with_time_zone_null(Comment::DeletedAt))
        .col(uuid_null(Comment::RemovedBy))
        .col(timestamp_with_time_zone_null(Comment::RemovedAt))
        .index(
            Index::create()
                .name("space_comment_record_kind_record_id_number_key")
                .unique()
                .col(Comment::RecordKind)
                .col(Comment::RecordId)
                .col(Comment::Number),
        )
        .foreign_key(&mut composite_fk(
            "space_comment_tenant_id_space_id_fkey",
            Comment::Table,
            (Comment::TenantId, Comment::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned();
    comment_checks(&mut table);
    table
}

fn comment_checks(table: &mut TableCreateStatement) {
    use SpaceComment as Comment;

    table
        .check((
            "space_comment_state_check",
            Expr::col(Comment::State).is_in(["live", "deleted", "text_removed"]),
        ))
        .check((
            "space_comment_record_kind_check",
            Expr::col(Comment::RecordKind).is_in(["entry", "file", "proposal", "result"]),
        ))
        .check((
            "space_comment_number_check",
            Expr::col(Comment::Number).gte(1),
        ))
        .check((
            "space_comment_body_check",
            length(Comment::Body).lte(TEXT_CEILING),
        ))
        .check((
            "space_comment_non_live_body_check",
            Expr::col(Comment::State)
                .eq("live")
                .or(Expr::col(Comment::Body)
                    .is_null()
                    .and(Expr::col(Comment::Mentions).is_null())),
        ))
        .check((
            "space_comment_removal_check",
            Expr::col(Comment::State)
                .eq("text_removed")
                .and(Expr::col(Comment::RemovedBy).is_not_null())
                .and(Expr::col(Comment::RemovedAt).is_not_null())
                .or(Expr::col(Comment::State)
                    .ne("text_removed")
                    .and(Expr::col(Comment::RemovedBy).is_null())
                    .and(Expr::col(Comment::RemovedAt).is_null())),
        ));
}

fn comment_indexes() -> [IndexCreateStatement; 8] {
    use {SpaceComment as Comment, SpaceCommentTarget as Target};

    [
        index(
            "space_comment_record_kind_record_id_thread_id_number_idx",
            Comment::Table,
            [
                Comment::RecordKind,
                Comment::RecordId,
                Comment::ThreadId,
                Comment::Number,
            ],
        ),
        index(
            "space_comment_tenant_id_idx",
            Comment::Table,
            [Comment::TenantId],
        ),
        index(
            "space_comment_space_id_idx",
            Comment::Table,
            [Comment::SpaceId],
        ),
        index(
            "space_comment_outer_id_idx",
            Comment::Table,
            [Comment::OuterId],
        ),
        index(
            "space_comment_version_id_idx",
            Comment::Table,
            [Comment::VersionId],
        ),
        index(
            "space_comment_target_tenant_id_idx",
            Target::Table,
            [Target::TenantId],
        ),
        index(
            "space_comment_target_space_id_idx",
            Target::Table,
            [Target::SpaceId],
        ),
        index(
            "space_comment_target_outer_id_idx",
            Target::Table,
            [Target::OuterId],
        ),
    ]
}
