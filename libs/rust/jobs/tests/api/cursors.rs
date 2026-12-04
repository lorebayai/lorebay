use anyhow::Result;
use chrono::Utc;
use lorebay_database::WriteError;
use lorebay_jobs::{load_job_cursor, save_job_cursor};
use sea_orm::DbErr;

use crate::helpers::test_database;

#[tokio::test]
async fn job_cursor_keeps_committed_position() -> Result<()> {
    let fixture = test_database().await?;
    let database = &fixture.database;
    let name = "sweep";
    let now = Utc::now();
    assert_eq!(
        load_job_cursor(database.connection(), name).await?,
        None,
        "a new sweep has no saved place"
    );

    database
        .write(async |transaction| {
            save_job_cursor(transaction, name, "page:1", now).await?;
            save_job_cursor(transaction, name, "page:2", now).await
        })
        .await?;
    assert_eq!(
        load_job_cursor(database.connection(), name)
            .await?
            .as_deref(),
        Some("page:2"),
        "a sweep resumes from its latest committed position"
    );

    let failure = "the sweep step failed";
    let write = database
        .write(async |transaction| {
            save_job_cursor(transaction, name, "page:3", now).await?;
            Err::<(), _>(DbErr::Custom(failure.into()))
        })
        .await;
    assert!(
        matches!(write, Err(WriteError::Operation(DbErr::Custom(message))) if message == failure),
        "the step fails after accepting the new position"
    );
    assert_eq!(
        load_job_cursor(database.connection(), name)
            .await?
            .as_deref(),
        Some("page:2"),
        "a failed step leaves the last committed position"
    );
    Ok(())
}
