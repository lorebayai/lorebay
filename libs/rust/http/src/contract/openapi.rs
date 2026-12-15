use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use axum::Json;
use axum::response::IntoResponse;
use axum::routing::{MethodRouter, get};
use percent_encoding::percent_decode_str;
use serde_json::Value;
use utoipa::openapi::path::{Callback, Operation, Parameter, PathItem};
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityRequirement, SecurityScheme};
use utoipa::openapi::{OpenApi, Ref, RefOr, Response};

/// Marks an operation for the Internal listener alone: `extensions(("x-internal" = json!(true)))`.
pub const INTERNAL_EXTENSION: &str = "x-internal";

/// Removes Internal operations, paths they empty and unreferenced schemas.
pub fn public_openapi(full: &OpenApi) -> OpenApi {
    filter_openapi(full, |_, _, operation| !is_internal(operation))
}

/// Projects operations with local-reference repair; reusable paths and callbacks have no route path.
pub fn filter_openapi(
    full: &OpenApi,
    keep: impl Fn(Option<&str>, &str, &Operation) -> bool,
) -> OpenApi {
    let mut public = full.clone();
    contextualize_paths(&mut public, &keep);
    let mut originals = BTreeMap::new();
    let mut reserved = HashSet::new();
    let mut metadata = OperationMetadata::new(&mut public);
    visit_document_paths(&mut public, &mut |pointer, item| {
        if let Some(reference) = item.ref_path.as_deref() {
            reserved.extend(referenced_component_name(reference, COMPONENT_PATH_ITEMS));
        }
        for reference in parameter_references(&mut item.parameters) {
            reserve_parameter(reference, &mut reserved, &mut metadata.parameters);
        }
        visit_operations(pointer, item, |owner, operation| {
            for reference in parameter_references(&mut operation.parameters) {
                reserve_parameter(reference, &mut reserved, &mut metadata.parameters);
            }
            metadata.record_operation(owner, operation);
        });
        let mut path = item.clone();
        let operations = filter_operations(pointer, &mut path, &keep);
        originals.insert(pointer.to_owned(), (path, operations));
    });
    for reference in component_parameter_references(&mut public) {
        reserve_parameter(reference, &mut reserved, &mut metadata.parameters);
    }
    public.paths.paths.retain(|name, path| {
        let inline = filter_operations(&path_pointer("/paths", name), path, &keep);
        inline == Operations::Public
            || referenced_operations(path.ref_path.as_deref(), &originals).map_or_else(
                || path.ref_path.is_some(),
                |referenced| referenced == Operations::Public,
            )
    });
    let mut retained = HashSet::new();
    visit_document_paths(&mut public, &mut |pointer, path| {
        filter_operations(pointer, path, &keep);
        visit_operations(pointer, path, |owner, operation| {
            metadata.retain_operation(owner, operation);
        });
        retained.insert(pointer.to_owned());
    });
    preserve_references(&mut public, &originals, &retained, reserved, metadata);
    visit_document_paths(&mut public, &mut |pointer, path| {
        filter_operations(pointer, path, &keep);
    });
    prune_schemas(&mut public);
    public
}

