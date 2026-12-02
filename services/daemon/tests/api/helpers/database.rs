use std::env;
use std::net::{SocketAddr, TcpListener};
use std::ops::Deref;
use std::path::Path;
use std::thread;

use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};
use tempfile::TempDir;
use tokio::runtime::Builder;
use tokio::task::yield_now;
use tokio::time::timeout;

use super::TEST_TIMEOUT;
use uuid::Uuid;

const POSTGRES: &str = "postgres://lorebay_test:lorebay_test@127.0.0.1:55432";

pub struct Directory {
    directory: TempDir,
    listener: TcpListener,
    postgres: Option<String>,
}

impl From<TempDir> for Directory {
    fn from(directory: TempDir) -> Self {
        Self {
            directory,
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
            postgres: None,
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
    pub fn listener(&self) -> TcpListener {
        self.listener.try_clone().unwrap()
    }

    pub fn public_url(&self) -> String {
        format!("http://{}", self.address())
    }

    pub fn address(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    pub async fn prepare(mut self) -> Self {
        if self.postgres.is_none() && env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres")
        {
            let name = format!("lorebayd_test_{}", Uuid::now_v7().simple());
            let admin = connect_postgres("postgres").await;
            database_command(&admin, format!("CREATE DATABASE {name}")).await;
            self.postgres = Some(name);
            admin.close().await.unwrap();
        }
        self
    }

    pub fn database_url(&self) -> Option<String> {
        self.postgres
            .as_ref()
            .map(|name| format!("{POSTGRES}/{name}"))
    }

    pub async fn open_database(&self) -> DatabaseConnection {
        if let Some(name) = &self.postgres {
            return connect_postgres(name).await;
        }
        sqlite_database(&self.path().join("data/lorebay.sqlite3")).await
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let Some(name) = self.postgres.take() else {
            return;
        };
        let result = thread::spawn(move || {
            Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let admin = connect_postgres("postgres").await;
                    database_command(&admin, format!("DROP DATABASE {name} WITH (FORCE)")).await;
                    admin.close().await.unwrap();
                });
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

async fn connect_postgres(name: &str) -> DatabaseConnection {
    let mut options = ConnectOptions::new(format!("{POSTGRES}/{name}"));
    options.max_connections(1).sqlx_logging(false);
    Database::connect(options)
        .await
        .expect("Postgres is required at 127.0.0.1:55432")
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no CREATE/DROP DATABASE builder; names are generated UUID identifiers"
)]
async fn database_command(database: &DatabaseConnection, sql: String) {
    database.execute_unprepared(&sql).await.unwrap();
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
