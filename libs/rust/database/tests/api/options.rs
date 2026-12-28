use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use lorebay_config::{Checks, DURATION_RANGE, DurationText};
use lorebay_database::{Backend, CapacityConfig, Database, DatabaseOptions, is_database_timeout};
use lorebay_testkit::database::sqlite;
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
