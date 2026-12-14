use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_auth::{Identity, MCP_SURFACE, caller_resolver};
use lorebay_core::{
    CallerPolicy, ChangeConsumer, Entitlements, EventLog, EventWake, LibraryInterfaces,
    LibrarySettings, LibraryState,
};
use lorebay_database::Database;
use lorebay_http::RateLimitStore;
use lorebay_types::{Bases, Clock, Parts};

/// Uses the public origin and the host's MCP server name for client-visible metadata.
pub(crate) fn library_settings(bases: &Bases, server_name: &str) -> LibrarySettings {
    let origin = bases.mcp.origin().ascii_serialization();
    LibrarySettings::builder()
        .public_url(origin.clone())
        .web_base(bases.web.as_str())
        .mcp_path(bases.mcp.path().trim_end_matches('/').to_owned())
        .server_name(server_name)
        .server_version(env!("CARGO_PKG_VERSION").to_owned())
        .authorization_server(bases.api.as_str().trim_end_matches('/'))
        .build()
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
            .rate_limits(Some(
                parts
                    .get::<Arc<dyn RateLimitStore>>()
                    .context("missing RateLimitStore")?,
            ))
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
            .build(),
    )
}

mod database;
