use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use lorebay_config::{Checks, DURATION_RANGE, DurationText};
#[cfg(not(feature = "postgres"))]
use lorebay_database::LeaseConnection;
use lorebay_database::{
    Backend, CapacityConfig, Database, DatabaseError, DatabaseOptions, is_database_timeout,
};
use lorebay_testkit::database::sqlite;
#[cfg(not(feature = "postgres"))]
use sea_orm::DbErr;
use sea_orm::sea_query::{Alias, Query};
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseConnection, EntityTrait, Schema, Set,
    TransactionTrait, TryGetable,
};
use tokio::fs;
use uuid::Uuid;

use crate::helpers::{backend, parent, test_database};

#[tokio::test]
async fn connect_refuses_more_connections_than_pool_holds_on_postgres() {
    if backend() != Backend::Postgres {
        return;
    }
    let fixture = test_database().await;
    let mut checks = Checks::new(Vec::new());
    let mut root = checks.root();
    let request_timeout = root.group("capacity").duration(
        "request_timeout",
        None,
        Duration::from_secs(30),
        DURATION_RANGE,
    );
    let capacity = CapacityConfig::builder()
        .database_connections(3_i64)
        .wait(DurationText::from("1s"))
        .build();
    let (options, _) =
        DatabaseOptions::check(Some(&fixture.url), &capacity, &request_timeout, &mut root);
    let database = Database::connect(&options.unwrap()).await.unwrap();
    let pool = database.connection();
    let held = [
        pool.begin().await.unwrap(),
        pool.begin().await.unwrap(),
        pool.begin().await.unwrap(),
    ];
    let error = pool.begin().await.unwrap_err();
    assert!(is_database_timeout(&error), "{error:?}");
    drop(held);
}

#[cfg(not(feature = "postgres"))]
#[tokio::test]
async fn postgres_leases_report_missing_feature() {
    let url = "postgres://localhost/example".to_owned().into();
    let result = LeaseConnection::open(&url, Duration::from_secs(20)).await;
    assert!(
        matches!(result, Err(DbErr::Conn(error)) if error.to_string().contains("lorebay-database/postgres")),
        "the connection error identifies the feature required to open a lease session"
    );
}

#[test]
fn postgres_urls_accept_socket_hosts_and_refuse_missing_hosts() {
    for url in [
        "postgresql:///lorebay?host=/run/postgresql",
        "postgres:///?host=%2Ftmp",
        "postgres://host/lorebay",
    ] {
        assert_eq!(
            DatabaseOptions::from_url(url.to_owned().into())
                .unwrap()
                .backend(),
            Backend::Postgres
        );
    }
    for url in [
        "postgres://",
        "postgresql:///lorebay",
        "postgresql:///lorebay?host=",
    ] {
        assert!(matches!(
            DatabaseOptions::from_url(url.to_owned().into()),
            Err(DatabaseError::InvalidPostgresUrl)
        ));
    }
}

#[tokio::test]
async fn connect_refuses_url_of_other_database() {
    for (url, expected) in [
        ("mysql://user:s3cret@h/db", "mysql"),
        ("user:s3cret@h/db", "user"),
        ("user@s3cret:other@h/db", "an unknown scheme"),
        ("thisschemeistoolong:s3cret@h/db", "an unknown scheme"),
    ] {
        let error = DatabaseOptions::from_url(url.to_owned().into())
            .expect_err("connection options accept only supported backends");
        assert!(
            matches!(&error, DatabaseError::UnknownScheme { scheme } if scheme == expected),
            "operators need a safe label for the unsupported prefix"
        );
        assert!(
            !error.to_string().contains("s3cret"),
            "connection errors protect credentials"
        );
    }

    let options = DatabaseOptions::from_url("postgresql://h/db".to_owned().into())
        .expect("Postgres accepts the long scheme spelling");
    assert_eq!(
        options.backend(),
        Backend::Postgres,
        "both Postgres spellings select the same backend"
    );
}

