use std::env;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::HeaderMap;
use futures_util::future::BoxFuture;
use lorebay_core::{
    Caller, CallerResolver, DatabaseTransactions, LibraryInterfaces, LibrarySettings, LibraryState,
    Membership, MembershipPage, NewTenant, OperationHandle, SpaceRole, SpaceRoles, WriteRecord,
    create_tenant,
};
use lorebay_database::{Database, DatabaseOptions, begin_read};
use lorebay_server::{LocalDirectory, Server, ServerConfig};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::yield_now;
use tokio::time::timeout;

pub struct Fixture {
    pub config: ServerConfig,
    pub directory: TempDir,
    pub postgres: Option<PostgresDatabase>,
    _sqlite: Option<SqliteFile>,
}

impl Fixture {
    pub async fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let (postgres, file, url) =
            if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
                let database = postgres().await.unwrap();
                let url = database.url();
                (Some(database), None, url)
            } else {
                let file = sqlite().unwrap();
                let url = format!("sqlite:{}", file.path().display());
                (None, Some(file), url)
            };
        let config = ServerConfig::builder()
            .database_url(Some(Secret::from(url)))
            .data_directory(directory.path())
            .build();
        Self {
            config,
            directory,
            postgres,
            _sqlite: file,
        }
    }

    pub async fn close(self) {
        if let Some(database) = self.postgres {
            database.remove().await.unwrap();
        }
    }
}

pub async fn start_then_stop(config: ServerConfig) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    Server::builder(config).serve(listener, async {}).await
}

pub async fn seed_tenants(fixture: &Fixture, tenants: Vec<NewTenant>) -> Result<()> {
    let mut config = fixture.config.clone();
    config.org.bootstrap = false;
    start_then_stop(config).await?;
    let options = DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?;
    let database = Database::connect(&options).await?;
    let library = seed_library(fixture, &database).await?;
    let result = async {
        // Each tenant starts its own write entry; Core permits one tenant per entry.
        for input in tenants {
            library
                .run_write(async |write| create_tenant(write, None, input).await)
                .await?;
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    database.connection().clone().close().await?;
    result
}

struct NoIdentity;

impl CallerResolver for NoIdentity {
    fn resolve<'a>(&'a self, _headers: &'a HeaderMap) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
}

impl SpaceRoles for NoIdentity {
    fn role<'a>(
        &'a self,
        _handle: OperationHandle<'a>,
        _person: &'a str,
        _space: &'a str,
    ) -> BoxFuture<'a, Result<Option<SpaceRole>>> {
        Box::pin(async { Ok(None) })
    }

    fn memberships<'a>(
        &'a self,
        _handle: OperationHandle<'a>,
        _request: MembershipPage<'a>,
    ) -> BoxFuture<'a, Result<Vec<Membership>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

struct Transactions(Database);

impl DatabaseTransactions for Transactions {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(begin_read(self.0.connection()).await?) })
    }

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.commit().await?) })
    }

    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(self.0.begin_write().await?) })
    }

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        _record: Option<WriteRecord<'a>>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { Ok(self.0.commit_write(transaction).await?) })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}

pub async fn seed_library(fixture: &Fixture, database: &Database) -> Result<LibraryState> {
    let identity = Arc::new(NoIdentity);
    LibraryState::new(
        LibrarySettings::builder()
            .public_url(fixture.config.public_url.clone())
            .mcp_path("/mcp".to_owned())
            .server_name("test".to_owned())
            .server_version("0".to_owned())
            .authorization_server(fixture.config.public_url.clone())
            .upload_size_limit(100_u64)
            .upload_url_lifetime(Duration::from_secs(30))
            .download_url_lifetime(Duration::from_secs(30))
            .inline_content_types(Vec::new())
            .abandoned_agent_file_lifetime(Duration::from_secs(60))
            .orphaned_file_lifetime(Duration::from_secs(60))
            .build(),
        LibraryInterfaces::builder()
            .caller(identity.clone())
            .roles(identity)
            .database(Arc::new(Transactions(database.clone())))
            .storage(Arc::new(LocalDirectory::open(&fixture.config, 100).await?))
            .build(),
    )
}

pub async fn wait_for_database_lock_waiters(
    database: &DatabaseConnection,
    count: usize,
) -> Result<()> {
    timeout(Duration::from_secs(5), async {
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
                .await?;
            if waiting.len() == count {
                return Ok::<_, anyhow::Error>(());
            }
            yield_now().await;
        }
    })
    .await??;
    Ok(())
}
