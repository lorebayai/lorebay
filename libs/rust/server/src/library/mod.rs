use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_auth::{MCP_SURFACE, OrgTenant, caller_resolver};
use lorebay_core::{
    CallerPolicy, ChangeConsumer, Entitlements, EventLog, EventWake, LibraryInterfaces,
    LibrarySettings, LibraryState,
};
use lorebay_database::Database;
use lorebay_types::{Bases, Parts};

use crate::{LocalDirectory, ServerConfig};

/// Uses the public origin and the host's MCP server name for client-visible metadata.
pub(crate) fn library_settings(
    config: &ServerConfig,
    bases: &Bases,
    server_name: &str,
) -> LibrarySettings {
    let origin = bases.mcp.origin().ascii_serialization();
    LibrarySettings::builder()
        .public_url(origin.clone())
        .mcp_path(bases.mcp.path().trim_end_matches('/').to_owned())
        .server_name(server_name)
        .server_version(env!("CARGO_PKG_VERSION").to_owned())
        .authorization_server(bases.api.as_str().trim_end_matches('/'))
        .upload_size_limit(config.upload_size_limit_bytes)
        .upload_url_lifetime(Duration::from_secs(config.upload_url_lifetime_seconds))
        .download_url_lifetime(Duration::from_secs(config.upload_url_lifetime_seconds))
        .inline_content_types(INLINE_CONTENT_TYPES.map(str::to_owned).to_vec())
        .abandoned_agent_file_lifetime(Duration::from_secs(config.abandoned_file_lifetime_seconds))
        .orphaned_file_lifetime(Duration::from_secs(config.orphaned_file_lifetime_seconds))
        .build()
}

/// Validates file cleanup ages and builds Core state with the adapters in `parts`.
pub(crate) fn library_state(
    settings: LibrarySettings,
    database: &Database,
    parts: &Parts,
    storage: Arc<LocalDirectory>,
    org_tenant: OrgTenant,
) -> Result<LibraryState> {
    LibraryState::new(
        settings,
        LibraryInterfaces::builder()
            .caller(caller_resolver(parts, MCP_SURFACE)?)
            .caller_policy(
                parts
                    .get::<Arc<dyn CallerPolicy>>()
                    .context("missing CallerPolicy")?,
            )
            .database(Arc::new(database::Transactions(database.clone())))
            .entitlements(
                parts
                    .get::<Arc<dyn Entitlements>>()
                    .context("missing Entitlements")?,
            )
            .events(EventLog::new(
                parts
                    .get::<Vec<Arc<dyn ChangeConsumer>>>()
                    .context("missing change consumers")?,
                parts.get::<EventWake>().context("missing EventWake")?,
            ))
            .roles(Arc::new(space_roles::Roles { org_tenant }))
            .storage(storage)
            .build(),
    )
}

const INLINE_CONTENT_TYPES: [&str; 5] = [
    "image/gif",
    "image/jpeg",
    "image/png",
    "image/webp",
    "application/pdf",
];

mod database;
mod space_roles;
