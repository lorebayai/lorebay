#[cfg(feature = "sqlite")]
use std::env::current_dir;
#[cfg(feature = "sqlite")]
use std::ffi::{OsStr, OsString};
#[cfg(feature = "sqlite")]
use std::io::{self, ErrorKind};
#[cfg(feature = "sqlite")]
use std::os::unix::ffi::OsStrExt;
#[cfg(feature = "sqlite")]
use std::path::{Path, PathBuf};
#[cfg(feature = "sqlite")]
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
#[cfg(feature = "sqlite")]
use std::time::Instant;

#[cfg(feature = "sqlite")]
use fluent_uri::Uri;
#[cfg(feature = "sqlite")]
use fluent_uri::pct_enc::EStr;
#[cfg(feature = "sqlite")]
use fluent_uri::pct_enc::encoder::Query;
use lorebay_config::{Checked, Group};
use lorebay_types::Secret;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use sea_orm::ConnectOptions;
#[cfg(feature = "postgres")]
use sea_orm::SqlxPostgresConnector;
#[cfg(feature = "sqlite")]
use sea_orm::SqlxSqliteConnector;
use sea_orm::{DatabaseConnection, DbErr, RuntimeErr};
#[cfg(feature = "sqlite")]
use sqlx::ConnectOptions as _;
#[cfg(feature = "sqlite")]
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use thiserror::Error;
#[cfg(feature = "sqlite")]
use tokio::fs;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use tracing::Dispatch;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use tracing::instrument::WithSubscriber;
use url::Url;

use crate::CapacityConfig;
use crate::capacity::PoolLimits;
#[cfg(any(feature = "postgres", feature = "sqlite"))]
use crate::connect::connect_with_timeout;
#[cfg(feature = "sqlite")]
use crate::connect::create_database;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Backend {
    Postgres,
    Sqlite,
}

/// How the server connects, from `database_url`.
#[derive(Clone, Debug)]
pub struct DatabaseOptions {
    #[cfg(any(feature = "postgres", feature = "sqlite"))]
    url: Secret<String>,
    backend: Backend,
    limits: PoolLimits,
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error(transparent)]
    Connect(#[from] DbErr),
    #[error("database_url must be a Postgres connection URL with a host or Unix socket")]
    InvalidPostgresUrl,
    #[error("database_url must start with postgres://, postgresql:// or sqlite:, not {scheme}")]
    UnknownScheme { scheme: String },
}

impl DatabaseOptions {
    /// Validates the database URL scheme without exposing the rest of the URL.
    pub fn from_url(url: Secret<String>) -> Result<Self, DatabaseError> {
        let value = url.expose();
        let backend = if value.starts_with("postgres://") || value.starts_with("postgresql://") {
            if !Url::parse(value).is_ok_and(|url| {
                url.host_str().is_some_and(|host| !host.is_empty())
                    || url
                        .query_pairs()
                        .any(|(key, value)| key == "host" && !value.is_empty())
            }) {
                return Err(DatabaseError::InvalidPostgresUrl);
            }
            Backend::Postgres
        } else if value.starts_with("sqlite:") {
            Backend::Sqlite
        } else {
            return Err(DatabaseError::UnknownScheme {
                scheme: safe_scheme(value).to_owned(),
            });
        };
        Ok(Self {
            #[cfg(any(feature = "postgres", feature = "sqlite"))]
            url,
            backend,
            limits: PoolLimits::default(),
        })
    }

    /// Checks `database_url` and the database's `capacity` keys through the root `group`, without
    /// exposing the URL. Gives the options, `None` without a usable URL, and
    /// `database.write_time`, which other numbers follow.
    pub fn check(
        url: Option<&Secret<String>>,
        capacity: &CapacityConfig,
        request_timeout: &Checked<Duration>,
        group: &mut Group<'_>,
    ) -> (Option<Self>, Checked<Duration>) {
        let url = url.filter(|url| !url.expose().is_empty());
        let parsed = url.map(|url| Self::from_url(url.clone()));
        let backend = match &parsed {
            Some(Ok(options)) => Some(options.backend),
            _ => None,
        };
        let (limits, write_time) = capacity.check(backend, request_timeout, group);
        let options = Self::usable(parsed, group).map(|options| Self { limits, ..options });
        (options, write_time)
    }

