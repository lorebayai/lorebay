use std::collections::{BTreeMap, HashSet};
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
    let mut path_items = PathItems::new();
    if let Some(components) = &mut public.components {
        for (name, path) in &mut components.path_items {
            let operations = filter_operations(path);
            path_items.insert(name.as_str(), (operations, path.ref_path.as_deref()));
        }
    }

    public.paths.paths.retain(|_, path| {
        let inline = filter_operations(path);
        inline == Operations::Public
            || referenced_operations(path.ref_path.as_deref(), &path_items)
                .is_none_or(|referenced| inline.max(referenced) != Operations::InternalOnly)
    });
    public
}

/// Answers `document` as JSON at the route it's mounted on (`/openapi.json`, `<api base>/v1/openapi.json`).
pub fn openapi_route<S: Clone + Send + Sync + 'static>(document: OpenApi) -> MethodRouter<S> {
    let document = Arc::new(document);
    get(move || async move { Json(document.as_ref()).into_response() })
}

const COMPONENT_PATH_REFERENCE: &str = "#/components/pathItems/";

type PathItems<'a> = BTreeMap<&'a str, (Operations, Option<&'a str>)>;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Operations {
    Empty,
    InternalOnly,
    Public,
}

fn filter_operations(path: &mut PathItem) -> Operations {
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
    if has_public_operation || !path.additional_operations.is_empty() {
        Operations::Public
    } else if removed_operation {
        Operations::InternalOnly
    } else {
        Operations::Empty
    }
}

fn referenced_operations<'a>(
    mut reference: Option<&'a str>,
    path_items: &PathItems<'a>,
) -> Option<Operations> {
    let mut operations = Operations::Empty;
    let mut visited = HashSet::new();
    while let Some(location) = reference {
        let name = location.strip_prefix(COMPONENT_PATH_REFERENCE)?;
        let &(item_operations, next) = path_items.get(name)?;
        if !visited.insert(name) {
            break;
        }
        operations = operations.max(item_operations);
        reference = next;
    }
    Some(operations)
}

fn is_internal(operation: &Operation) -> bool {
    operation
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.get(INTERNAL_EXTENSION))
        == Some(&Value::Bool(true))
}
