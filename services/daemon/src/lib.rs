//! The Lorebay server.

use std::future::Future;
use std::sync::Arc;

use anyhow::{Error, Result};
use lorebay_database::DATABASE_FILE;
use lorebay_server::{MigrationRefusal, Server};
use tokio::net::TcpListener;
use url::Url;

use crate::pages::EmbeddedConsentPages;

pub use config::Config;
pub use lorebay_auth::hash_password;

/// Validates configuration and serves through the builder until shutdown resolves.
pub async fn run(
    config: Config,
    listener: TcpListener,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<()> {
    config.validate()?;
    Server::builder(config.server_config())
        .mcp_server_name("lorebayd")
        .consent_pages(Arc::new(EmbeddedConsentPages))
        .workers(worker::starts(&config))
        .serve(listener, shutdown)
        .await
        .map_err(|error| migration_failure(&config, error))
}

fn migration_failure(config: &Config, error: Error) -> Error {
    match error.downcast_ref::<MigrationRefusal>() {
        Some(MigrationRefusal::EarlierSchema) => Error::msg(earlier_schema_message(config)),
        Some(MigrationRefusal::NewerBuild { .. }) => error,
        None => error.context(if config.database_url.is_some() {
            "could not migrate database selected by database_url".to_owned()
        } else {
            format!(
                "could not migrate database {}",
                config.data_directory.join(DATABASE_FILE).display()
            )
        }),
    }
}

fn earlier_schema_message(config: &Config) -> String {
    if let Some(raw) = &config.database_url {
        let database = Url::parse(raw)
            .ok()
            .map(|url| url.path().trim_start_matches('/').to_owned())
            .filter(|name| !name.is_empty());
        return database.map_or_else(
            || "The Postgres database selected by database_url was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts.".to_owned(),
            |name| format!("Postgres database {name} was written by an earlier release. Start with an empty Postgres database; the users file recreates the accounts."),
        );
    }
    format!(
        "Data directory {} was written by an earlier release. Delete it and restart with an empty data directory; the users file recreates the accounts.",
        config.data_directory.display()
    )
}

mod config;
mod pages;
mod worker;
