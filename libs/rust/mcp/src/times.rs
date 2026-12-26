use lorebay_http::ApiTime;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::Value;

/// Converts integer epoch-millisecond timestamps in a tool result to RFC 3339 strings.
pub(crate) fn convert_result(result: &mut CallToolResult) {
    if let Some(content) = result.structured_content.as_mut() {
        convert_value(content);
    }
    for block in &mut result.content {
        if let ContentBlock::Text(text) = block
            && let Ok(mut parsed @ Value::Object(_)) = serde_json::from_str::<Value>(&text.text)
        {
            if convert_value(&mut parsed) {
                text.text = parsed.to_string();
            }
            break;
        }
    }
}

/// Walks a JSON value and formats integer timestamp fields as RFC 3339 UTC strings.
pub(crate) fn convert_value(value: &mut Value) -> bool {
    match value {
        Value::Object(fields) => {
            let mut changed = false;
            for (key, field) in fields {
                if is_time_key(key)
                    && let Some(millis) = field.as_i64()
                    && let Some(time) = ApiTime::from_millis(millis)
                {
                    *field = Value::String(time.wire_value());
                    changed = true;
                } else {
                    changed |= convert_value(field);
                }
            }
            changed
        }
        Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= convert_value(item);
            }
            changed
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

fn is_time_key(key: &str) -> bool {
    key.ends_with("_at") || matches!(key, "at" | "server_time")
}