    fn usable(parsed: Option<Result<Self, DatabaseError>>, group: &mut Group<'_>) -> Option<Self> {
        let Some(parsed) = parsed else {
            group.refuse(
                "database_url",
                "a persistent sqlite: or postgres:// connection URL",
            );
            return None;
        };
        let Ok(options) = parsed else {
            group.refuse(
                "database_url",
                "a sqlite: or postgres:// connection URL with a host or Unix socket",
            );
            return None;
        };
        match options.is_transient() {
            Ok(false) => Some(options),
            Ok(true) => {
                group.refuse(
                    "database_url",
                    "a persistent database; in-memory and temporary databases are unsupported",
                );
                None
            }
            Err(_) => {
                group.refuse("database_url", "a valid persistent sqlite: connection URL");
                None
            }
        }
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    pub(crate) fn write_time(&self) -> Duration {
        self.limits.write_time
    }

    /// Whether SQLite stores this database only in memory or a scratch file.
    pub fn is_transient(&self) -> Result<bool, DatabaseError> {
        #[cfg(feature = "sqlite")]
        if self.backend == Backend::Sqlite {
            return sqlite_is_transient(self.url.expose())
                .map_err(|error| DbErr::Conn(RuntimeErr::SqlxError(error.into())).into());
        }
        Ok(false)
    }

    /// An unbounded read-write connection for migrations, requiring the backend feature.
    pub async fn connect_for_migrations(&self) -> Result<DatabaseConnection, DatabaseError> {
        self.connect(PoolMode::Migrations).await
    }

    pub(crate) async fn connect_runtime(
        &self,
        #[cfg(feature = "sqlite")] sqlite_deadline: SqliteWriteDeadline,
        #[cfg(feature = "sqlite")] synchronous: SqliteSynchronous,
    ) -> Result<DatabaseConnection, DatabaseError> {
        self.connect(PoolMode::Runtime(
            #[cfg(feature = "sqlite")]
            sqlite_deadline,
            #[cfg(feature = "sqlite")]
            synchronous,
        ))
        .await
    }

    async fn connect(&self, mode: PoolMode) -> Result<DatabaseConnection, DatabaseError> {
        // SeaORM's generic connector can expose URLs in errors, and driver spans record them.
        match (self.backend, mode) {
            #[cfg(feature = "postgres")]
            (Backend::Postgres, mode) => {
                let mut options = self.connect_options();
                let max_connections = match mode {
                    PoolMode::Migrations => 1,
                    PoolMode::Runtime(..) => self.limits.connections,
                };
                options
                    .max_connections(max_connections)
                    .acquire_timeout(self.limits.wait);
                if let PoolMode::Runtime(..) = mode {
                    options.map_sqlx_postgres_opts(|options| {
                        options.options([("default_transaction_read_only", "on")])
                    });
                }
                Ok(connect_with_timeout(
                    SqlxPostgresConnector::connect(options).with_subscriber(Dispatch::none()),
                )
                .await?)
            }
            #[cfg(feature = "sqlite")]
            (Backend::Sqlite, mode) => {
                let (filename, writable) = prepare_sqlite_file(self.url.expose())
                    .await
                    .map_err(|error| DbErr::Conn(RuntimeErr::SqlxError(error.into())))?;
                // A rollback journal's per-write file syncs stall past the write time on a busy disk.
                let write_ahead =
                    matches!(mode, PoolMode::Runtime(..)) && writable && !self.is_transient()?;
                let mut options = self.connect_options();
                options.max_connections(1).acquire_timeout(self.limits.wait);
                let synchronous = match &mode {
                    PoolMode::Runtime(_, synchronous) if write_ahead => Some(*synchronous),
                    _ => None,
                };
                configure_sqlite_open(&mut options, filename, synchronous, self.limits.write_time);
                if let PoolMode::Runtime(deadline, _) = mode {
                    configure_sqlite_deadline(&mut options, deadline, self.limits.check_every);
                }
                Ok(connect_with_timeout(
                    SqlxSqliteConnector::connect(options).with_subscriber(Dispatch::none()),
                )
                .await?)
            }
            #[cfg(not(feature = "postgres"))]
            (Backend::Postgres, _) => Err(disabled_backend("Postgres", "postgres")),
            #[cfg(not(feature = "sqlite"))]
            (Backend::Sqlite, _) => Err(disabled_backend("SQLite", "sqlite")),
        }
    }

    #[cfg(any(feature = "postgres", feature = "sqlite"))]
    fn connect_options(&self) -> ConnectOptions {
        let mut options = ConnectOptions::new(self.url.expose().clone());
        options.sqlx_logging(false);
        options
    }
}

#[cfg(feature = "sqlite")]
#[derive(Clone, Debug, Default)]
pub(crate) struct SqliteWriteDeadline(Arc<Mutex<Option<Instant>>>);

#[cfg(feature = "sqlite")]
impl SqliteWriteDeadline {
    pub(crate) fn set(&self, deadline: Option<Instant>) {
        *self.lock() = deadline;
    }

