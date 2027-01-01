use std::error::Error;
use std::fmt::Display;
use std::future::Future;
use std::sync::{Arc, Mutex};

use lorebay_database::is_database_timeout;
use lorebay_problem::Problem;

use crate::{server_internal, server_timeout};

/// Records the cause of a server failure for the active request, or logs it outside any request.
pub fn record_server_error(operation: &'static str, cause: impl Display) {
    let mut entry = Some(format!("{operation}: {cause}"));
    let recorded = SERVER_ERROR.try_with(|slot| {
        let mut guard = slot.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(entry) = entry.take() {
            match &mut *guard {
                Some(existing) => {
                    existing.push_str("; ");
                    existing.push_str(&entry);
                }
                None => *guard = Some(entry),
            }
        }
    });
    if recorded.is_err()
        && let Some(entry) = entry
    {
        tracing::error!(error = %entry, "server error");
    }
}

/// Maps an unexpected failure to a `503` timeout or a `500` internal problem, recording its cause.
pub fn internal_problem(error: &(dyn Error + 'static), operation: &'static str) -> Problem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout()
    } else {
        record_server_error(operation, error);
        server_internal()
    }
}

pub(crate) async fn scope_server_error<F: Future>(future: F) -> (F::Output, Option<String>) {
    let slot = Arc::new(Mutex::new(None));
    let output = SERVER_ERROR.scope(slot.clone(), future).await;
    let error = slot
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    (output, error)
}

tokio::task_local! {
    static SERVER_ERROR: Arc<Mutex<Option<String>>>;
}
