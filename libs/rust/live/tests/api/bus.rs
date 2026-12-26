use std::sync::Arc;

use anyhow::Result;
use lorebay_core::LiveBus;
use lorebay_database::Database;
#[cfg(feature = "postgres")]
use lorebay_database::{Backend, DatabaseOptions};
use lorebay_live::InProcessLiveBus;
#[cfg(feature = "postgres")]
use lorebay_live::PostgresLiveBus;

use crate::helpers::{TestDatabase, test_database};

lorebay_testkit::conformance_live_bus!(two_processes);

async fn two_processes() -> Result<([(Arc<dyn LiveBus>, Database); 2], TestDatabase)> {
    let db = test_database().await?;
    #[cfg(feature = "postgres")]
    if db.database.backend() == Backend::Postgres {
        let peer = Database::connect(&DatabaseOptions::from_url(db.url.clone())?).await?;
        let first: Arc<dyn LiveBus> = Arc::new(PostgresLiveBus::new(
            db.database.clone(),
            db.url.clone(),
            100,
        ));
        let second: Arc<dyn LiveBus> =
            Arc::new(PostgresLiveBus::new(peer.clone(), db.url.clone(), 100));
        return Ok(([(first, db.database.clone()), (second, peer)], db));
    }
    let bus: Arc<dyn LiveBus> = Arc::new(InProcessLiveBus::new(100));
    Ok((
        [
            (Arc::clone(&bus), db.database.clone()),
            (bus, db.database.clone()),
        ],
        db,
    ))
}
