use sea_orm_migration::sea_orm::sea_query::{Alias, ColumnDef, Expr, ExprTrait, Query, Table};
use sea_orm_migration::sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend};
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::timeout;
use uuid::Uuid;

const POSTGRES: &str = "postgres://lorebay_test:lorebay_test@127.0.0.1:55432";
const TIMEOUT: Duration = Duration::from_secs(30);

pub async fn assert_rollback(conflict: &'static str) {
    for backend in [DbBackend::Sqlite, DbBackend::Postgres] {
        let fixture = Fixture::new(backend).await;
        let url = fixture.url.clone();
        let database = fixture.database.clone();
        let result = tokio::spawn(async move {
            database
                .execute(
                    Table::create()
                        .table(Alias::new(conflict))
                        .col(ColumnDef::new(Alias::new("marker")).text()),
                )
                .await
                .unwrap();
            database
                .execute(
                    Query::insert()
                        .into_table(Alias::new(conflict))
                        .columns([Alias::new("marker")])
                        .values_panic(["preserved".into()]),
                )
                .await
                .unwrap();
            migrate(&url, false).await;
            assert_eq!(tables(&database).await, [conflict]);
            let marker = database
                .query_one(
                    Query::select()
                        .column(Alias::new("marker"))
                        .from(Alias::new(conflict)),
                )
                .await
                .unwrap()
                .unwrap();
            assert_eq!(marker.try_get::<String>("", "marker").unwrap(), "preserved");
            database
                .execute(Table::drop().table(Alias::new(conflict)))
                .await
                .unwrap();
            migrate(&url, true).await;
            assert_eq!(tables(&database).await.len(), 18);
        })
        .await;
        fixture.finish().await;
        result.unwrap();
    }
}

pub async fn migrate(url: &str, succeeds: bool) {
    let output = timeout(
        TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_prepare-lorebay-entity-database"))
            .arg(url)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        output.status.success(),
        succeeds,
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    if !succeeds {
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("already exists"), "{error}");
    }
}

pub async fn tables(database: &DatabaseConnection) -> Vec<String> {
    let mut query = Query::select();
    if database.get_database_backend() == DbBackend::Postgres {
        query
            .column(Alias::new("table_name"))
            .from((Alias::new("information_schema"), Alias::new("tables")))
            .and_where(Expr::col(Alias::new("table_schema")).eq("public"));
    } else {
        query
            .expr_as(Expr::col(Alias::new("name")), Alias::new("table_name"))
            .from(Alias::new("sqlite_master"))
            .and_where(Expr::col(Alias::new("type")).eq("table"));
    }
    let mut names: Vec<String> = database
        .query_all(&query)
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get("", "table_name").unwrap())
        .collect();
    names.sort();
    names
}

pub struct Fixture {
    pub database: DatabaseConnection,
    pub url: String,
    postgres_database: Option<String>,
    _directory: TempDir,
}

impl Fixture {
    #[expect(
        clippy::disallowed_methods,
        reason = "SeaQuery has no CREATE DATABASE statement; the identifier is a generated UUID"
    )]
    pub async fn new(backend: DbBackend) -> Self {
        let directory = TempDir::new().unwrap();
        let (url, postgres_database) = if backend == DbBackend::Postgres {
            let name = format!("migration_{}", Uuid::now_v7().simple());
            let admin = Database::connect(format!("{POSTGRES}/postgres"))
                .await
                .expect("Start the documented Postgres test service on port 55432");
            admin
                .execute_unprepared(&format!("CREATE DATABASE {name}"))
                .await
                .unwrap();
            admin.close().await.unwrap();
            (format!("{POSTGRES}/{name}"), Some(name))
        } else {
            (
                format!(
                    "sqlite://{}?mode=rwc",
                    directory.path().join("database.sqlite3").display()
                ),
                None,
            )
        };
        let database = Database::connect(&url).await.unwrap();
        Self {
            database,
            url,
            postgres_database,
            _directory: directory,
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "SeaQuery has no DROP DATABASE statement; the identifier is a generated UUID"
    )]
    pub async fn finish(self) {
        self.database.close().await.unwrap();
        if let Some(name) = self.postgres_database {
            let admin = Database::connect(format!("{POSTGRES}/postgres"))
                .await
                .unwrap();
            admin
                .execute_unprepared(&format!("DROP DATABASE {name} WITH (FORCE)"))
                .await
                .unwrap();
            admin.close().await.unwrap();
        }
    }
}

pub async fn assert_schema(database: &DatabaseConnection) {
    assert_eq!(tables(database).await.len(), 18);
    for (history, expected) in [
        ("space_migration", "m20261125_000001_create_space_tables"),
        ("seaql_migrations", "m20261125_000001_create_product_tables"),
    ] {
        let rows = database
            .query_all(
                Query::select()
                    .column(Alias::new("version"))
                    .from(Alias::new(history)),
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].try_get::<String>("", "version").unwrap(), expected);
    }
}