    pub(crate) fn expired(&self) -> bool {
        self.lock()
            .is_some_and(|deadline| Instant::now() >= deadline)
    }

    fn lock(&self) -> MutexGuard<'_, Option<Instant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(feature = "sqlite")]
const SQLITE_UNIX_SYMLINK_LIMIT: usize = 201;

enum PoolMode {
    Migrations,
    Runtime(
        #[cfg(feature = "sqlite")] SqliteWriteDeadline,
        #[cfg(feature = "sqlite")] SqliteSynchronous,
    ),
}

#[cfg(feature = "sqlite")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum SqliteMode {
    Create,
    Memory,
    ReadOnly,
    ReadWrite,
}

#[cfg(feature = "sqlite")]
impl SqliteMode {
    fn from_parameter(value: &[u8]) -> Option<Self> {
        match value {
            b"ro" => Some(Self::ReadOnly),
            b"rw" => Some(Self::ReadWrite),
            b"rwc" => Some(Self::Create),
            b"memory" => Some(Self::Memory),
            _ => None,
        }
    }

    fn permits(self, requested: Self) -> bool {
        match requested {
            Self::Create => matches!(self, Self::Create | Self::Memory),
            Self::ReadWrite => self != Self::ReadOnly,
            Self::Memory | Self::ReadOnly => true,
        }
    }
}

#[cfg(feature = "sqlite")]
enum SqliteVfs {
    Memory,
    Other,
    Unix,
}

#[cfg(feature = "sqlite")]
impl SqliteVfs {
    fn from_name(name: &[u8]) -> Self {
        match name {
            b"memdb" => Self::Memory,
            b"unix" | b"unix-dotfile" | b"unix-excl" | b"unix-none" | b"unix-posix"
            | b"unix-flock" | b"unix-afp" | b"unix-nfs" | b"unix-proxy" | b"unix-namedsem" => {
                Self::Unix
            }
            _ => Self::Other,
        }
    }
}

#[cfg(feature = "sqlite")]
fn sqlite_is_transient(url: &str) -> Result<bool, sqlx::Error> {
    let options: SqliteConnectOptions = url.parse()?;
    if options
        .clone()
        .filename("")
        .to_url_lossy()
        .query_pairs()
        .any(|(key, value)| {
            (key == "mode" && value == "memory") || (key == "vfs" && value == "memdb")
        })
    {
        return Ok(true);
    }
    let filename = options.get_filename();
    if filename.as_os_str().is_empty() || filename.as_os_str() == ":memory:" {
        return Ok(true);
    }
    let Some(filename) = filename.to_str().filter(|name| name.starts_with("file:")) else {
        return Ok(false);
    };
    let uri = parse_sqlite_file_uri(filename)?;
    let path = uri.path().decode().to_bytes();
    if matches!(until_nul(&path), b"" | b":memory:") {
        return Ok(true);
    }
    Ok(uri.query().is_some_and(|query| {
        query.split('&').any(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, EStr::EMPTY));
            let key = key.decode().to_bytes();
            let value = value.decode().to_bytes();
            matches!(
                (until_nul(&key), until_nul(&value)),
                (b"mode", b"memory") | (b"vfs", b"memdb")
            )
        })
    }))
}

