use std::env;
use std::sync::OnceLock;

use lorebay_database::{Database, DatabaseOptions};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::Secret;
use sea_orm::{ConnectionTrait, DatabaseConnection, Schema};

pub use lorebay_database::Backend;

pub struct TestDatabase {
    pub database: Database,
    pub admin: DatabaseConnection,
    pub url: Secret<String>,
    _guard: DatabaseGuard,
}

/// Reads `LOREBAY_TEST_DATABASE` once; anything but `postgres` runs on SQLite.
pub fn backend() -> Backend {
    static BACKEND: OnceLock<Backend> = OnceLock::new();
    *BACKEND.get_or_init(|| match env::var("LOREBAY_TEST_DATABASE").as_deref() {
        Ok("postgres") => Backend::Postgres,
        _ => Backend::Sqlite,
    })
}

#[expect(
    clippy::expect_used,
    reason = "a scenario requires a fresh database and its fixture schema"
)]
pub async fn test_database() -> TestDatabase {
    let (url, guard) = match backend() {
        Backend::Postgres => {
            let database = postgres().await.expect("each test needs its own database");
            (
                database.url(),
                DatabaseGuard::Postgres {
                    _database: database,
                },
            )
        }
        Backend::Sqlite => {
            let file = sqlite().expect("each test needs its own database file");
            (
                format!("sqlite://{}", file.path().display()),
                DatabaseGuard::Sqlite { _file: file },
            )
        }
    };
    let url = Secret::from(url);
    let options = DatabaseOptions::from_url(url.clone()).expect("both test backends are supported");
    let admin = options
        .connect_for_migrations()
        .await
        .expect("schema setup needs a read-write connection");
    let schema = Schema::new(admin.get_database_backend());
    admin
        .execute(&schema.create_table_from_entity(parent::Entity))
        .await
        .expect("the foreign key needs a parent table");
    admin
        .execute(&schema.create_table_from_entity(child::Entity))
        .await
        .expect("the foreign key belongs to the child table");
    let database = Database::connect(&options)
        .await
        .expect("writes need the runtime pool");
    TestDatabase {
        database,
        admin,
        url,
        _guard: guard,
    }
}

pub mod child {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "child")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub parent_id: Uuid,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(
            belongs_to = "super::parent::Entity",
            from = "Column::ParentId",
            to = "super::parent::Column::Id",
            on_update = "NoAction",
            on_delete = "NoAction"
        )]
        Parent,
    }

    impl Related<super::parent::Entity> for Entity {
        fn to() -> RelationDef {
            Relation::Parent.def()
        }
    }

    impl ActiveModelBehavior for ActiveModel {}
}

pub mod parent {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "parent")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {
        #[sea_orm(has_many = "super::child::Entity")]
        Child,
    }

    impl Related<super::child::Entity> for Entity {
        fn to() -> RelationDef {
            Relation::Child.def()
        }
    }

    impl ActiveModelBehavior for ActiveModel {}
}

enum DatabaseGuard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}