#[tokio::test]
async fn connect_writes_ahead_when_sqlite_runtime_pool_is_writable() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let url = format!("sqlite://{}?mode=rwc", file.path().display());
    let options = DatabaseOptions::from_url(url.into()).expect("the URL selects SQLite");
    let database = Database::connect(&options)
        .await
        .expect("the runtime can open a fresh SQLite database");

    let connection = database.connection();
    assert_eq!(journal_mode(connection).await, "wal");
    let synchronous: i32 = pragma(connection, "synchronous").await;
    assert_eq!(synchronous, 1, "1 is SQLite's NORMAL");
}

#[tokio::test]
async fn connect_keeps_data_when_existing_sqlite_database_uses_rollback_journal() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let url = format!("sqlite://{}", file.path().display());
    let options = DatabaseOptions::from_url(url.into()).expect("the URL selects SQLite");
    let id = create_rollback_journal_database(&options).await;

    let database = Database::connect(&options)
        .await
        .expect("an existing database opens without manual steps");

    let row = parent::Entity::find_by_id(id)
        .one(database.connection())
        .await
        .expect("the existing table stays readable");
    assert!(row.is_some(), "the stored row survives the change of mode");
    assert_eq!(journal_mode(database.connection()).await, "wal");
    for suffix in ["-wal", "-shm"] {
        let mut companion = file.path().as_os_str().to_owned();
        companion.push(suffix);
        assert_private_file(Path::new(&companion)).await;
    }
}

#[tokio::test]
async fn connect_keeps_journal_mode_when_sqlite_database_opens_read_only() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let path = file.path().display();
    let url = format!("sqlite://{path}");
    let options = DatabaseOptions::from_url(url.into()).expect("the URL selects SQLite");
    create_rollback_journal_database(&options).await;

    for url in [
        format!("sqlite://{path}?mode=ro"),
        format!("sqlite://{path}?immutable=true"),
        format!("sqlite:file:{path}%3Fmode=ro"),
        format!("sqlite:file:{path}%3Fimmutable=1"),
    ] {
        let options = DatabaseOptions::from_url(url.into()).expect("the URL selects SQLite");
        let database = Database::connect(&options)
            .await
            .expect("a read-only runtime pool opens an existing database");
        assert_eq!(journal_mode(database.connection()).await, "delete");
        database
            .connection()
            .clone()
            .close()
            .await
            .expect("closing the pool releases the file");
    }
}

#[tokio::test]
async fn connect_creates_private_file_when_sqlite_file_is_missing() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let options =
        DatabaseOptions::from_url(format!("sqlite://{}?mode=rwc", file.path().display()).into())
            .expect("SQLite URLs can request a new database");
    let database = Database::connect(&options)
        .await
        .expect("the runtime can open a fresh SQLite database");

    assert_private_file(file.path()).await;
    database
        .connection()
        .clone()
        .close()
        .await
        .expect("the database closes before its file is removed");
}

#[tokio::test]
async fn connect_creates_private_file_through_sqlite_file_uri() {
    let file = sqlite().expect("a fresh directory isolates the new databases");
    for (authority, encoded_name, filename) in [
        ("", "absolute.sqlite3", "absolute.sqlite3"),
        ("//localhost", "escaped%2523.sqlite3", "escaped#.sqlite3"),
        ("//", "writable.sqlite3%3Fmode=rwc", "writable.sqlite3"),
    ] {
        let encoded_path = file.path().with_file_name(encoded_name);
        let path = file.path().with_file_name(filename);
        let url = format!("sqlite:file:{authority}{}", encoded_path.display());
        let options =
            DatabaseOptions::from_url(url.into()).expect("a native file URI selects SQLite");
        let admin = options
            .connect_for_migrations()
            .await
            .expect("SQLite file URIs can open migration databases");

        assert_private_file(&path).await;
        admin
            .close()
            .await
            .expect("the database closes before its file is removed");
    }
}

