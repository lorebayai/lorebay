use std::sync::Arc;

use axum::Json;
use axum::response::IntoResponse;
use axum::routing::{MethodRouter, get};
use serde_json::Value;
use utoipa::openapi::OpenApi;
use utoipa::openapi::path::{Operation, PathItem};

/// Marks an operation for the Internal listener alone: `extensions(("x-internal" = json!(true)))`.
pub const INTERNAL_EXTENSION: &str = "x-internal";

/// The public API reference: the full document without internal operations or emptied paths.
pub fn public_openapi(full: &OpenApi) -> OpenApi {
    let mut public = full.clone();
    public
        .paths
        .paths
        .retain(|_, path| retain_public_path(path));
    public
}

/// Answers `document` as JSON at the route it's mounted on (`/openapi.json`, `<api base>/v1/openapi.json`).
pub fn openapi_route<S: Clone + Send + Sync + 'static>(document: OpenApi) -> MethodRouter<S> {
    let document = Arc::new(document);
    get(move || async move { Json(document.as_ref()).into_response() })
}

fn retain_public_path(path: &mut PathItem) -> bool {
    let operations = [
        &mut path.get,
        &mut path.put,
        &mut path.post,
        &mut path.delete,
        &mut path.options,
        &mut path.head,
        &mut path.patch,
        &mut path.trace,
        &mut path.query,
    ];
    let mut removed_operation = false;
    let mut has_public_operation = false;
    for operation in operations {
        removed_operation |= operation
            .take_if(|operation| is_internal(operation))
            .is_some();
        has_public_operation |= operation.is_some();
    }

    let original_count = path.additional_operations.len();
    path.additional_operations
        .retain(|_, operation| !is_internal(operation));
    removed_operation |= path.additional_operations.len() != original_count;
    !removed_operation
        || has_public_operation
        || !path.additional_operations.is_empty()
        || path.ref_path.is_some()
}

fn is_internal(operation: &Operation) -> bool {
    operation
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.get(INTERNAL_EXTENSION))
        == Some(&Value::Bool(true))
}
