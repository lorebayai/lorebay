use sea_orm::{
    DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, IsolationLevel, TransactionOptions,
    TransactionTrait,
};

pub(crate) mod account;
pub(crate) mod agent_sign_in;
pub(crate) mod device_sign_in_request;
pub(crate) mod member;
pub(crate) mod oauth_code;
pub(crate) mod person_sign_in;
pub(crate) mod refresh_token_history;

pub(crate) use oauth_client::*;

mod oauth_client;

pub(crate) async fn begin_read(
    database: &DatabaseConnection,
) -> Result<DatabaseTransaction, DbErr> {
    database
        .begin_with_options(TransactionOptions {
            isolation_level: (database.get_database_backend() == DbBackend::Postgres)
                .then_some(IsolationLevel::RepeatableRead),
            ..Default::default()
        })
        .await
}
