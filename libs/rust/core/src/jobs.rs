use std::sync::Arc;

use lorebay_jobs::Job;
use lorebay_types::SystemClock;

use crate::retention::ExportRetentionJob;
use crate::{
    BuildExportsJob, ChangeGoalHealthJob, EndAbandonedStoresJob, EventRetentionJob,
    IndexFileTextsJob, PreviewBackfillJob, PreviewDispatchJob, RequestRemindersJob,
    RevokeExportsJob, SettleHeldDecisionsJob,
};

/// Core's background jobs, including event retention, export generation, previews and reminders.
pub fn jobs() -> Vec<Arc<dyn Job>> {
    let mut jobs: Vec<Arc<dyn Job>> = vec![
        Arc::new(ChangeGoalHealthJob),
        Arc::new(SettleHeldDecisionsJob),
        Arc::new(BuildExportsJob),
        Arc::new(ExportRetentionJob),
        Arc::new(RevokeExportsJob),
        Arc::new(RequestRemindersJob),
        Arc::new(EventRetentionJob::new(Arc::new(SystemClock))),
        Arc::new(EndAbandonedStoresJob::new(Arc::new(SystemClock))),
        Arc::new(PreviewDispatchJob),
        Arc::new(PreviewBackfillJob),
        Arc::new(IndexFileTextsJob),
    ];
    jobs.extend(crate::task_time_jobs());
    jobs
}