/// Sets bearer authentication as the document default, preserving each operation's overrides.
pub fn set_openapi_bearer_auth(document: &mut OpenApi) {
    let bearer = HttpBuilder::new()
        .scheme(HttpAuthScheme::Bearer)
        .description(Some(
            "Send a bearer token in the Authorization header. Browser session bearer tokens are accepted only on the Internal listener.",
        ))
        .build();
    document
        .components
        .get_or_insert_default()
        .add_security_scheme("bearer", SecurityScheme::Http(bearer));
    document.security = Some(vec![SecurityRequirement::new(
        "bearer",
        Vec::<String>::new(),
    )]);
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

fn contextualize_paths(
    document: &mut OpenApi,
    keep: &impl Fn(Option<&str>, &str, &Operation) -> bool,
) {
    if !document
        .paths
        .paths
        .values()
        .any(|item| item.ref_path.is_some())
    {
        return;
    }
    let Ok(original) = serde_json::to_value(&*document) else {
        return;
    };
    for (name, path) in &mut document.paths.paths {
        let Some((mut item, referenced)) = resolved_path(&original, path) else {
            continue;
        };
        let contextual = |method: &str, operation: &Operation| {
            let retained = keep(Some(name), method, operation);
            referenced
                .iter()
                .map(|name| Some(name.as_str()))
                .chain([None])
                .any(|context| keep(context, method, operation) != retained)
        };
        let contextual = standard_operations(&mut item)
            .into_iter()
            .any(|(method, operation)| {
                operation
                    .as_ref()
                    .is_some_and(|operation| contextual(method, operation))
            })
            || item
                .additional_operations
                .iter()
                .any(|(method, operation)| contextual(method, operation));
        if contextual {
            *path = item;
        }
    }
}

fn resolved_path(document: &Value, path: &PathItem) -> Option<(PathItem, Vec<String>)> {
    path.ref_path.as_ref()?;
    let mut item = serde_json::to_value(path).ok()?;
    let mut visited = HashSet::new();
    let mut referenced = Vec::new();
    while let Some(reference) = item.get("$ref").and_then(Value::as_str) {
        let pointer = local_pointer(reference)?.into_owned();
        if !visited.insert(pointer.clone()) {
            return None;
        }
        referenced.extend(route_path(&pointer));
        let mut parent = document.pointer(&pointer)?.as_object()?.clone();
        let overrides = item.as_object_mut()?;
        overrides.remove("$ref");
        parent.extend(overrides.clone());
        item = Value::Object(parent);
    }
    Some((serde_json::from_value(item).ok()?, referenced))
}

fn filter_operations(
    pointer: &str,
    path: &mut PathItem,
    keep: &impl Fn(Option<&str>, &str, &Operation) -> bool,
) -> Operations {
    let name = route_path(pointer);
    let mut removed_operation = false;
    let mut has_public_operation = false;
    for (method, operation) in standard_operations(path) {
        removed_operation |= operation
            .take_if(|operation| !keep(name.as_deref(), method, operation))
            .is_some();
        has_public_operation |= operation.is_some();
    }

    let original_count = path.additional_operations.len();
    path.additional_operations
        .retain(|method, operation| keep(name.as_deref(), method, operation));
    removed_operation |= path.additional_operations.len() != original_count;
    if has_public_operation || !path.additional_operations.is_empty() {
        Operations::Public
    } else if removed_operation {
        Operations::InternalOnly
    } else {
        Operations::Empty
    }
}

fn route_path(pointer: &str) -> Option<String> {
    pointer
        .strip_prefix("/paths/")
        .filter(|name| !name.contains('/'))
        .map(|name| name.replace("~1", "/").replace("~0", "~"))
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

fn referenced_component_name(reference: &str, component_path: &str) -> Option<String> {
    let pointer = local_pointer(reference)?;
    component_name(&pointer, component_path).map(str::to_owned)
}

fn component_name<'a>(pointer: &'a str, component_path: &str) -> Option<&'a str> {
    let relative = pointer.strip_prefix(component_path)?.strip_prefix('/')?;
    relative.split('/').next()
}

fn prune_schemas(public: &mut OpenApi) {
    let Ok(document) = serde_json::to_value(&*public) else {
        return;
    };
    let retained = referenced_components(&document);
    if let Some(components) = &mut public.components {
        retain_components(&mut components.schemas, "/components/schemas", &retained);
        retain_components(
            &mut components.responses,
            "/components/responses",
            &retained,
        );
        retain_components(
            &mut components.parameters,
            "/components/parameters",
            &retained,
        );
        retain_components(&mut components.examples, "/components/examples", &retained);
        retain_components(
            &mut components.request_bodies,
            "/components/requestBodies",
            &retained,
        );
        retain_components(&mut components.headers, "/components/headers", &retained);
        retain_components(&mut components.links, "/components/links", &retained);
        retain_components(
            &mut components.callbacks,
            "/components/callbacks",
            &retained,
        );
        retain_components(
            &mut components.path_items,
            "/components/pathItems",
            &retained,
        );
        retain_components(
            &mut components.media_types,
            "/components/mediaTypes",
            &retained,
        );
    }
}

fn retain_components<T>(
    entries: &mut BTreeMap<String, T>,
    prefix: &str,
    retained: &HashSet<String>,
) {
    entries.retain(|name, _| retained.contains(&path_pointer(prefix, name)));
}