/// Creates a missing database file; gives any replacement filename and whether SQLite may write.
#[cfg(feature = "sqlite")]
async fn prepare_sqlite_file(url: &str) -> Result<(Option<String>, bool), sqlx::Error> {
    let options: SqliteConnectOptions = url.parse()?;
    let filename = options.get_filename();
    let options = options.clone().filename("");
    let open_options = options.to_url_lossy();
    let mut mode = SqliteMode::Create;
    let mut wraps_filename = false;
    let mut vfs = SqliteVfs::Unix;
    for (key, value) in open_options.query_pairs() {
        match (key.as_ref(), value.as_ref()) {
            ("mode", "ro") => mode = SqliteMode::ReadOnly,
            ("mode", "memory") => mode = SqliteMode::Memory,
            ("mode", "rw") if has_outer_sqlite_mode(url) => mode = SqliteMode::ReadWrite,
            ("mode", "rwc") => {
                // SQLx's open flags give read-only priority over create, unlike its URL serializer.
                if options
                    .clone()
                    .create_if_missing(false)
                    .to_url_lossy()
                    .query_pairs()
                    .any(|(key, value)| key == "mode" && value == "ro")
                {
                    mode = SqliteMode::ReadOnly;
                }
            }
            ("vfs", name) => {
                wraps_filename = true;
                vfs = SqliteVfs::from_name(name.as_bytes());
            }
            ("immutable", "true") => return Ok((None, false)),
            _ => {}
        }
    }
    // SQLx wraps and escapes the whole filename when it sends immutable or VFS options.
    if !wraps_filename && let Some(uri) = filename.to_str().filter(|name| name.starts_with("file:"))
    {
        return prepare_native_sqlite_file(uri, mode).await;
    }
    if mode == SqliteMode::Create {
        create_sqlite_file(filename, vfs).await?;
    }
    Ok((None, mode != SqliteMode::ReadOnly))
}

#[cfg(feature = "sqlite")]
fn has_outer_sqlite_mode(url: &str) -> bool {
    // SQLx serializes an omitted mode and an explicit rw identically.
    url.split_once('?').is_some_and(|(_, query)| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .filter_map(|(key, _)| EStr::<Query>::new(key))
            .any(|key| key.decode().to_bytes().as_ref() == b"mode")
    })
}

