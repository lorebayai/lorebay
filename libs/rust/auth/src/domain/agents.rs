use lorebay_core::{Page, PageOptions, TenantError, require_live_tenant};
use lorebay_database::Database;
use lorebay_types::{decode_cursor, encode_cursor};
use sea_orm::{DatabaseConnection, DbErr, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::access::{AccessError, lock_account_link};
use super::caller::{PersonCallerError, VerifiedCaller};
use super::encode_random_id;
use super::tenant_deletion::end_agent_sign_ins;
use crate::domain::stored::{require_stored_id, wire_time};
use crate::entity::agent_sign_in::Model;
use crate::entity::oauth_client;
use crate::repository::agent_sign_in::AgentSignInRepository;

#[derive(Debug, Error)]
pub(crate) enum AgentError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("Agent not found")]
    NotFound(String),
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl From<AccessError> for AgentError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::Database(error) => Self::Database(error),
            AccessError::Tenant(error) => Self::Tenant(error),
            AccessError::Internal(error) => Self::Database(DbErr::Custom(error.to_string())),
            AccessError::Unauthorized => Self::Database(DbErr::Custom(error.to_string())),
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Agent {
    pub name: String,
    pub client_id: String,
    pub tool_name: String,
    pub software_id: Option<String>,
    pub software_version: Option<String>,
    pub vendor_code: Option<String>,
    pub vendor_name: String,
    pub vendor_strength: String,
    pub posts: bool,
    pub posts_set_by: Option<String>,
    pub created_at: i64,
}

impl TryFrom<(Model, Option<oauth_client::Model>)> for Agent {
    type Error = DbErr;

    fn try_from((model, client): (Model, Option<oauth_client::Model>)) -> Result<Self, DbErr> {
        let client = client.ok_or_else(|| DbErr::Type("Agent OAuth client is missing".into()))?;
        Ok(Self::builder()
            .name(model.name)
            .client_id(encode_random_id(client.client_id))
            .tool_name(model.tool_name)
            .software_id(model.tool_code)
            .software_version(model.software_version)
            .vendor_code(model.vendor_code)
            .vendor_name(model.vendor_name)
            .vendor_strength(model.vendor_strength)
            .posts(model.posts)
            .posts_set_by(model.posts_source)
            .created_at(wire_time(model.created_at))
            .build())
    }
}

pub(crate) async fn list(
    database: &DatabaseConnection,
    caller: &VerifiedCaller,
    options: PageOptions,
) -> Result<Page<Agent>, AgentError> {
    let person = caller.person()?;
    let transaction = database.begin().await?;
    require_live_tenant(&transaction, &person.tenant_id).await?;
    let account_id = caller.account_id();
    let after = options
        .cursor
        .map(|cursor| {
            decode_cursor(CURSOR_VERSION, account_id, &cursor).ok_or(AgentError::InvalidCursor)
        })
        .transpose()?;
    let mut records = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .list(
            account_id,
            &person.tenant_id,
            after.as_deref(),
            options.page_size + 1,
        )
        .await?;
    let has_more = records.len() as u64 > options.page_size;
    records.truncate(options.page_size as usize);
    let next_cursor = records
        .last()
        .filter(|_| has_more)
        .map(|record| encode_cursor(CURSOR_VERSION, account_id, &record.0.name));
    transaction.commit().await?;
    Ok(Page::builder()
        .items(
            records
                .into_iter()
                .map(Agent::try_from)
                .collect::<Result<Vec<_>, _>>()?,
        )
        .next_cursor(next_cursor)
        .build())
}

pub(crate) async fn revoke(
    database: &Database,
    caller: &VerifiedCaller,
    name: &str,
) -> Result<(), AgentError> {
    let person = caller.person()?;
    let transaction = database.begin_write().await?;
    lock_account_link(
        &transaction,
        require_stored_id(caller.account_id())?,
        &person.tenant_id,
    )
    .await?;
    let sign_in = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .lock_by_name_for_update(caller.account_id(), &person.tenant_id, name)
        .await?
        .ok_or_else(|| AgentError::NotFound(name.to_owned()))?;
    end_agent_sign_ins(&transaction, &[sign_in.id]).await?;
    database.commit_write(transaction).await?;
    Ok(())
}

const CURSOR_VERSION: &str = "agents-v1";