fn referenced_components(document: &Value) -> HashSet<String> {
    let mut pending = Vec::new();
    pending.extend(document.get("paths"));
    pending.extend(document.get("webhooks"));
    let mut retained = HashSet::new();
    let mut visited = HashSet::new();
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                pending.extend(object.values());
                let Some(reference) = object.get("$ref").and_then(Value::as_str) else {
                    continue;
                };
                let Some(pointer) =
                    local_pointer(reference).filter(|pointer| visited.insert(pointer.clone()))
                else {
                    continue;
                };
                let root = component_root(&pointer).unwrap_or_else(|| pointer.into_owned());
                if retained.insert(root.clone()) {
                    pending.extend(document.pointer(&root));
                }
            }
            Value::Array(values) => pending.extend(values),
            _ => {}
        }
    }
    retained
}

fn component_root(pointer: &str) -> Option<String> {
    let mut segments = pointer.strip_prefix("/components/")?.split('/');
    let kind = segments.next()?;
    let name = segments.next()?;
    Some(format!("/components/{kind}/{name}"))
}

fn preserve_references(
    public: &mut OpenApi,
    originals: &PathItems,
    retained: &HashSet<String>,
    reserved: HashSet<String>,
    metadata: OperationMetadata,
) {
    let mut repairs = ReferenceRepairs {
        originals,
        retained,
        reserved,
        relocated: BTreeMap::new(),
        pending: Vec::new(),
        next_name: 0,
        metadata,
    };
    for reference in component_parameter_references(public) {
        repairs.rewrite_parameter(reference);
    }
    if let Some(components) = &mut public.components {
        for reference in components.responses.values_mut().filter_map(reference_mut) {
            repairs.metadata.responses.rewrite(reference);
        }
    }
    visit_document_paths(public, &mut |_, path| repairs.rewrite(path));
    loop {
        // A relocated parameter can refer to a parameter on a pruned path.
        repairs.publish_metadata(public);
        let Some((name, mut item)) = repairs.pending.pop() else {
            break;
        };
        visit_path_item("", &mut item, &mut |_, path| repairs.rewrite(path));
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
    metadata: OperationMetadata,
}

impl<'a> ReferenceRepairs<'a> {
    fn rewrite(&mut self, path: &mut PathItem) {
        self.rewrite_path(path);
        for reference in parameter_references(&mut path.parameters) {
            self.rewrite_parameter(reference);
        }
        visit_operations("", path, |_, operation| {
            for reference in parameter_references(&mut operation.parameters) {
                self.rewrite_parameter(reference);
            }
            for reference in response_references(operation) {
                self.metadata.responses.rewrite(reference);
            }
        });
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
        if self.metadata.parameters.rewrite(reference) {
            return;
        }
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

    fn publish_metadata(&mut self, public: &mut OpenApi) {
        while let Some((name, mut parameter)) = self.metadata.parameters.pending.pop() {
            if let Some(reference) = reference_mut(&mut parameter) {
                self.rewrite_parameter(reference);
            }
            public
                .components
                .get_or_insert_default()
                .parameters
                .insert(name, parameter);
        }
        while let Some((name, mut response)) = self.metadata.responses.pending.pop() {
            if let Some(reference) = reference_mut(&mut response) {
                self.metadata.responses.rewrite(reference);
            }
            public
                .components
                .get_or_insert_default()
                .responses
                .insert(name, response);
        }
    }
}

struct OperationMetadata {
    parameters: MetadataRepairs<Parameter>,
    responses: MetadataRepairs<Response>,
}

impl OperationMetadata {
    fn new(document: &mut OpenApi) -> Self {
        let mut metadata = Self {
            parameters: MetadataRepairs::new("/components/parameters", "ReferencedParameter"),
            responses: MetadataRepairs::new("/components/responses", "ReferencedResponse"),
        };
        if let Some(components) = &mut document.components {
            metadata
                .parameters
                .reserved
                .extend(components.parameters.keys().cloned());
            metadata
                .responses
                .reserved
                .extend(components.responses.keys().cloned());
            for reference in components.responses.values_mut().filter_map(reference_mut) {
                metadata.responses.reserve(reference);
            }
        }
        metadata
    }

    fn record_operation(&mut self, pointer: &str, operation: &mut Operation) {
        for reference in response_references(operation) {
            self.responses.reserve(reference);
        }
        for (index, parameter) in operation.parameters.iter().flatten().enumerate() {
            self.parameters
                .originals
                .insert(format!("{pointer}/parameters/{index}"), parameter.clone());
        }
        for (status, response) in &operation.responses.responses {
            self.responses.originals.insert(
                path_pointer(&format!("{pointer}/responses"), status),
                response.clone(),
            );
        }
    }

    fn retain_operation(&mut self, pointer: &str, operation: &Operation) {
        for (index, _) in operation.parameters.iter().flatten().enumerate() {
            self.parameters
                .originals
                .remove(&format!("{pointer}/parameters/{index}"));
        }
        for status in operation.responses.responses.keys() {
            self.responses
                .originals
                .remove(&path_pointer(&format!("{pointer}/responses"), status));
        }
    }
}

struct MetadataRepairs<T> {
    component_path: &'static str,
    name_prefix: &'static str,
    originals: BTreeMap<String, RefOr<T>>,
    reserved: HashSet<String>,
    relocated: BTreeMap<String, String>,
    pending: Vec<(String, RefOr<T>)>,
    next_name: usize,
}

impl<T> MetadataRepairs<T> {
    fn new(component_path: &'static str, name_prefix: &'static str) -> Self {
        Self {
            component_path,
            name_prefix,
            originals: BTreeMap::new(),
            reserved: HashSet::new(),
            relocated: BTreeMap::new(),
            pending: Vec::new(),
            next_name: 0,
        }
    }

    fn reserve(&mut self, reference: &Ref) {
        self.reserved.extend(referenced_component_name(
            &reference.ref_location,
            self.component_path,
        ));
    }

    fn rewrite(&mut self, reference: &mut Ref) -> bool {
        let Some(pointer) = local_pointer(&reference.ref_location) else {
            return false;
        };
        if let Some(location) = self.relocated.get(pointer.as_ref()) {
            reference.ref_location.clone_from(location);
            return true;
        }
        let Some(target) = self.originals.remove(pointer.as_ref()) else {
            return false;
        };
        let name = loop {
            self.next_name += 1;
            let name = format!("{}{}", self.name_prefix, self.next_name);
            if !self.reserved.contains(&name) {
                break name;
            }
        };
        let location = format!("#{}", path_pointer(self.component_path, &name));
        self.relocated
            .insert(pointer.into_owned(), location.clone());
        self.pending.push((name, target));
        reference.ref_location = location;
        true
    }
}

fn reserve_parameter(
    reference: &Ref,
    reserved_paths: &mut HashSet<String>,
    parameters: &mut MetadataRepairs<Parameter>,
) {
    reserved_paths.extend(referenced_component_name(
        &reference.ref_location,
        COMPONENT_PATH_ITEMS,
    ));
    parameters.reserve(reference);
}

fn component_parameter_references(document: &mut OpenApi) -> impl Iterator<Item = &mut Ref> {
    document
        .components
        .iter_mut()
        .flat_map(|components| components.parameters.values_mut())
        .filter_map(reference_mut)
}

fn parameter_references(
    parameters: &mut Option<Vec<RefOr<Parameter>>>,
) -> impl Iterator<Item = &mut Ref> {
    parameters.iter_mut().flatten().filter_map(reference_mut)
}

fn response_references(operation: &mut Operation) -> impl Iterator<Item = &mut Ref> {
    operation
        .responses
        .responses
        .values_mut()
        .filter_map(reference_mut)
}

fn reference_mut<T>(value: &mut RefOr<T>) -> Option<&mut Ref> {
    match value {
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
    visit_operations(pointer, item, |pointer, operation| {
        visit_callback_paths(
            &format!("{pointer}/callbacks"),
            &mut operation.callbacks,
            visit,
        );
    });
}

fn visit_operations(
    pointer: &str,
    path: &mut PathItem,
    mut visit: impl FnMut(&str, &mut Operation),
) {
    for (method, operation) in standard_operations(path) {
        if let Some(operation) = operation {
            visit(&format!("{pointer}/{method}"), operation);
        }
    }
    for (method, operation) in &mut path.additional_operations {
        let parent = path_pointer(&format!("{pointer}/additionalOperations"), method);
        visit(&parent, operation);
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