#[tokio::test]
async fn connect_creates_private_file_when_sqlite_path_skips_missing_directory() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let name = file
        .path()
        .file_name()
        .expect("the fixture names a database file");
    let missing = file.path().with_file_name("missing");
    let path = missing.join("..").join(name);
    let url = format!("sqlite:file:{}", path.display());
    let options = DatabaseOptions::from_url(url.into()).expect("a native file URI selects SQLite");
    let database = Database::connect(&options)
        .await
        .expect("SQLite resolves the parent step before opening the file");

    assert_private_file(file.path()).await;
    assert!(
        !missing.exists(),
        "resolving a path creates only the database file"
    );
    database
        .connection()
        .clone()
        .close()
        .await
        .expect("closing the pool releases the file");
}

#[tokio::test]
async fn connect_creates_private_file_when_sqlite_path_points_to_missing_symlink_target() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let alias = file.path().with_file_name("alias.sqlite3");
    let name = file
        .path()
        .file_name()
        .expect("the fixture names a database file");
    let target = Path::new(name);
    fs::symlink(target, &alias)
        .await
        .expect("a relative symlink makes its unresolved target observable");
    let url = format!("sqlite://{}", alias.display());
    let options = DatabaseOptions::from_url(url.into()).expect("a disk-backed URL selects SQLite");
    let admin = options
        .connect_for_migrations()
        .await
        .expect("SQLite resolves the symlink before opening the file");

    assert_private_file(file.path()).await;
    assert_eq!(
        fs::read_link(alias)
            .await
            .expect("the SQLite alias remains a symlink"),
        target,
        "creating the database preserves the configured link"
    );
    admin
        .close()
        .await
        .expect("closing the pool releases the file");
}

#[tokio::test]
async fn connect_creates_private_file_when_sqlite_path_has_trailing_separator() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let url = format!("sqlite://{}/", file.path().display());
    let options = DatabaseOptions::from_url(url.into()).expect("a disk-backed URL selects SQLite");
    let database = Database::connect(&options)
        .await
        .expect("SQLite ignores trailing path separators before opening the file");

    assert_private_file(file.path()).await;
    database
        .connection()
        .clone()
        .close()
        .await
        .expect("closing the pool releases the file");
}

#[tokio::test]
async fn connect_creates_private_file_when_sqlite_uri_has_multiple_fragment_markers() {
    let file = sqlite().expect("a fresh path isolates the new database");
    let encoded_path = file.path().with_file_name("database%2523.sqlite3");
    let path = file.path().with_file_name("database#.sqlite3");
    let url = format!(
        "sqlite:file:{}%3Fmode=rwc%23one%23two",
        encoded_path.display()
    );
    let options = DatabaseOptions::from_url(url.into()).expect("a native file URI selects SQLite");
    let admin = options
        .connect_for_migrations()
        .await
        .expect("SQLite ignores fragments and decodes escaped path bytes");

    assert_private_file(&path).await;
    admin
        .close()
        .await
        .expect("closing the pool releases the file");
}

#[tokio::test]
async fn connect_rejects_invalid_sqlite_open_options_without_creating_file() {
    let file = sqlite().expect("a fresh path exposes unintended file creation");
    for (query, expected) in [
        ("cache=wrong", "no such cache mode"),
        ("mode", "no such access mode"),
        ("mode=rwc%26cache=wrong", "no such cache mode"),
        ("mode=rwc%26mode", "no such access mode"),
    ] {
        let url = format!("sqlite:file:{}%3F{query}", file.path().display());
        let options =
            DatabaseOptions::from_url(url.into()).expect("a native file URI selects SQLite");
        let error = Database::connect(&options)
            .await
            .expect_err("SQLite rejects invalid open options");
        assert!(
            error.to_string().contains(expected),
            "operators receive the driver error that identifies the invalid option"
        );
        assert!(
            !file.path().exists(),
            "invalid open options leave the filesystem alone"
        );
    }
}

#[tokio::test]
async fn connect_keeps_sqlite_file_uri_in_memory_when_requested() {
    let file = sqlite().expect("a fresh path exposes unintended file creation");
    for suffix in [
        "?mode=memory",
        "%3Fmode=memory",
        "?vfs=memdb",
        "%3Fvfs=memdb",
    ] {
        let url = format!("sqlite:file:{}{suffix}", file.path().display());
        let options =
            DatabaseOptions::from_url(url.into()).expect("a native file URI selects SQLite");
        let database = Database::connect(&options)
            .await
            .expect("named in-memory databases can open through a pool");

        assert!(
            !file.path().exists(),
            "memory mode keeps the database off disk"
        );
        database
            .connection()
            .clone()
            .close()
            .await
            .expect("closing the pool releases the memory database");
    }
}

