use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use futures_util::FutureExt;
use lorebay_core::LibraryState;
use lorebay_server::{LocalDirectory, WorkerStart};
use sea_orm::DatabaseConnection;

use crate::Config;

pub(crate) use abandoned_agent_files::*;
pub(crate) use expired_credentials::*;
pub(crate) use local_leftovers::*;
pub(crate) use orphaned_files::*;

// TODO(#347): replace host worker loops with registered jobs.
pub(crate) fn starts(config: &Config) -> Vec<WorkerStart> {
    let credentials_interval = Duration::from_secs(config.credential_cleanup_interval_seconds);
    let unused_client_lifetime = Duration::from_secs(config.unused_client_lifetime_seconds);
    let files_interval = Duration::from_secs(config.file_cleanup_interval_seconds);
    let orphaned_file_lifetime = Duration::from_secs(config.orphaned_file_lifetime_seconds);
    vec![
        Box::new(move |parts, stopped| {
            let database = parts
                .get::<DatabaseConnection>()
                .context("missing DatabaseConnection")?;
            Ok(remove_expired_credentials(
                database,
                credentials_interval,
                unused_client_lifetime,
                stopped,
            )
            .boxed())
        }),
        Box::new(move |parts, stopped| {
            let library = parts
                .get::<LibraryState>()
                .context("missing LibraryState")?;
            Ok(remove_abandoned_agent_files(library, files_interval, stopped).boxed())
        }),
        Box::new(move |parts, stopped| {
            let library = parts
                .get::<LibraryState>()
                .context("missing LibraryState")?;
            Ok(remove_orphaned_files(library, files_interval, stopped).boxed())
        }),
        Box::new(move |parts, stopped| {
            let storage = parts
                .get::<Arc<LocalDirectory>>()
                .context("missing LocalDirectory")?;
            Ok(
                remove_local_leftovers(storage, files_interval, orphaned_file_lifetime, stopped)
                    .boxed(),
            )
        }),
    ]
}

mod abandoned_agent_files;
mod expired_credentials;
mod local_leftovers;
mod orphaned_files;
