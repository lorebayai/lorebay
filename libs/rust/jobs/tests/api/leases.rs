use std::sync::Arc;

use anyhow::Result;
use lorebay_jobs::JobLeases;

use crate::helpers::{TestDatabase, test_database};

lorebay_testkit::conformance_job_leases!(two_processes);

async fn two_processes() -> Result<([Arc<dyn JobLeases>; 2], TestDatabase)> {
    let database = test_database().await?;
    let (first, second) = database.leases_for_two_processes();
    Ok(([first, second], database))
}
