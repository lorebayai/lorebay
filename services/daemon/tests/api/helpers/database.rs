use std::env;
use std::fs;
use std::net::{SocketAddr, TcpListener};
use std::ops::Deref;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::thread;

use anyhow::{Result, ensure};
use chrono::{TimeDelta, Utc};
use lorebay_testkit::DbBackend;
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteTemplate, postgres};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use tokio::process::Command;
use tokio::runtime::Builder;
use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::task::yield_now;
use tokio::time::timeout;
use uuid::Uuid;

use super::{STARTUP_TIMEOUT, Server, TEST_TIMEOUT, list_page, namespace_path};

pub async fn grant_org_admin(server: &Server, person: &Value, username: &str) {
    let people = list_page(server, person, &namespace_path("/people"), &[]).await;
    let id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == username)
        .unwrap()["id"]
        .as_str()
        .unwrap();
    promote_person_admin(&server.directory, id).await;
}

/// Leaves the space with no Owner, which no `lorebayd` operation does.
pub async fn demote_space_owners(server: &Server, space_id: &str) {
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("member"))
                .value(Alias::new("role"), "contributor")
                .value(Alias::new("own_role"), "contributor")
                .and_where(Expr::col(Alias::new("space_id")).eq(Uuid::parse_str(space_id).unwrap()))
                .and_where(Expr::col(Alias::new("role")).eq("owner"))
                .to_owned(),
        )
        .await
        .unwrap();
}

pub async fn grant_reach(server: &Server, person: &Value, username: &str) {
    let people = list_page(server, person, &namespace_path("/people"), &[]).await;
    let id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == username)
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_person"))
                .value(Alias::new("reach"), true)
                .and_where(Expr::col(Alias::new("id")).eq(Uuid::parse_str(id).unwrap()))
                .to_owned(),
        )
        .await
        .unwrap();
}

pub struct Directory {
    directory: TempDir,
    listener: TcpListener,
    postgres: Option<PostgresDatabase>,
    prepared: bool,
}

impl From<TempDir> for Directory {
    fn from(directory: TempDir) -> Self {
        Self {
            directory,
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
            postgres: None,
            prepared: false,
        }
    }
}

impl Deref for Directory {
    type Target = TempDir;

    fn deref(&self) -> &Self::Target {
        &self.directory
    }
}

impl Directory {
    pub async fn with_backend(backend: DbBackend) -> Self {
        let mut directory = Self::from(TempDir::new().unwrap());
        if matches!(backend, DbBackend::Postgres) {
            directory.postgres = Some(migrated_postgres().await.unwrap());
        }
        directory.prepared = true;
        directory
    }

    pub fn listener(&self) -> TcpListener {
        self.listener.try_clone().unwrap()
    }

    pub fn public_url(&self) -> String {
        format!("http://{}", self.address())
    }

