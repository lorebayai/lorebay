use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{
    AUTH_UNAUTHORIZED, CLI_SIGN_IN_ENDED, IDEMPOTENCY_IN_PROGRESS, REQUEST_TIMEOUT,
    REQUEST_TOO_MANY_UPLOADS, SESSION_ENDED,
};

/// Optional best-effort observer for authenticated agent write outcomes.
///
/// A refusal of a call that names its target by key may carry the space or no target.
pub trait WriteOutcomeObserver: Send + Sync {
    fn observe(&self, outcome: AgentWriteOutcome) -> BoxFuture<'_, anyhow::Result<()>>;
}

/// Outcome reported for a completed authenticated agent write call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AgentWriteOutcomeKind {
    /// A domain or validation refusal carrying only its problem code.
    Refused { code: String },
    /// A committed 2xx `done` or `waiting` write.
    Succeeded,
}

/// Non-sensitive summary of one completed authenticated agent write.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentWriteOutcome {
    pub tenant_id: Uuid,
    pub agent_sign_in_id: Uuid,
    pub agent_id: Option<Uuid>,
    pub vendor_code: Option<String>,
    pub operation: &'static str,
    pub target_id: Option<Uuid>,
    pub outcome: AgentWriteOutcomeKind,
    pub occurred_at: DateTime<Utc>,
    pub replayed: bool,
}

/// Per-call observation trace collected while an authenticated agent write runs.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteOutcomeTrace {
    #[builder(default = None)]
    pub tenant_id: Option<Uuid>,
    #[builder(default = None)]
    pub agent_sign_in_id: Option<Uuid>,
    #[builder(default = None)]
    pub agent_id: Option<Uuid>,
    #[builder(default = None)]
    pub vendor_code: Option<String>,
    #[builder(default = None)]
    pub operation: Option<&'static str>,
    #[builder(default = None)]
    pub target_id: Option<Uuid>,
    #[builder(default = false)]
    pub replayed: bool,
    #[builder(default = false)]
    pub bulk: bool,
    #[builder(default = None)]
    pub refusal_code: Option<&'static str>,
}

/// Runs `future` with a task-local write-outcome trace and returns the final snapshot.
pub async fn scope_write_outcome<F: Future>(
    initial: WriteOutcomeTrace,
    future: F,
) -> (F::Output, WriteOutcomeTrace) {
    let slot = Arc::new(Mutex::new(initial));
    let output = WRITE_OUTCOME.scope(Arc::clone(&slot), future).await;
    let trace = slot
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    (output, trace)
}

/// Records the authenticated agent sign-in facts on the active trace; no-op outside a scope.
pub fn record_write_actor(
    tenant_id: Uuid,
    agent_sign_in_id: Uuid,
    agent_id: Option<Uuid>,
    vendor_code: Option<String>,
) {
    with_trace(|trace| {
        trace.tenant_id = Some(tenant_id);
        trace.agent_sign_in_id = Some(agent_sign_in_id);
        trace.agent_id = agent_id;
        trace.vendor_code = vendor_code;
    });
}

/// Updates the active trace's agent ID once an agent is selected, created, or resolved.
pub fn record_write_agent(agent_id: Option<Uuid>) {
    with_trace(|trace| {
        trace.agent_id = agent_id;
    });
}

/// Records the exact operation name, replacing any route-level fallback.
pub fn record_write_operation(operation: &'static str) {
    with_trace(|trace| {
        trace.operation = Some(operation);
    });
}

/// Records the canonical resolved primary target UUID for the active write.
pub fn record_write_target(target_id: Option<Uuid>) {
    if let Some(id) = target_id {
        with_trace(|trace| {
            trace.target_id = Some(id);
        });
    }
}

/// Records a fallback primary target UUID without replacing an already resolved object UUID.
pub fn record_write_target_if_unset(target_id: Option<Uuid>) {
    if let Some(id) = target_id {
        with_trace(|trace| {
            if trace.target_id.is_none() {
                trace.target_id = Some(id);
            }
        });
    }
}

/// Records the canonical primary target UUID only when the active trace matches `operation`.
pub fn record_write_target_for(operation: &'static str, target_id: Option<Uuid>) {
    if let Some(id) = target_id {
        with_trace(|trace| {
            if trace.operation == Some(operation) {
                trace.target_id = Some(id);
            }
        });
    }
}

/// Marks the active write as having answered from a previously recorded idempotency run.
pub fn mark_write_replayed() {
    with_trace(|trace| {
        trace.replayed = true;
    });
}

/// Marks the active call as a bulk write so no outcome is emitted for it.
pub fn mark_write_bulk() {
    with_trace(|trace| {
        trace.bulk = true;
    });
}

