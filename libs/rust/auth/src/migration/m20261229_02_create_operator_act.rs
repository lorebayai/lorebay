use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::{index, length};

const EMAIL_KEY_HEX_LEN: i64 = 64;
const MAX_TEXT: i64 = 1024;
const MAX_REASON: i64 = 2048;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(operator_act_table()).await?;
        manager.create_table(recipient_table()).await?;
        create_indexes(manager).await
    }
}

fn operator_act_table() -> TableCreateStatement {
    use OperatorAct as A;
    let table = Table::create()
        .table(A::Table)
        .col(uuid(A::Id).primary_key())
        .col(text(A::Command))
        .col(uuid_null(A::AccountId))
        .col(uuid_null(A::TenantId))
        .col(text_null(A::ProofOne))
        .col(text_null(A::ProofTwo))
        .col(text(A::ByName))
        .col(text(A::Reason))
        .col(text(A::State))
        .col(text_null(A::EmailKey))
        .col(timestamp_with_time_zone_null(A::WaitStartedAt))
        .col(timestamp_with_time_zone_null(A::UsedAt))
        .col(text_null(A::DecidedByName))
        .col(text_null(A::DecidedReason))
        .col(timestamp_with_time_zone_null(A::DecidedAt))
        .col(text_null(A::MessageHash))
        .col(text_null(A::TargetKind))
        .col(uuid_null(A::TargetId))
        .col(text_null(A::Field))
        .col(uuid_null(A::LeaseId))
        .col(timestamp_with_time_zone_null(A::LeaseUntil))
        .col(timestamp_with_time_zone(A::CreatedAt))
        .col(timestamp_with_time_zone(A::UpdatedAt))
        .to_owned();
    add_operator_act_checks(add_record_checks(add_message_checks(table)))
}

fn add_operator_act_checks(mut table: TableCreateStatement) -> TableCreateStatement {
    use OperatorAct as A;
    table
        .check((
            "operator_act_command_check",
            Expr::col(A::Command).is_in([
                "account_export",
                "account_close",
                "message_send",
                "org_delete",
                "org_owner",
                "record_erase",
            ]),
        ))
        .check((
            "operator_act_state_check",
            Expr::col(A::State).is_in(["started", "done", "waiting", "finished", "cancelled"]),
        ))
        .check((
            "operator_act_email_key_check",
            Expr::col(A::EmailKey)
                .is_null()
                .or(length(A::EmailKey).eq(EMAIL_KEY_HEX_LEN)),
        ))
        .check((
            "operator_act_decided_by_name_check",
            Expr::col(A::DecidedByName)
                .is_null()
                .or(length(A::DecidedByName).between(1, MAX_TEXT)),
        ))
        .check((
            "operator_act_decided_reason_check",
            Expr::col(A::DecidedReason)
                .is_null()
                .or(length(A::DecidedReason).between(1, MAX_REASON)),
        ))
        .check((
            "operator_act_proof_one_check",
            Expr::col(A::ProofOne)
                .is_null()
                .or(length(A::ProofOne).between(1, MAX_TEXT)),
        ))
        .check((
            "operator_act_proof_two_check",
            Expr::col(A::ProofTwo)
                .is_null()
                .or(length(A::ProofTwo).between(1, MAX_TEXT)),
        ))
        .check((
            "operator_act_by_name_check",
            length(A::ByName).between(1, MAX_TEXT),
        ))
        .check((
            "operator_act_reason_check",
            length(A::Reason).between(1, MAX_REASON),
        ))
        .to_owned()
}

fn add_message_checks(mut table: TableCreateStatement) -> TableCreateStatement {
    use OperatorAct as A;
    table
        .check((
            "operator_act_account_proofs_check",
            Expr::col(A::Command)
                .is_in(["account_export", "account_close", "org_owner"])
                .and(Expr::col(A::AccountId).is_not_null())
                .and(Expr::col(A::ProofOne).is_not_null())
                .and(Expr::col(A::ProofTwo).is_not_null())
                .or(Expr::col(A::Command)
                    .is_in(["message_send", "org_delete", "record_erase"])
                    .and(Expr::col(A::AccountId).is_null())
                    .and(Expr::col(A::ProofOne).is_null())
                    .and(Expr::col(A::ProofTwo).is_null())),
        ))
        .check((
            "operator_act_message_hash_check",
            Expr::col(A::Command)
                .eq("message_send")
                .and(Expr::col(A::MessageHash).is_not_null())
                .and(length(A::MessageHash).eq(EMAIL_KEY_HEX_LEN))
                .or(Expr::col(A::Command)
                    .ne("message_send")
                    .and(Expr::col(A::MessageHash).is_null())),
        ))
        .to_owned()
}

