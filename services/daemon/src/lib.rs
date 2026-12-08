//! The Lorebay server.

use std::sync::Arc;

use anyhow::{Error, Result};
use lorebay_auth::ConsentPages;
use lorebay_database::HostMigrations;
use lorebay_server::{MigrationRefusal, Server, ServerCommand, ServerConfig};
use url::Url;

use crate::pages::EmbeddedConsentPages;

pub use lorebay_auth::hash_password;

/// Prepares embedded pages and refuses incompatible bases before startup effects.
pub fn embedded_pages(config: &ServerConfig) -> Result<Arc<dyn ConsentPages>> {
    Ok(Arc::new(EmbeddedConsentPages::new(config)?))
}

/// Serves through the builder until SIGINT or SIGTERM.
pub async fn run(
    config: ServerConfig,
    command: ServerCommand,
    pages: Arc<dyn ConsentPages>,
) -> Result<()> {
    Server::builder(config.clone())
        .command(command)
        .mcp_server_name("lorebayd")
        .consent_pages(pages)
        .migrations(HostMigrations::of::<migration::Migrator>())
        .users_file_accounts(Arc::new(accounts::DaemonUsersFileAccounts))
        .jobs(worker::jobs(&config))
        .run()
        .await
        .map_err(|error| migration_failure(&config, error))
}

fn migration_failure(config: &ServerConfig, error: Error) -> Error {
    match error.downcast_ref::<MigrationRefusal>() {
        Some(MigrationRefusal::EarlierSchema) => Error::msg(earlier_schema_message(config)),
        _ => error,
    }
}

fn earlier_schema_message(config: &ServerConfig) -> String {
    if let Some(raw) = &config.database_url
        && !raw.expose().starts_with("sqlite:")
    {
        let database = Url::parse(raw.expose())
            .ok()
            .map(|url| url.path().trim_start_matches('/').to_owned())
            .filter(|name| !name.is_empty());
        return database.map_or_else(
            || "The Postgres database selected by database_url was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts.".to_owned(),
            |name| format!("Postgres database {name} was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts."),
        );
    }
    "The SQLite database selected by database_url was written by an earlier release. Start with an empty SQLite database; the users file recreates the accounts.".to_owned()
}

mod accounts;
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits column enums in database column order"
)]
mod entity;
mod migration;
mod pages;
mod repository;
mod worker;