#[cfg(feature = "sqlite")]
async fn prepare_native_sqlite_file(
    filename: &str,
    mut mode: SqliteMode,
) -> Result<(Option<String>, bool), sqlx::Error> {
    let uri = parse_sqlite_file_uri(filename)?;
    let authority = uri.authority().map(|authority| authority.as_str());
    if authority.is_some_and(|authority| !matches!(authority, "" | "localhost")) {
        return Ok((None, false));
    }
    let mut adjusted_query = Vec::new();
    let mut adjusted = false;
    let mut immutable = None;
    let mut vfs = SqliteVfs::Unix;
    let parameters: Vec<_> = uri
        .query()
        .map(|query| query.split('&').collect())
        .unwrap_or_default();
    let mut parameters = parameters.into_iter().peekable();
    while let Some(&parameter) = parameters.peek() {
        let (key, value) = parameter
            .split_once('=')
            .unwrap_or((parameter, EStr::EMPTY));
        let key = key.decode().to_bytes();
        let value = value.decode().to_bytes();
        let value = until_nul(&value);
        let mut prepared = parameter.as_str();
        match until_nul(&key) {
            b"cache" if !matches!(value, b"private" | b"shared") => break,
            b"immutable" => {
                // sqlite3_uri_parameter returns the first matching value.
                immutable.get_or_insert_with(|| sqlite_uri_boolean(value));
            }
            b"mode" => {
                let Some(requested) =
                    SqliteMode::from_parameter(value).filter(|&requested| mode.permits(requested))
                else {
                    break;
                };
                mode = requested;
                if requested == SqliteMode::Create {
                    // SQLite opens the prepared file without its own create flag.
                    prepared = "mode=rw";
                    adjusted = true;
                }
            }
            b"vfs" => vfs = SqliteVfs::from_name(value),
            _ => {}
        }
        let _ = parameters.next();
        adjusted_query.push(prepared);
    }
    if parameters.peek().is_none() && mode == SqliteMode::Create && !immutable.unwrap_or_default() {
        let filename = uri.path().decode().to_bytes();
        create_sqlite_file(Path::new(OsStr::from_bytes(until_nul(&filename))), vfs).await?;
    }
    // SQLite reports the invalid option after reading the prepared prefix.
    adjusted_query.extend(parameters.map(EStr::as_str));
    let filename = adjusted.then(|| {
        let authority = authority.map_or_else(String::new, |authority| format!("//{authority}"));
        let path = uri.path();
        let query = adjusted_query.join("&");
        format!("file:{authority}{path}?{query}")
    });
    let writable = mode != SqliteMode::ReadOnly && !immutable.unwrap_or_default();
    Ok((filename, writable))
}

#[cfg(feature = "sqlite")]
fn sqlite_uri_boolean(value: &[u8]) -> bool {
    // sqlite3GetBoolean tests the low byte of a signed 32-bit numeric prefix.
    if value.first().is_some_and(u8::is_ascii_digit) {
        let (digits, radix) = match value {
            [b'0', b'x' | b'X', rest @ ..] => (
                rest.split(|byte| !byte.is_ascii_hexdigit())
                    .next()
                    .unwrap_or_default(),
                16,
            ),
            _ => (
                value
                    .split(|byte| !byte.is_ascii_digit())
                    .next()
                    .unwrap_or_default(),
                10,
            ),
        };
        return str::from_utf8(digits)
            .ok()
            .and_then(|digits| i32::from_str_radix(digits, radix).ok())
            .is_some_and(|number| number % 256 != 0);
    }
    [b"yes".as_slice(), b"true", b"on"]
        .iter()
        .any(|truthy| value.eq_ignore_ascii_case(truthy))
}

#[cfg(feature = "sqlite")]
fn parse_sqlite_file_uri(filename: &str) -> Result<Uri<String>, sqlx::Error> {
    if filename.contains('\0') {
        return Err(sqlx::Error::Configuration(
            "SQLite filenames cannot contain a NUL byte".into(),
        ));
    }
    // SQLite ignores all bytes following a raw fragment marker.
    let filename = filename.split_once('#').map_or(filename, |(used, _)| used);
    // SQLite accepts unescaped filename bytes beyond the URI grammar.
    let mut encoded = String::with_capacity(filename.len());
    for (index, byte) in filename.bytes().enumerate() {
        let percent_escape = byte == b'%'
            && filename
                .as_bytes()
                .get(index + 1..index + 3)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit));
        if byte.is_ascii_alphanumeric() || b"-._~:/?@!$&'()*+,;=".contains(&byte) || percent_escape
        {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Uri::parse(encoded)
        .map_err(|_| sqlx::Error::Configuration("could not parse SQLite file URI".into()))
}

#[cfg(feature = "sqlite")]
fn until_nul(bytes: &[u8]) -> &[u8] {
    bytes.split(|&byte| byte == 0).next().unwrap_or_default()
}