/// Records a domain refusal problem code when a write returns a non-error response without committing.
pub fn record_write_refusal_code(code: &'static str) {
    with_trace(|trace| {
        trace.refusal_code = Some(code);
    });
}

/// Returns whether an HTTP refusal status and problem code should be observed.
pub fn is_observed_refusal(status: u16, code: &str) -> bool {
    if !(400..500).contains(&status) || matches!(status, 401 | 408 | 429) {
        return false;
    }
    if code == IDEMPOTENCY_IN_PROGRESS.code {
        return false;
    }
    if status == 403 && (code.starts_with("caller.") || code == "agent.disconnected") {
        return false;
    }
    true
}

/// Returns whether an MCP problem code should be observed when no HTTP status is attached.
pub fn is_observed_refusal_code(code: &str) -> bool {
    if code.starts_with("caller.") || code.starts_with("server.") {
        return false;
    }
    !matches!(
        code,
        c if c == AUTH_UNAUTHORIZED.code
            || c == CLI_SIGN_IN_ENDED.code
            || c == SESSION_ENDED.code
            || c == REQUEST_TIMEOUT.code
            || c == REQUEST_TOO_MANY_UPLOADS.code
            || c == IDEMPOTENCY_IN_PROGRESS.code
    ) && !matches!(
        code,
        "agent_sign_in.ended"
            | "agent_sign_in.too_many_connects"
            | "agent.disconnected"
            | "agent.too_many_writes"
            | "sign_in.failed"
            | "sign_in.locked"
            | "sign_in.too_many_app_checks"
            | "storage.keys_unavailable"
            | "suggestion.too_many"
            | "token.expired"
            | "token.revoked"
            | "token.stopped"
    )
}

/// Dispatches `outcome` on a background task; failures and panics are logged at `WARN` only.
pub fn dispatch_write_outcome(
    observer: Option<&Arc<dyn WriteOutcomeObserver>>,
    outcome: AgentWriteOutcome,
) {
    let Some(observer) = observer.cloned() else {
        return;
    };
    tokio::spawn(async move {
        let operation = outcome.operation;
        let run = catch_unwind(AssertUnwindSafe(|| observer.observe(outcome)));
        match run {
            Ok(future) => match AssertUnwindSafe(future).catch_unwind().await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(operation, %error, "write outcome observer failed");
                }
                Err(_) => {
                    tracing::warn!(operation, "write outcome observer panicked");
                }
            },
            Err(_) => {
                tracing::warn!(operation, "write outcome observer panicked");
            }
        }
    });
}

fn with_trace(update: impl FnOnce(&mut WriteOutcomeTrace)) {
    let _ = WRITE_OUTCOME.try_with(|slot| {
        let mut guard = slot.lock().unwrap_or_else(|error| error.into_inner());
        update(&mut guard);
    });
}

tokio::task_local! {
    static WRITE_OUTCOME: Arc<Mutex<WriteOutcomeTrace>>;
}

#[cfg(test)]
mod tests {
    use super::{is_observed_refusal, is_observed_refusal_code};

    #[test]
    fn refusal_filters_include_domain_errors_and_exclude_transport_and_auth_errors() {
        let cases = [
            (200, "ok", false, true),
            (400, "validation.malformed", true, true),
            (401, "auth.unauthorized", false, false),
            (401, "agent_sign_in.ended", false, false),
            (401, "cli_sign_in.ended", false, false),
            (401, "session.ended", false, false),
            (401, "sign_in.failed", false, false),
            (401, "token.expired", false, false),
            (401, "token.revoked", false, false),
            (401, "token.stopped", false, false),
            (403, "access.role_not_allowed", true, true),
            (403, "caller.person_only", false, false),
            (403, "caller.browser_only", false, false),
            (403, "agent.disconnected", false, false),
            (404, "task.not_found", true, true),
            (408, "request.timeout", false, false),
            (409, "agent.name_taken", true, true),
            (409, "request.already_withdrawn", true, true),
            (422, "validation.failed", true, true),
            (429, "agent.too_many_writes", false, false),
            (429, "agent_sign_in.too_many_connects", false, false),
            (429, "request.too_many_uploads", false, false),
            (429, "sign_in.locked", false, false),
            (429, "sign_in.too_many_app_checks", false, false),
            (429, "suggestion.too_many", false, false),
            (500, "server.internal", false, false),
            (501, "server.feature_unsupported", false, false),
            (503, "idempotency.in_progress", false, false),
            (503, "server.timeout", false, false),
            (503, "storage.keys_unavailable", false, false),
        ];

        for (status, code, expect_http, expect_code) in cases {
            assert_eq!(
                is_observed_refusal(status, code),
                expect_http,
                "is_observed_refusal({status}, {code})"
            );
            assert_eq!(
                is_observed_refusal_code(code),
                expect_code,
                "is_observed_refusal_code({code})"
            );
        }
    }
}
