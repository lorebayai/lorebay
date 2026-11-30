use sea_orm_migration::sea_orm::DbBackend;

use helpers::{Fixture, assert_rollback, assert_schema, migrate};

#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Fixture failures must fail the functional CLI scenario"
)]
mod helpers;

#[tokio::test]
async fn migrate_applies_both_schemas() {
    for backend in [DbBackend::Sqlite, DbBackend::Postgres] {
        let fixture = Fixture::new(backend).await;
        let url = fixture.url.clone();
        let database = fixture.database.clone();
        let result = tokio::spawn(async move {
            for _ in 0..2 {
                migrate(&url, true).await;
                assert_schema(&database).await;
            }
        })
        .await;
        fixture.finish().await;
        result.unwrap();
    }
}

#[tokio::test]
async fn migrate_rolls_back_both_schemas_when_library_fails() {
    assert_rollback("space_task").await;
}

#[tokio::test]
async fn migrate_rolls_back_both_schemas_when_product_fails() {
    assert_rollback("oauth_client").await;
}