#[tokio::test]
async fn connect_refuses_missing_file_when_sqlite_uri_requests_existing_database() {
    let mut open_only = true;
    for (prefix, suffix) in [
        ("sqlite://", "?mode=rw"),
        ("sqlite:", "?m%6Fde=r%77"),
        ("sqlite:file:", "?mode=rw"),
        ("sqlite:file:", "%3Fmode=ro"),
        ("sqlite:file:", "%3Fmode=rw"),
        ("sqlite:file:", "%3Fmode=rwc?mode=rw"),
        ("sqlite://", "?immutable=true"),
        ("sqlite:", "?mode=rwc&immutable=0&immutable=1"),
        ("sqlite:file:", "%3Fimmutable=1"),
        ("sqlite:file:", "%3Fimmutable=YeS%26mode=rwc"),
        ("sqlite:file:", "%3F%2569mmutable=%2531%26immutable=off"),
        ("sqlite:file:", "%3Fimmutable=257suffix"),
        ("sqlite:file:", "%3Fimmutable=0x101"),
    ] {
        let runtime_file = sqlite().expect("a fresh path exposes unintended runtime creation");
        let migration_file = sqlite().expect("a fresh path exposes unintended migration creation");
        let runtime_url = format!("{prefix}{}{suffix}", runtime_file.path().display());
        let migration_url = format!("{prefix}{}{suffix}", migration_file.path().display());
        let runtime_options =
            DatabaseOptions::from_url(runtime_url.into()).expect("the URL selects SQLite");
        let migration_options =
            DatabaseOptions::from_url(migration_url.into()).expect("the URL selects SQLite");

        open_only &= Database::connect(&runtime_options).await.is_err();
        open_only &= !runtime_file.path().exists();
        open_only &= migration_options.connect_for_migrations().await.is_err();
        open_only &= !migration_file.path().exists();
    }
    assert!(
        open_only,
        "open-only URLs must refuse a connection and leave the file missing"
    );
}

#[expect(
    clippy::expect_used,
    reason = "the scenario needs a stored row in a database the runtime never opened"
)]
async fn create_rollback_journal_database(options: &DatabaseOptions) -> Uuid {
    let admin = options
        .connect_for_migrations()
        .await
        .expect("migration pools keep SQLite's rollback journal");
    let schema = Schema::new(admin.get_database_backend());
    admin
        .execute(&schema.create_table_from_entity(parent::Entity))
        .await
        .expect("the database needs a table");
    let id = Uuid::now_v7();
    parent::ActiveModel { id: Set(id) }
        .insert(&admin)
        .await
        .expect("the database needs a row");
    assert_eq!(journal_mode(&admin).await, "delete");
    admin.close().await.expect("closing releases the file");
    id
}

async fn journal_mode(connection: &DatabaseConnection) -> String {
    pragma(connection, "journal_mode").await
}

#[expect(
    clippy::expect_used,
    reason = "every SQLite connection reports its pragmas"
)]
async fn pragma<T: TryGetable>(connection: &DatabaseConnection, name: &str) -> T {
    let query = Query::select()
        .column(Alias::new(name))
        .from(Alias::new(format!("pragma_{name}")))
        .to_owned();
    connection
        .query_one(&query)
        .await
        .expect("the pragma table can be read")
        .expect("the pragma has one row")
        .try_get("", name)
        .expect("the pragma column has its documented type")
}

#[expect(
    clippy::expect_used,
    reason = "a file-backed database must persist on disk"
)]
async fn assert_private_file(path: &Path) {
    let metadata = fs::metadata(path)
        .await
        .expect("a file-backed database persists on disk");
    assert_eq!(
        metadata.permissions().mode() & 0o777,
        0o600,
        "only the owner can read or write a new database file"
    );
}