    pub fn address(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    pub async fn prepare(self) -> Self {
        self.prepare_with(postgres).await
    }

    pub async fn prepare_migrated(self) -> Self {
        self.prepare_with(migrated_postgres).await
    }

    async fn prepare_with(
        mut self,
        create: impl AsyncFnOnce() -> anyhow::Result<PostgresDatabase>,
    ) -> Self {
        if !self.prepared
            && self.postgres.is_none()
            && env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres")
        {
            self.postgres = Some(create().await.unwrap());
        }
        self.prepared = true;
        self
    }

    pub fn database_url(&self) -> Option<String> {
        self.postgres.as_ref().map(PostgresDatabase::url)
    }

    pub async fn open_database(&self) -> DatabaseConnection {
        if let Some(database) = &self.postgres {
            return connect_postgres(&database.url()).await;
        }
        sqlite_database(&self.path().join("data/lorebay.sqlite3")).await
    }
}

pub async fn promote_person_admin(directory: &Directory, person_id: &str) {
    // A direct write grants the role without an admin's sign-in, which would add a session to the scenario.
    let database = directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("account_person"))
                .value(Alias::new("role"), "admin")
                .and_where(
                    Expr::col(Alias::new("person_id")).eq(Uuid::parse_str(person_id).unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

impl Drop for Directory {
    fn drop(&mut self) {
        let Some(database) = self.postgres.take() else {
            return;
        };
        let result = thread::spawn(move || {
            Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async { timeout(STARTUP_TIMEOUT, database.remove()).await })
                .unwrap()
                .unwrap();
        })
        .join();
        assert!(result.is_ok(), "could not remove Postgres test database");
    }
}

pub async fn sqlite_database(path: &Path) -> DatabaseConnection {
    let filename = path.to_owned();
    let mut options = ConnectOptions::new("sqlite://");
    options
        .sqlx_logging(false)
        .map_sqlx_sqlite_opts(move |sqlite| {
            sqlite
                .filename(&filename)
                .create_if_missing(true)
                .foreign_keys(false)
        });
    Database::connect(options).await.unwrap()
}

pub(super) async fn daemon_sqlite(directory: &Path) -> Result<()> {
    static TEMPLATE: SqliteTemplate = SqliteTemplate::new();
    if directory.try_exists()? {
        return Ok(());
    }
    fs::DirBuilder::new().mode(0o700).create(directory)?;
    TEMPLATE
        .copy_to(&directory.join("lorebay.sqlite3"), async |path| {
            migrate_daemon(&format!("sqlite:{}", path.display())).await
        })
        .await
}

async fn migrated_postgres() -> Result<PostgresDatabase> {
    static TEMPLATE: PostgresTemplate = PostgresTemplate::new();
    TEMPLATE.copy(migrate_daemon).await
}

async fn migrate_daemon(url: &str) -> Result<()> {
    let directory = tempdir()?;
    let config = directory.path().join("config.json");
    fs::write(
        &config,
        json!({
            "data_directory": directory.path().join("data"),
            "database_url": url,
            "identity": {"hash_key": Server::TEST_HASH_KEY},
            "org": {"bootstrap": false}
        })
        .to_string(),
    )?;
    // Removing an absent address runs startup migrations before tenant and key creation.
    let output = timeout(
        STARTUP_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(config)
            .args(["allowlist", "remove", "fixture@example.test"])
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(
        output.status.success(),
        "could not migrate the daemon fixture: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

async fn connect_postgres(url: &str) -> DatabaseConnection {
    let mut options = ConnectOptions::new(url);
    options.max_connections(1).sqlx_logging(false);
    Database::connect(options)
        .await
        .expect("the scenario's database accepts connections")
}

static EVENT_LOG_VISIBILITY: RwLock<()> = RwLock::const_new(());

/// Lets event log consumers see commits while no Postgres test holds an old transaction open.
pub async fn observe_postgres_event_log() -> RwLockReadGuard<'static, ()> {
    EVENT_LOG_VISIBILITY.read().await
}

/// Blocks event log readers while this test keeps a Postgres transaction open in the shared cluster.
pub async fn pause_postgres_event_log() -> RwLockWriteGuard<'static, ()> {
    EVENT_LOG_VISIBILITY.write().await
}

pub async fn wait_for_postgres_locks(database: &DatabaseConnection, expected: usize) {
    timeout(TEST_TIMEOUT, async {
        loop {
            let waiting = database
                .query_all(
                    Query::select()
                        .column(Alias::new("pid"))
                        .from(Alias::new("pg_stat_activity"))
                        .and_where(
                            Expr::col(Alias::new("datname"))
                                .eq(Func::cust(Alias::new("current_database"))),
                        )
                        .and_where(Expr::col(Alias::new("wait_event_type")).eq("Lock")),
                )
                .await
                .unwrap();
            if waiting.len() == expected {
                break;
            }
            yield_now().await;
        }
    })
    .await
    .unwrap();
}

pub async fn inject_legacy_personal_context_text(server: &Server, person_id: &str, text: &str) {
    // Write-only setup simulating a legacy row containing un-sanitized secrets or hidden chars.
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_personal_context"))
                .value(Alias::new("text"), text)
                .and_where(
                    Expr::col(Alias::new("person_id")).eq(Uuid::parse_str(person_id).unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}

pub async fn backdate_device_last_signed_in(server: &Server, account: &str, device_hash: &str) {
    let database = server.directory.open_database().await;
    let cutoff = Utc::now() - TimeDelta::days(401);
    database
        .execute(
            &Query::update()
                .table(Alias::new("device"))
                .value(Alias::new("last_signed_in_at"), cutoff.fixed_offset())
                .and_where(
                    Expr::col(Alias::new("account_id")).eq(Uuid::parse_str(account).unwrap()),
                )
                .and_where(Expr::col(Alias::new("device_hash")).eq(device_hash))
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
}
