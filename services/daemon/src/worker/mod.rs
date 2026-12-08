use std::sync::Arc;
use std::time::Duration;

use lorebay_jobs::Job;
use lorebay_server::ServerConfig;

use abandoned_agent_files::AbandonedAgentFiles;
use local_leftovers::LocalLeftovers;
use orphaned_files::OrphanedFiles;

pub(crate) fn jobs(config: &ServerConfig) -> Vec<Arc<dyn Job>> {
    let interval = Duration::from_secs(config.file_cleanup_interval_seconds);
    vec![
        Arc::new(AbandonedAgentFiles { interval }),
        Arc::new(OrphanedFiles { interval }),
        Arc::new(LocalLeftovers {
            interval,
            lifetime: Duration::from_secs(config.orphaned_file_lifetime_seconds),
        }),
    ]
}

const LEASE_CLASS: i32 = 0x6c62_7964;

mod abandoned_agent_files;
mod local_leftovers;
mod orphaned_files;
