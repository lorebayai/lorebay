use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use typed_builder::TypedBuilder;

/// The server config's `server` section.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// The address the public listener binds.
    #[builder(default = DEFAULT_BIND)]
    pub bind: SocketAddr,
}

/// Persistence, public origin, upload settings and each crate's config section.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct ServerConfig {
    // TODO(#347): move persistence settings into the server sections.
    /// Creates missing parents with mode 0700; holds SQLite, signing keys and local files.
    #[builder(default = PathBuf::from(DEFAULT_DATA_DIRECTORY))]
    pub data_directory: PathBuf,
    /// None opens SQLite in data_directory; a value selects a Postgres database.
    pub database_url: Option<String>,
    // TODO(#347): replace the single origin with surface bases.
    /// HTTP(S) origin used for authentication metadata and library and file URLs.
    #[builder(default = DEFAULT_PUBLIC_URL.to_owned())]
    pub public_url: String,
    // TODO(#347): move the tenant slug into the server sections.
    /// Slug of the tenant the users file's people join; changing it renames that tenant.
    #[builder(default = DEFAULT_TENANT_SLUG.to_owned())]
    pub tenant_slug: String,
    /// None uses an empty user list; a path loads a nonempty YAML or JSON users file.
    pub users_file: Option<PathBuf>,
    // TODO(#350): replace signed URLs with BlobStore operations.
    /// Lifetime in seconds of signed upload and download URLs.
    #[builder(default = DEFAULT_UPLOAD_URL_LIFETIME_SECONDS)]
    pub upload_url_lifetime_seconds: u64,
    // TODO(#350): move upload limits to BlobStore.
    /// Maximum upload size in bytes.
    #[builder(default = MAX_UPLOAD_SIZE_BYTES)]
    pub upload_size_limit_bytes: u64,
    // TODO(#350): move upload admission to BlobStore.
    /// Maximum concurrent local uploads; must be positive.
    #[builder(default = DEFAULT_UPLOAD_CONCURRENCY_LIMIT)]
    pub upload_concurrency_limit: u32,
    // TODO(#350): move upload timeouts to BlobStore.
    /// Maximum wait in seconds for the next upload chunk.
    #[builder(default = DEFAULT_UPLOAD_IDLE_TIMEOUT_SECONDS)]
    pub upload_idle_timeout_seconds: u64,
    // TODO(#350): move abandoned file cleanup to BlobStore.
    /// Cleanup age in seconds for abandoned files; must exceed the upload URL lifetime.
    #[builder(default = DEFAULT_FILE_LIFETIME_SECONDS)]
    pub abandoned_file_lifetime_seconds: u64,
    // TODO(#350): move orphaned file cleanup to BlobStore.
    /// Cleanup age in seconds for orphaned files; must exceed the upload URL lifetime.
    #[builder(default = DEFAULT_FILE_LIFETIME_SECONDS)]
    pub orphaned_file_lifetime_seconds: u64,

    pub audit: lorebay_audit::Config,
    pub auth: lorebay_auth::Config,
    pub core: lorebay_core::Config,
    pub http: lorebay_http::Config,
    pub jobs: lorebay_jobs::Config,
    pub live: lorebay_live::Config,
    pub notifications: lorebay_notifications::Config,
    pub renderer: lorebay_renderer::Config,
    pub server: Config,
    pub storage: lorebay_storage::Config,
}

impl Default for Config {
    fn default() -> Self {
        Self { bind: DEFAULT_BIND }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self::builder().build()
    }
}

const DEFAULT_BIND: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);
const DEFAULT_DATA_DIRECTORY: &str = "data";
const DEFAULT_PUBLIC_URL: &str = "http://127.0.0.1:8080";
const DEFAULT_UPLOAD_URL_LIFETIME_SECONDS: u64 = 900;
const MAX_UPLOAD_SIZE_BYTES: u64 = 5_000_000_000;
const DEFAULT_UPLOAD_CONCURRENCY_LIMIT: u32 = 4;
const DEFAULT_UPLOAD_IDLE_TIMEOUT_SECONDS: u64 = 30;
const DEFAULT_FILE_LIFETIME_SECONDS: u64 = 86_400;

const DEFAULT_TENANT_SLUG: &str = "lorebay";
