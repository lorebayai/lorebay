use std::error::Error as StdError;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Error as JsonError;
use serde_path_to_error::{Error as PathError, Segment};
use thiserror::Error;
use typed_builder::TypedBuilder;

#[derive(Debug, Error)]
pub enum BodyRejection {
    #[error("Bad Request")]
    InvalidBody(Vec<FieldError>),
    #[error("Payload Too Large")]
    PayloadTooLarge,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FieldError {
    pub field: String,
    pub code: String,
    pub message: String,
}

/// Internal causes have no field in the wire representation.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProblemDetails {
    #[serde(rename = "type")]
    pub problem_type: &'static str,
    pub title: String,
    pub status: u16,
    pub code: &'static str,
    pub errors: Vec<FieldError>,
}

impl IntoResponse for ProblemDetails {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (
            status,
            [(header::CONTENT_TYPE, PROBLEM_MEDIA_TYPE)],
            Json(self),
        )
            .into_response()
    }
}

/// Reports rejected JSON fields without echoing values and distinguishes oversized request bodies.
pub fn invalid_json(error: JsonRejection) -> BodyRejection {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return BodyRejection::PayloadTooLarge;
    }
    if let JsonRejection::JsonDataError(error) = &error {
        let mut source: &(dyn StdError + 'static) = error;
        loop {
            if let Some(error) = source.downcast_ref::<PathError<JsonError>>() {
                if let Some(field) = json_field_error(error) {
                    return BodyRejection::InvalidBody(vec![field]);
                }
                break;
            }
            let Some(next) = source.source() else {
                break;
            };
            source = next;
        }
    }
    BodyRejection::InvalidBody(vec![
        FieldError::builder()
            .field("body")
            .code("invalid")
            .message("Expected a JSON object with the required fields.")
            .build(),
    ])
}

fn json_field_error(error: &PathError<JsonError>) -> Option<FieldError> {
    let message = error.inner().to_string();
    let named = |prefix| {
        message
            .strip_prefix(prefix)?
            .split_once('`')
            .map(|(name, _)| name)
    };
    let (field, code, message) = if let Some(field) = named("missing field `") {
        (field, "required", format!("`{field}` is required."))
    } else if message.starts_with("unknown field `") {
        let field = error
            .path()
            .iter()
            .rev()
            .find_map(|segment| match segment {
                Segment::Map { key } => Some(key.as_str()),
                _ => None,
            })?;
        (field, "invalid", format!("`{field}` is not accepted."))
    } else {
        let Segment::Map { key: field } = error.path().iter().next()? else {
            return None;
        };
        let expected = message
            .rsplit_once(", expected ")
            .map(|(_, expected)| expected)
            .and_then(|expected| {
                expected
                    .rsplit_once(" at line ")
                    .map(|(expected, _)| expected)
            })
            .unwrap_or("a valid value");
        let expected = match (field.as_str(), expected) {
            ("result_version", _) => "a positive integer or null",
            (_, "i64" | "u64") => "an integer",
            _ => expected,
        };
        (
            field.as_str(),
            "invalid",
            format!("`{field}` must be {expected}."),
        )
    };
    Some(
        FieldError::builder()
            .field(field)
            .code(code)
            .message(message)
            .build(),
    )
}

const PROBLEM_MEDIA_TYPE: &str = "application/problem+json";
