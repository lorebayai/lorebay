use sea_orm::DatabaseTransaction;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_auth::{Identity, MCP_SURFACE, caller_resolver};
use lorebay_core::{
    CallerPolicy, Entitlements, EventLog, LibraryInterfaces, LibrarySettings, LibraryState,
    LiveBus, PersonalContextJournal,
};
use lorebay_database::Database;
use lorebay_http::RateLimitStore;
use lorebay_messages::Catalogs;
use lorebay_storage::{BlobStore, ErasureRecord, ErasureRegistry, journal_entry};
use lorebay_types::{Bases, Clock, Parts};

/// Uses the public origin and the host's MCP server name for client-visible metadata.
pub(crate) fn library_settings(
    bases: &Bases,
    server_name: &str,
    catalogs: Arc<Catalogs>,
) -> LibrarySettings {
    let origin = bases.mcp.origin().ascii_serialization();
    LibrarySettings::builder()
        .catalogs(catalogs)
        .public_url(origin.clone())
        .web_base(bases.web.as_str())
        .mcp_path(bases.mcp.path().trim_end_matches('/').to_owned())
        .server_name(server_name)
        .server_version(env!("CARGO_PKG_VERSION").to_owned())
        .source_ref(source_ref(option_env!("LOREBAY_SOURCE_REF")))
        .authorization_server(bases.api.as_str().trim_end_matches('/'))
        .build()
}

/// The ref stands unquoted in a shell command and in a URL, so only a plain git ref counts.
fn source_ref(built: Option<&str>) -> &str {
    built
        .filter(|name| {
            name.starts_with(|first: char| first.is_ascii_alphanumeric())
                && name
                    .chars()
                    .all(|part| part.is_ascii_alphanumeric() || "._/-".contains(part))
                && !name.contains("..")
                && !name.contains("//")
                && !name.ends_with(['/', '.'])
        })
        .unwrap_or("main")
}

/// Builds Core state with the adapters in `parts`.
pub(crate) fn library_state(
    settings: LibrarySettings,
    database: &Database,
    parts: &Parts,
) -> Result<LibraryState> {
    LibraryState::new(
        settings,
        LibraryInterfaces::builder()
            .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
            .rate_limits(
                parts
                    .get::<Arc<dyn RateLimitStore>>()
                    .context("missing RateLimitStore")?,
            )
            .hash_key(
                parts
                    .get::<Arc<Identity>>()
                    .context("missing Identity")?
                    .hash_key(),
            )
            .caller(caller_resolver(parts, MCP_SURFACE)?)
            .caller_policy(
                parts
                    .get::<Arc<dyn CallerPolicy>>()
                    .context("missing CallerPolicy")?,
            )
            .database(Arc::new(database::Transactions(database.clone())))
            .person_time_zones(Arc::new(PersonTimeZones))
            .entitlements(
                parts
                    .get::<Arc<dyn Entitlements>>()
                    .context("missing Entitlements")?,
            )
            .events(parts.get::<EventLog>().context("missing EventLog")?)
            .live_bus(
                parts
                    .get::<Arc<dyn LiveBus>>()
                    .context("missing live bus")?,
            )
            .personal_context_erasure(Arc::new(PersonalContextErasure {
                blobs: parts
                    .get::<Arc<dyn BlobStore>>()
                    .context("missing BlobStore")?,
                database: database.clone(),
                registry: parts
                    .get::<ErasureRegistry>()
                    .context("missing ErasureRegistry")?,
                storage_timeout: parts
                    .get::<lorebay_storage::Settings>()
                    .context("missing storage Settings")?
                    .storage_timeout,
            }))
            .build(),
    )
}

struct PersonalContextErasure {
    blobs: Arc<dyn BlobStore>,
    database: Database,
    registry: ErasureRegistry,
    storage_timeout: Duration,
}

impl PersonalContextJournal for PersonalContextErasure {
    fn registry(&self) -> &ErasureRegistry {
        &self.registry
    }

    fn journal<'a>(&'a self, record: &'a ErasureRecord) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let store = self.blobs.as_ref();
            journal_entry(&self.database, store, self.storage_timeout, record)
                .await
                .map_err(anyhow::Error::from)
        })
    }
}

mod database;

struct PersonTimeZones;
impl lorebay_core::PersonTimeZones for PersonTimeZones {
    fn time_zones<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        tenant: Uuid,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        Box::pin(async move {
            let accounts = lorebay_auth::notification_accounts_in(tx, tenant, people).await?;
            let ids = accounts.values().copied().collect::<Vec<_>>();
            let zones = lorebay_auth::account_time_zones_in(tx, &ids).await?;
            Ok(accounts
                .into_iter()
                .filter_map(|(person, account)| {
                    zones.get(&account).cloned().map(|zone| (person, zone))
                })
                .collect())
        })
    }
}
