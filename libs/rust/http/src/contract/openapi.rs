use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use axum::Json;
use axum::response::IntoResponse;
use axum::routing::{MethodRouter, get};
use percent_encoding::percent_decode_str;
use serde_json::Value;
use utoipa::openapi::path::{Callback, Operation, Parameter, PathItem};
use utoipa::openapi::{OpenApi, Ref, RefOr};

/// Marks an operation for the Internal listener alone: `extensions(("x-internal" = json!(true)))`.
pub const INTERNAL_EXTENSION: &str = "x-internal";

/// The public API reference: the full document without internal operations or emptied paths.
pub fn public_openapi(full: &OpenApi) -> OpenApi {
    let mut public = full.clone();
    let mut originals = BTreeMap::new();
    let mut reserved = HashSet::new();
    visit_document_paths(&mut public, &mut |pointer, item| {
        reserved.extend(item.ref_path.as_deref().and_then(referenced_component_name));
        visit_path_parameter_references(item, |reference| {
            reserved.extend(referenced_component_name(&reference.ref_location));
        });
        let mut path = item.clone();
        let operations = filter_operations(&mut path);
        originals.insert(pointer.to_owned(), (path, operations));
    });
    for reference in component_parameter_references(&mut public) {
        reserved.extend(referenced_component_name(&reference.ref_location));
    }
    public.paths.paths.retain(|_, path| {
        let inline = filter_operations(path);
        inline == Operations::Public
            || referenced_operations(path.ref_path.as_deref(), &originals)
                .is_none_or(|referenced| inline.max(referenced) != Operations::InternalOnly)
    });
    let mut retained = HashSet::new();
    visit_document_paths(&mut public, &mut |pointer, path| {
        filter_operations(path);
        retained.insert(pointer.to_owned());
    });
    preserve_references(&mut public, &originals, &retained, reserved);
    public
}

/// Answers `document` as JSON at the route it's mounted on (`/openapi.json`, `<api base>/v1/openapi.json`).
pub fn openapi_route<S: Clone + Send + Sync + 'static>(document: OpenApi) -> MethodRouter<S> {
    let document = Arc::new(document);
    get(move || async move { Json(document.as_ref()).into_response() })
}

const COMPONENT_PATH_ITEMS: &str = "/components/pathItems";
type PathItems = BTreeMap<String, (PathItem, Operations)>;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Operations {
    Empty,
    InternalOnly,
    Public,
}

fn filter_operations(path: &mut PathItem) -> Operations {
    let mut removed_operation = false;
    let mut has_public_operation = false;
    for (_, operation) in standard_operations(path) {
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
    path_items: &'a PathItems,
) -> Option<Operations> {
    let mut operations = Operations::Empty;
    let mut visited = HashSet::new();
    while let Some(location) = reference {
        let pointer = local_pointer(location)?;
        let (key, (item, item_operations)) = path_items.get_key_value(pointer.as_ref())?;
        if !visited.insert(key) {
            break;
        }
        operations = operations.max(*item_operations);
        reference = item.ref_path.as_deref();
    }
    Some(operations)
}

fn local_pointer(reference: &str) -> Option<Cow<'_, str>> {
    let pointer = percent_decode_str(reference.strip_prefix('#')?)
        .decode_utf8()
        .ok()?;
    pointer.starts_with('/').then_some(pointer)
}

fn referenced_component_name(reference: &str) -> Option<String> {
    let pointer = local_pointer(reference)?;
    let relative = pointer
        .strip_prefix(COMPONENT_PATH_ITEMS)?
        .strip_prefix('/')?;
    relative.split('/').next().map(str::to_owned)
}

fn preserve_references(
    public: &mut OpenApi,
    originals: &PathItems,
    retained: &HashSet<String>,
    reserved: HashSet<String>,
) {
    let mut repairs = ReferenceRepairs {
        originals,
        retained,
        reserved,
        relocated: BTreeMap::new(),
        pending: Vec::new(),
        next_name: 0,
    };
    for reference in component_parameter_references(public) {
        repairs.rewrite_parameter(reference);
    }
    visit_document_paths(public, &mut |_, path| repairs.rewrite(path));
    while let Some((name, mut item)) = repairs.pending.pop() {
        visit_path_item("", &mut item, &mut |_, path| {
            filter_operations(path);
            repairs.rewrite(path);
        });
        public
            .components
            .get_or_insert_default()
            .path_items
            .insert(name, item);
    }
}

struct ReferenceRepairs<'a> {
    originals: &'a PathItems,
    retained: &'a HashSet<String>,
    reserved: HashSet<String>,
    relocated: BTreeMap<&'a str, String>,
    pending: Vec<(String, PathItem)>,
    next_name: usize,
}

impl<'a> ReferenceRepairs<'a> {
    fn rewrite(&mut self, path: &mut PathItem) {
        self.rewrite_path(path);
        visit_path_parameter_references(path, |reference| self.rewrite_parameter(reference));
    }

    fn rewrite_path(&mut self, path: &mut PathItem) {
        let Some(pointer) = path.ref_path.as_deref().and_then(local_pointer) else {
            return;
        };
        let Some((original, (target, _))) = self.originals.get_key_value(pointer.as_ref()) else {
            return;
        };
        if self.retained.contains(original) {
            return;
        }
        path.ref_path = Some(self.relocate(original, target).to_owned());
    }

