use std::time::Duration;

use lorebay_http::{SERVER_FEATURE_UNSUPPORTED, SERVER_INTERNAL, SERVER_TIMEOUT};
use opentelemetry::metrics::{Counter, Histogram};
use opentelemetry::{KeyValue, global};
use rmcp::ErrorData;
use rmcp::model::{CallToolResponse, ErrorCode};
use serde_json::Value;

const UNKNOWN_TOOL: &str = "_unknown";

#[derive(Clone, Debug)]
pub(crate) struct McpMetrics {
    calls: Counter<u64>,
    duration: Histogram<f64>,
}

impl McpMetrics {
    pub(crate) fn new() -> Self {
        let meter = global::meter("lorebay-mcp");
        Self {
            calls: meter.u64_counter("lorebay.mcp.tool.calls").build(),
            duration: meter
                .f64_histogram("lorebay.mcp.tool.duration")
                .with_unit("s")
                .build(),
        }
    }

    pub(crate) fn record(&self, tool: &str, outcome: &'static str, elapsed: Duration) {
        let attributes = [
            KeyValue::new("tool", tool.to_owned()),
            KeyValue::new("outcome", outcome),
        ];
        self.calls.add(1, &attributes);
        self.duration.record(elapsed.as_secs_f64(), &attributes);
    }
}

pub(crate) fn bounded_tool(name: Option<&str>) -> &str {
    name.unwrap_or(UNKNOWN_TOOL)
}

pub(crate) fn tool_outcome(result: &Result<CallToolResponse, ErrorData>) -> &'static str {
    let response = match result {
        Ok(response) => response,
        Err(error) => {
            return if error.code == ErrorCode::INVALID_PARAMS {
                "client_error"
            } else {
                "internal_error"
            };
        }
    };
    let CallToolResponse::Complete(result) = response else {
        return "ok";
    };
    if result.is_error != Some(true) {
        return "ok";
    }
    let code = result
        .structured_content
        .as_ref()
        .and_then(|value| value.get("code"))
        .and_then(Value::as_str);
    match code {
        Some(code) if code == SERVER_TIMEOUT.code => "timeout",
        Some(code) if code == SERVER_FEATURE_UNSUPPORTED.code => "unsupported",
        Some(code)
            if code == SERVER_INTERNAL.code
                || code == "server.restored"
                || code.starts_with("storage.") =>
        {
            "internal_error"
        }
        Some(code) if is_auth_code(code) => "auth_error",
        _ => "client_error",
    }
}

fn is_auth_code(code: &str) -> bool {
    code.starts_with("auth.")
        || code.starts_with("access.")
        || code.starts_with("caller.")
        || code.starts_with("session.")
        || code.starts_with("step_up.")
        || matches!(
            code,
            "token.expired"
                | "token.held"
                | "token.revoked"
                | "token.stopped"
                | "token.waiting"
                | "token.control"
                | "token.personal_context_not_allowed"
                | "token.space_only"
                | "token.read_only"
                | "token.viewer_read_only"
        )
}

#[cfg(test)]
mod tests {
    use rmcp::ErrorData;
    use rmcp::model::{CallToolResponse, CallToolResult};
    use serde_json::json;

    use super::{bounded_tool, tool_outcome};

    #[test]
    fn tool_outcome_bounds_tool_and_outcome() {
        assert_eq!(bounded_tool(None), "_unknown");
        assert_eq!(bounded_tool(Some("list_tasks")), "list_tasks");

        let ok = CallToolResponse::Complete(CallToolResult::structured(json!({"ok": true})));
        assert_eq!(tool_outcome(&Ok(ok)), "ok");
        assert_eq!(
            tool_outcome(&Err(ErrorData::invalid_params("Unknown tool", None))),
            "client_error"
        );
        assert_eq!(
            tool_outcome(&Err(ErrorData::internal_error(
                "Request context unavailable",
                None,
            ))),
            "internal_error"
        );

        for (code, expected) in [
            ("server.timeout", "timeout"),
            ("server.feature_unsupported", "unsupported"),
            ("auth.unauthorized", "auth_error"),
            ("token.expired", "auth_error"),
            ("token.name_taken", "client_error"),
            ("token.expiry_too_long", "client_error"),
            ("token.ended", "client_error"),
            ("validation.failed", "client_error"),
            ("server.internal", "internal_error"),
            ("storage.keys_unavailable", "internal_error"),
            ("server.restored", "internal_error"),
        ] {
            let error =
                CallToolResponse::Complete(CallToolResult::structured_error(json!({"code": code})));
            assert_eq!(tool_outcome(&Ok(error)), expected, "code={code}");
        }
    }
}