fn add_record_checks(mut table: TableCreateStatement) -> TableCreateStatement {
    use OperatorAct as A;
    table
        .check((
            "operator_act_record_target_check",
            Expr::col(A::Command)
                .eq("record_erase")
                .and(Expr::col(A::TargetKind).is_not_null())
                .and(Expr::col(A::TargetId).is_not_null())
                .and(Expr::col(A::Field).is_not_null())
                .or(Expr::col(A::Command)
                    .ne("record_erase")
                    .and(Expr::col(A::TargetKind).is_null())
                    .and(Expr::col(A::TargetId).is_null())
                    .and(Expr::col(A::Field).is_null())),
        ))
        .to_owned()
}

async fn create_record_index(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use OperatorAct as A;
    manager
        .create_index(index(
            "operator_act_tenant_id_target_id_field_idx",
            A::Table,
            [A::TenantId, A::TargetId, A::Field],
        ))
        .await?;
    Ok(())
}

async fn create_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use OperatorAct as A;
    create_record_index(manager).await?;
    manager
        .create_index(
            Index::create()
                .name("operator_act_message_hash_key")
                .table(A::Table)
                .col(A::MessageHash)
                .unique()
                .and_where(Expr::col(A::Command).eq("message_send"))
                .to_owned(),
        )
        .await?;
    manager
        .create_index(
            Index::create()
                .name("operator_act_waiting_account_command_key")
                .table(A::Table)
                .col(A::AccountId)
                .col(A::Command)
                .unique()
                .and_where(Expr::col(A::State).eq("waiting"))
                .and_where(Expr::col(A::Command).eq("account_close"))
                .to_owned(),
        )
        .await?;
    manager
        .create_index(index(
            "operator_act_account_id_state_idx",
            A::Table,
            [A::AccountId, A::State, A::Command],
        ))
        .await?;
    manager
        .create_index(index(
            "operator_act_tenant_id_state_idx",
            A::Table,
            [A::TenantId, A::State, A::Command],
        ))
        .await?;
    manager
        .create_index(index(
            "account_identity_account_id_idx",
            AccountIdentity::Table,
            [AccountIdentity::AccountId],
        ))
        .await?;
    manager
        .create_index(index(
            "person_sign_in_account_id_idx",
            PersonSignIn::Table,
            [PersonSignIn::AccountId],
        ))
        .await?;
    Ok(())
}

#[derive(DeriveIden)]
enum OperatorAct {
    AccountId,
    ByName,
    Command,
    CreatedAt,
    DecidedAt,
    DecidedByName,
    DecidedReason,
    EmailKey,
    Field,
    Id,
    LeaseId,
    LeaseUntil,
    MessageHash,
    ProofOne,
    ProofTwo,
    Reason,
    State,
    Table,
    TargetId,
    TargetKind,
    TenantId,
    UpdatedAt,
    UsedAt,
    WaitStartedAt,
}

fn recipient_table() -> TableCreateStatement {
    use OperatorActRecipient as R;
    Table::create()
        .table(R::Table)
        .col(uuid(R::ActId))
        .col(uuid(R::AccountId))
        .col(text(R::State))
        .col(timestamp_with_time_zone(R::CreatedAt))
        .col(timestamp_with_time_zone(R::UpdatedAt))
        .primary_key(
            Index::create()
                .name("operator_act_recipient_pkey")
                .col(R::ActId)
                .col(R::AccountId),
        )
        .foreign_key(
            ForeignKey::create()
                .name("operator_act_recipient_act_id_fkey")
                .from(R::Table, R::ActId)
                .to(OperatorAct::Table, OperatorAct::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .check((
            "operator_act_recipient_state_check",
            Expr::col(R::State).is_in([
                "pending", "marked", "sent", "skipped", "accepted", "refused",
            ]),
        ))
        .to_owned()
}

#[derive(DeriveIden)]
enum OperatorActRecipient {
    AccountId,
    ActId,
    CreatedAt,
    State,
    Table,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum AccountIdentity {
    AccountId,
    Table,
}

#[derive(DeriveIden)]
enum PersonSignIn {
    AccountId,
    Table,
}