    fn rewrite_parameter(&mut self, reference: &mut Ref) {
        let Some(pointer) = local_pointer(&reference.ref_location) else {
            return;
        };
        let Some((owner, suffix)) = pointer.rsplit_once("/parameters/") else {
            return;
        };
        let Ok(index) = suffix.parse::<usize>() else {
            return;
        };
        let Some((original, (target, _))) = self.originals.get_key_value(owner) else {
            return;
        };
        if self.retained.contains(original)
            || index.to_string() != suffix
            || target
                .parameters
                .as_ref()
                .and_then(|params| params.get(index))
                .is_none()
        {
            return;
        }
        let location = self.relocate(original, target);
        reference.ref_location = format!("{location}/parameters/{index}");
    }

    fn relocate(&mut self, original: &'a str, target: &PathItem) -> &str {
        // A reusable item keeps inherited fields and references to other path items together.
        self.relocated.entry(original).or_insert_with(|| {
            let (name, location) = loop {
                self.next_name += 1;
                let name = format!("ReferencedPathItem{}", self.next_name);
                let location = path_pointer(COMPONENT_PATH_ITEMS, &name);
                if !self.originals.contains_key(&location) && !self.reserved.contains(&name) {
                    break (name, location);
                }
            };
            self.pending.push((name, target.clone()));
            format!("#{location}")
        })
    }
}

fn component_parameter_references(document: &mut OpenApi) -> impl Iterator<Item = &mut Ref> {
    document
        .components
        .iter_mut()
        .flat_map(|components| components.parameters.values_mut())
        .filter_map(parameter_reference)
}

fn visit_path_parameter_references(path: &mut PathItem, mut visit: impl FnMut(&mut Ref)) {
    let mut visit_parameters = |parameters: &mut Option<Vec<RefOr<Parameter>>>| {
        for reference in parameters
            .iter_mut()
            .flatten()
            .filter_map(parameter_reference)
        {
            visit(reference);
        }
    };
    visit_parameters(&mut path.parameters);
    for (_, operation) in standard_operations(path) {
        if let Some(operation) = operation {
            visit_parameters(&mut operation.parameters);
        }
    }
    for operation in path.additional_operations.values_mut() {
        visit_parameters(&mut operation.parameters);
    }
}

fn parameter_reference(parameter: &mut RefOr<Parameter>) -> Option<&mut Ref> {
    match parameter {
        RefOr::Ref(reference) => Some(reference),
        RefOr::T(_) => None,
    }
}

fn path_pointer(parent: &str, name: &str) -> String {
    let name = name.replace('~', "~0").replace('/', "~1");
    format!("{parent}/{name}")
}

fn visit_document_paths(document: &mut OpenApi, visit: &mut impl FnMut(&str, &mut PathItem)) {
    for (name, item) in &mut document.paths.paths {
        visit_path_item(&path_pointer("/paths", name), item, visit);
    }
    if let Some(webhooks) = &mut document.webhooks {
        for (name, item) in &mut webhooks.paths {
            visit_path_item(&path_pointer("/webhooks", name), item, visit);
        }
    }
    if let Some(components) = &mut document.components {
        for (name, item) in &mut components.path_items {
            visit_path_item(&path_pointer(COMPONENT_PATH_ITEMS, name), item, visit);
        }
        visit_callback_paths("/components/callbacks", &mut components.callbacks, visit);
    }
}

fn visit_path_item(
    pointer: &str,
    item: &mut PathItem,
    visit: &mut impl FnMut(&str, &mut PathItem),
) {
    visit(pointer, item);
    for (method, operation) in standard_operations(item) {
        if let Some(operation) = operation {
            let parent = format!("{pointer}/{method}/callbacks");
            visit_callback_paths(&parent, &mut operation.callbacks, visit);
        }
    }
    for (method, operation) in &mut item.additional_operations {
        let parent = path_pointer(&format!("{pointer}/additionalOperations"), method);
        visit_callback_paths(
            &format!("{parent}/callbacks"),
            &mut operation.callbacks,
            visit,
        );
    }
}

fn visit_callback_paths(
    parent: &str,
    callbacks: &mut BTreeMap<String, RefOr<Callback>>,
    visit: &mut impl FnMut(&str, &mut PathItem),
) {
    for (name, callback) in callbacks {
        let RefOr::T(callback) = callback else {
            continue;
        };
        let parent = path_pointer(parent, name);
        for (expression, item) in callback {
            let pointer = path_pointer(&parent, expression);
            match item {
                RefOr::T(item) => visit_path_item(&pointer, item, visit),
                RefOr::Ref(reference) => {
                    let mut item = PathItem::default();
                    item.ref_path = Some(reference.ref_location.clone());
                    item.summary =
                        (!reference.summary.is_empty()).then(|| reference.summary.clone());
                    item.description =
                        (!reference.description.is_empty()).then(|| reference.description.clone());
                    visit(&pointer, &mut item);
                    if let Some(location) = item.ref_path {
                        reference.ref_location = location;
                    }
                }
            }
        }
    }
}

fn standard_operations(path: &mut PathItem) -> [(&'static str, &mut Option<Operation>); 9] {
    [
        ("delete", &mut path.delete),
        ("get", &mut path.get),
        ("head", &mut path.head),
        ("options", &mut path.options),
        ("patch", &mut path.patch),
        ("post", &mut path.post),
        ("put", &mut path.put),
        ("query", &mut path.query),
        ("trace", &mut path.trace),
    ]
}

fn is_internal(operation: &Operation) -> bool {
    operation
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.get(INTERNAL_EXTENSION))
        == Some(&Value::Bool(true))
}
