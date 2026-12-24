//! The Lorebay server.

use std::sync::Arc;

use anyhow::{Error, Result};
use lorebay_core::{AuditLog, Unlimited};
use lorebay_database::HostMigrations;
use lorebay_server::{MigrationRefusal, Server, ServerCommand, ServerConfig};
use url::Url;

pub use lorebay_auth::hash_password;

/// Serves through the builder until SIGINT or SIGTERM; refuses a users file with no Server admin.
pub async fn run(config: ServerConfig, command: ServerCommand) -> Result<()> {
    anyhow::ensure!(
        config.users_file.is_none() || !config.server_admins.is_empty(),
        "This Lorebay server needs at least one Server admin in its configuration."
    );
    let consumer = Arc::new(account_stop::AccountStopConsumer::default());
    let bound_consumer = Arc::clone(&consumer);
    let mut builder = Server::builder(config.clone())
        .command(command)
        .mcp_server_name("lorebayd")
        // lorebayd sends every page through the web process, so without one it shows none.
        .serves_pages(config.web_process_url.is_some())
        .migrations(HostMigrations::of::<migration::Migrator>())
        .on_change(vec![consumer])
        .on_library(move |library| bound_consumer.bind(library))
        .users_file_accounts(Arc::new(accounts::DaemonUsersFileAccounts));
    if config.users_file.is_none() {
        builder = builder.entitlements(Arc::new(entitlements::DaemonEntitlements(Unlimited::new(
            AuditLog::from(config.audit),
        ))));
    }
    builder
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
    let guidance = if config.users_file.is_some() {
        "; the users file recreates the accounts."
    } else {
        "."
    };
    if let Some(raw) = &config.database_url
        && !raw.expose().starts_with("sqlite:")
    {
        let database = Url::parse(raw.expose())
            .ok()
            .map(|url| url.path().trim_start_matches('/').to_owned())
            .filter(|name| !name.is_empty());
        return database.map_or_else(
            || format!("The Postgres database selected by database_url was written by an earlier release. Start with an empty Postgres database{guidance}"),
            |name| format!("Postgres database {name} was written by an earlier release. Start with an empty Postgres database{guidance}"),
        );
    }
    format!(
        "The SQLite database selected by database_url was written by an earlier release. Start with an empty SQLite database{guidance}"
    )
}

mod account_stop;
mod accounts;
mod entitlements;
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits column enums in database column order"
)]
mod entity;
mod migration;
mod repository;
