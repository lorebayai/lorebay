use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{text, timestamp_with_time_zone, uuid};

use super::{index, length};

const MAX_TEXT: i64 = 1024;
const MAX_REASON: i64 = 2048;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        use OperatorAct as A;
        manager
            .create_table(
                Table::create()
                    .table(A::Table)
                    .col(uuid(A::Id).primary_key())
                    .col(text(A::Command))
                    .col(uuid(A::AccountId))
                    .col(text(A::ProofOne))
                    .col(text(A::ProofTwo))
                    .col(text(A::ByName))
                    .col(text(A::Reason))
                    .col(text(A::State))
                    .col(timestamp_with_time_zone(A::CreatedAt))
                    .col(timestamp_with_time_zone(A::UpdatedAt))
                    .check((
                        "operator_act_command_check",
                        Expr::col(A::Command).is_in(["account_export"]),
                    ))
                    .check((
                        "operator_act_state_check",
                        Expr::col(A::State).is_in(["started", "done"]),
                    ))
                    .check((
                        "operator_act_proof_one_check",
                        length(A::ProofOne).between(1, MAX_TEXT),
                    ))
                    .check((
                        "operator_act_proof_two_check",
                        length(A::ProofTwo).between(1, MAX_TEXT),
                    ))
                    .check((
                        "operator_act_by_name_check",
                        length(A::ByName).between(1, MAX_TEXT),
                    ))
                    .check((
                        "operator_act_reason_check",
                        length(A::Reason).between(1, MAX_REASON),
                    ))
                    .to_owned(),
            )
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
}

#[derive(DeriveIden)]
enum OperatorAct {
    AccountId,
    ByName,
    Command,
    CreatedAt,
    Id,
    ProofOne,
    ProofTwo,
    Reason,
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