#[cfg(feature = "sqlite")]
async fn create_sqlite_file(filename: &Path, vfs: SqliteVfs) -> Result<(), sqlx::Error> {
    if filename.as_os_str().is_empty() || filename.as_os_str() == ":memory:" {
        return Ok(());
    }
    match vfs {
        SqliteVfs::Memory => {}
        SqliteVfs::Other => create_database(filename).await?,
        SqliteVfs::Unix => create_database(&resolve_sqlite_unix_file(filename).await?).await?,
    }
    Ok(())
}

#[cfg(feature = "sqlite")]
async fn resolve_sqlite_unix_file(filename: &Path) -> io::Result<PathBuf> {
    let mut resolved = if filename.is_absolute() {
        PathBuf::new()
    } else {
        current_dir()?
    };
    let mut remaining: Vec<OsString> = filename.iter().rev().map(OsStr::to_owned).collect();
    let mut traversed = 0;
    while let Some(part) = remaining.pop() {
        match part.as_bytes() {
            b"/" => resolved.push(part),
            b"." => {}
            b".." => {
                resolved.pop();
            }
            _ => {
                resolved.push(part);
                match fs::symlink_metadata(&resolved).await {
                    Ok(metadata) if metadata.is_symlink() => {
                        if traversed == SQLITE_UNIX_SYMLINK_LIMIT {
                            return Err(io::Error::other(
                                "too many symlinks in SQLite database path",
                            ));
                        }
                        traversed += 1;
                        let target = fs::read_link(&resolved).await?;
                        resolved.pop();
                        remaining.extend(target.iter().rev().map(OsStr::to_owned));
                    }
                    Ok(_) => {}
                    // SQLite permits a later parent step to remove a missing component.
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(resolved)
}

#[cfg(feature = "sqlite")]
fn configure_sqlite_open(
    options: &mut ConnectOptions,
    filename: Option<String>,
    synchronous: Option<SqliteSynchronous>,
    busy_timeout: Duration,
) {
    options.map_sqlx_sqlite_opts(move |options| {
        let options = if let Some(filename) = &filename {
            options.filename(filename)
        } else {
            options
        };
        let options = options
            .create_if_missing(false)
            .foreign_keys(true)
            .busy_timeout(busy_timeout);
        if let Some(synchronous) = synchronous {
            options
                .journal_mode(SqliteJournalMode::Wal)
                .synchronous(synchronous)
        } else {
            options
        }
    });
}

#[cfg(feature = "sqlite")]
fn configure_sqlite_deadline(
    options: &mut ConnectOptions,
    deadline: SqliteWriteDeadline,
    check_every: i32,
) {
    options.map_sqlx_sqlite_pool_opts(move |options| {
        let on_connect = deadline.clone();
        let on_release = deadline.clone();
        options
            .after_connect(move |connection, _| {
                let deadline = on_connect.clone();
                Box::pin(async move {
                    let mut handle = connection.lock_handle().await?;
                    deadline.set(None);
                    handle.set_progress_handler(check_every, move || {
                        deadline
                            .lock()
                            .is_none_or(|deadline| Instant::now() < deadline)
                    });
                    Ok(())
                })
            })
            .after_release(move |connection, _| {
                let deadline = on_release.clone();
                Box::pin(async move {
                    if deadline.lock().is_some() {
                        // The worker must finish queued SQL and rollback before another borrower runs.
                        let _handle = connection.lock_handle().await?;
                        deadline.set(None);
                    }
                    Ok(true)
                })
            })
    });
}

#[cfg(not(all(feature = "postgres", feature = "sqlite")))]
fn disabled_backend(backend: &str, feature: &str) -> DatabaseError {
    DbErr::Conn(RuntimeErr::Internal(format!(
        "{backend} database backend is disabled. Enable lorebay-database's {feature} feature."
    )))
    .into()
}

fn safe_scheme(url: &str) -> &str {
    url.split_once(':')
        .map(|(scheme, _)| scheme)
        .filter(|scheme| {
            (1..=16).contains(&scheme.len())
                && scheme
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        })
        .unwrap_or("an unknown scheme")
}
