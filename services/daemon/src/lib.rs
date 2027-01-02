//! The Lorebay server.

use std::sync::Arc;

use anyhow::{Error, Result};
use lorebay_core::{AuditLog, Unlimited};
use lorebay_database::HostMigrations;
use lorebay_server::{MigrationRefusal, Server, ServerBuilder, ServerCommand, ServerConfig};
use url::Url;

pub use lorebay_auth::hash_password;

fn server_builder(config: ServerConfig) -> Result<ServerBuilder> {
    anyhow::ensure!(
        !config.org.bootstrap || !config.server_admins.is_empty(),
        "This Lorebay server needs at least one Server admin in its configuration."
    );
    let reach = config.reach;
    let serves_pages = config.web_process_url.is_some();
    let consumer = Arc::new(people_consumer::PeopleConsumer::new(reach));
    let bound_consumer = Arc::clone(&consumer);
    let entitlements = entitlements::DaemonEntitlements {
        server_admins: config.server_admins.clone(),
        unlimited: Unlimited::new(AuditLog::from(config.audit)),
    };
    Ok(Server::builder(config)
        .mcp_server_name("lorebayd")
        .catalogs(messages::HOST_CATALOGS)
        // lorebayd sends every page through the web process, so without one it shows none.
        .serves_pages(serves_pages)
        .migrations(HostMigrations::of::<migration::Migrator>())
        .on_change(vec![consumer])
        .on_library(move |library| bound_consumer.bind(library))
        .on_accounts(move |auth| {
            Box::pin(async move { person_grants::set_all_person_grants(&auth, reach).await })
        })
        .users_file_accounts(Arc::new(accounts::DaemonUsersFileAccounts))
        .entitlements(Arc::new(entitlements)))
}

/// Checks configuration and static startup invariants without binding ports or opening stores.
pub async fn check(config: ServerConfig) -> Result<()> {
    server_builder(config)?.check().await
}

/// Serves through the builder until SIGINT or SIGTERM; refuses an org set up with no Server admin.
pub async fn run(config: ServerConfig, command: ServerCommand) -> Result<()> {
    server_builder(config.clone())?
        .command(command)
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

mod accounts;
mod entitlements;
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits column enums in database column order"
)]
mod entity;
mod messages;
mod migration;
mod people_consumer;
mod person_grants;
mod repository;
