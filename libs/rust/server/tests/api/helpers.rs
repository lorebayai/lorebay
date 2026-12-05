use std::env;

use lorebay_server::{OrgConfig, ServerConfig};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::Secret;
use tempfile::TempDir;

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
            .org(
                OrgConfig::builder()
                    .name(Some("Team".to_owned()))
                    .slug(Some("team".to_owned()))
                    .build(),
            )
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
