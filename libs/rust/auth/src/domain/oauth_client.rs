use lorebay_types::{Clock, UnixMillisError, unix_millis};
use sea_orm::{
    DatabaseConnection, DbErr, Set, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::domain::stored::stored_time;
use crate::domain::{encode_random_id, primary_key, random_uuid};
use crate::entity::oauth_client::ActiveModel;
use crate::repository::OAuthClientRepository;

#[derive(Debug, Error)]
pub(crate) enum OAuthClientError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Random(#[from] getrandom::Error),
    #[error(transparent)]
    Timestamp(#[from] UnixMillisError),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewOAuthClient {
    pub client_name: String,
    pub metadata: String,
}

pub(crate) async fn register_client(
    database: &DatabaseConnection,
    input: NewOAuthClient,
    clock: &dyn Clock,
) -> Result<String, OAuthClientError> {
    let client_id = random_uuid()?;
    let model = ActiveModel {
        id: Set(primary_key()),
        client_id: Set(client_id),
        client_name: Set(input.client_name),
        metadata: Set(input.metadata),
        created_at: Set(stored_time(unix_millis(clock.now())?)?),
        first_authorized_at: Set(None),
    };
    let transaction = database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await?;
    OAuthClientRepository::new(&transaction)
        .insert(model)
        .await?;
    transaction.commit().await?;
    Ok(encode_random_id(client_id))
}
