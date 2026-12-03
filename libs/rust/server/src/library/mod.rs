use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use lorebay_core::{CallerResolver, LibraryInterfaces, LibrarySettings, LibraryState};
use sea_orm::DatabaseConnection;

use crate::ServerConfig;
use crate::local_files::LocalDirectory;

pub fn library_settings(config: &ServerConfig) -> LibrarySettings {
    let origin = config.public_url.trim_end_matches('/').to_owned();
    LibrarySettings::builder()
        .public_url(origin.clone())
        .mcp_path("/mcp".to_owned())
        .server_name(MCP_SERVER_NAME.to_owned())
        .server_version(env!("CARGO_PKG_VERSION").to_owned())
        .authorization_server(origin)
        .upload_size_limit(config.upload_size_limit_bytes)
        .upload_url_lifetime(Duration::from_secs(config.upload_url_lifetime_seconds))
        .download_url_lifetime(Duration::from_secs(config.upload_url_lifetime_seconds))
        .inline_content_types(INLINE_CONTENT_TYPES.map(str::to_owned).to_vec())
        .abandoned_agent_file_lifetime(Duration::from_secs(config.abandoned_file_lifetime_seconds))
        .orphaned_file_lifetime(Duration::from_secs(config.orphaned_file_lifetime_seconds))
        .build()
}

pub fn library_state(
    settings: LibrarySettings,
    database: &DatabaseConnection,
    caller: Arc<dyn CallerResolver>,
    storage: Arc<LocalDirectory>,
) -> Result<LibraryState> {
    LibraryState::new(
        settings,
        LibraryInterfaces::builder()
            .caller(caller)
            .database(Arc::new(database::Transactions(database.clone())))
            .roles(Arc::new(space_roles::Roles))
            .storage(storage)
            .build(),
    )
}

const MCP_SERVER_NAME: &str = "lorebayd";
const INLINE_CONTENT_TYPES: [&str; 5] = [
    "image/gif",
    "image/jpeg",
    "image/png",
    "image/webp",
    "application/pdf",
];

mod database;
mod space_roles;
