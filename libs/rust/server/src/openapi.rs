use std::collections::BTreeSet;
use std::fmt::{Debug, Formatter, Result as FormatResult};

use axum::http::Method;
use axum::routing::MethodRouter;
use lorebay_auth::{AGENT_HEADER, SESSION_HEADER, SpaceContextResponse, reads_agent_headers};
use lorebay_http::{INTERNAL_EXTENSION, filter_openapi, openapi_route};
use lorebay_problem::ProblemDocument;
use lorebay_types::{Released, Surface};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::openapi::path::{Operation, ParameterBuilder, ParameterIn};
use utoipa::openapi::schema::{AllOfBuilder, ObjectBuilder, SchemaType, Type};
use utoipa::openapi::security::SecurityRequirement;
use utoipa::openapi::{InfoBuilder, OpenApi, Ref, RefOr, Schema, Server};
use utoipa::{OpenApi as DeriveOpenApi, PartialSchema};

use crate::delivery::{is_skipped_delivery_path, is_skipped_notice_path};
use crate::{HostRoute, Listener, ServerError};

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Documents {
    pub full: OpenApi,
    pub public: OpenApi,
}

impl Debug for Documents {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        formatter.debug_struct("Documents").finish_non_exhaustive()
    }
}

pub(crate) fn check_openapi(
    routes: &[HostRoute],
    document: Option<&OpenApi>,
) -> Result<(), ServerError> {
    if let Some(document) = document {
        for path in document.paths.paths.keys() {
            if host_route(routes, path).is_none() {
                return Err(ServerError::UnregisteredOpenApiPath { path: path.clone() });
            }
        }
    }
    Ok(())
}

pub(crate) fn documents(
    released: &Released,
    routes: &[HostRoute],
    host: Option<&OpenApi>,
    org_join_prompt: bool,
) -> Documents {
    let mut document = lorebay_web_api::openapi();
    // Every web-api operation resolves its caller through `ApiCaller`, which reads them.
    add_agent_headers(&mut document, |_, _| true);
    let mut verified = lorebay_auth::openapi();
    verified.merge(lorebay_audit::openapi());
    verified.merge(lorebay_notifications::openapi());
    verified.merge(lorebay_live::openapi());
    add_agent_headers(&mut verified, reads_agent_headers);
    document.merge(verified);
    document.merge(ServerDocument::openapi());
    if let Some(host) = host {
        document.merge(host.clone());
    }
    strip_closed_notification_settings(&mut document, released);
    attach_delivery_schemas(&mut document, routes);
    document.info = InfoBuilder::new()
        .title(env!("CARGO_PKG_NAME"))
        .version(env!("CARGO_PKG_VERSION"))
        .description(Some(
            "An unsupported method on a recognized path returns 405 `validation.method_not_allowed`. An unknown path normally returns 404 `not_found.generic`.\n\n\
             For the operations in this document, 401 responses send `WWW-Authenticate: Bearer` and 503 responses send `Retry-After`. Write requests accept optional `Idempotency-Key` (a UUIDv7) and `Idempotency-Item` (a decimal index from 0 to 2147483647). Keyed writes with a verified caller claim the key and replay their committed outcome after checking current access. CLI step decisions and polls record their state on the step. Writes without a verified caller check key format alone, except `POST /v1/me/sign-in-attempts`, which requires a key and counts a repeated failure report once within one hour.",
        ))
        .build();
    let full = filter_openapi(&document, |path, method, _| {
        if path == Some("/v1/namespaces/{namespace}/join") && !org_join_prompt {
            return false;
        }
        path.is_none_or(|path| match host_route(routes, path) {
            Some(route) => host_released(route, path, method, released),
            None => core_route_released(path, method, released),
        })
    });
    let mut public = filter_openapi(&full, |path, _, operation| {
        !internal(operation)
            && path.is_none_or(|path| {
                path.starts_with("/v1/")
                    && host_route(routes, path)
                        .is_none_or(|route| route.listener == Listener::Public)
            })
    });
    public.servers = Some(vec![Server::new("..")]);
    Documents { full, public }
}

#[utoipa::path(get, path = "/v1/openapi.json", operation_id = "get_openapi", security(()), responses(
    (status = 200, description = "The Public listener's versioned API reference", body = Object),
    (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json")
))]
pub(crate) fn reference<S: Clone + Send + Sync + 'static>(document: OpenApi) -> MethodRouter<S> {
    openapi_route(document)
}

#[derive(DeriveOpenApi)]
#[openapi(paths(crate::discovery::get_discovery, crate::skill::get_skill, reference))]
struct ServerDocument;

fn core_route_released(path: &str, method: &str, released: &Released) -> bool {
    if path == "/v1/namespaces/{namespace}/feed" {
        return released.contains(Surface("web_api"))
            && (released.contains(lorebay_core::FEED_SURFACE)
                || released.contains(lorebay_core::ACTIVITY_SURFACE));
    }
    if matches!(
        path,
        "/v1/me/account/confirmation-links" | "/v1/me/bot-checks" | "/v1/me/password"
    ) || (path == "/v1/me/account" && method != "delete")
    {
        return core_surfaces(path, method)
            .iter()
            .any(|surface| released.contains(Surface(surface)));
    }
    // Either search surface opens the route.
    if path == "/v1/namespaces/{namespace}/search" {
        return released.contains(Surface("web_api"))
            && (released.contains(Surface("search_by_key"))
                || released.contains(Surface("search_by_name")));
    }
    if path == "/v1/me/appearance" {
        return released.contains(Surface("web_api"));
    }
    if path == "/v1/me/notification-settings" && method == "patch" {
        return released.contains(Surface("web_api"))
            && (released.contains(Surface("notifications"))
                || released.contains(Surface("unsubscribe")));
    }
    core_surfaces(path, method)
        .iter()
        .all(|surface| released.contains(Surface(surface)))
}

fn add_agent_headers(document: &mut OpenApi, reads: impl Fn(&Method, &str) -> bool) {
    let parameters = [
        (
            AGENT_HEADER,
            "The agent of this sign-in that an agent's call acts as; a person's call ignores it. When no agent can be chosen without it, the call answers 422 `agent.not_named`. A repeated or blank value answers 422 `validation.failed`.",
        ),
        (
            SESSION_HEADER,
            "The Session an agent's call comes from, at most 256 bytes; a person's call ignores it. With no agent named, the call acts as the agent bound to this Session, and answers 422 `agent.not_named` when none can be chosen. A repeated, blank or longer value answers 422 `validation.failed`.",
        ),
    ]
    .map(|(name, description)| {
        RefOr::T(
            ParameterBuilder::new()
                .name(name)
                .parameter_in(ParameterIn::Header)
                .description(Some(description))
                .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
                .build(),
        )
    });
    for (path, item) in &mut document.paths.paths {
        for (method, operation) in [
            (Method::DELETE, item.delete.as_mut()),
            (Method::GET, item.get.as_mut()),
            (Method::PATCH, item.patch.as_mut()),
            (Method::POST, item.post.as_mut()),
            (Method::PUT, item.put.as_mut()),
        ] {
            if let Some(operation) = operation
                && reads(&method, path)
            {
                operation
                    .parameters
                    .get_or_insert_default()
                    .extend(parameters.clone());
            }
        }
    }
}

fn strip_closed_notification_settings(document: &mut OpenApi, released: &Released) {
    let notifications = released.contains(Surface("notifications"));
    let unsubscribe = released.contains(Surface("unsubscribe"));
    if notifications == unsubscribe {
        return;
    }
    let Some(operation) = document
        .paths
        .paths
        .get_mut("/v1/me/notification-settings")
        .and_then(|item| item.patch.as_mut())
    else {
        return;
    };
    let empty_security = SecurityRequirement::default();
    if let Some(security) = &mut operation.security {
        security.retain(|req| {
            let anonymous = req == &empty_security;
            (anonymous && unsubscribe) || (!anonymous && notifications)
        });
    }
    let keep_index = usize::from(!notifications);
    if let Some(RefOr::T(body)) = &mut operation.request_body {
        body.description = Some(if notifications {
            "Send signed notification settings fields with a bearer token.".to_owned()
        } else {
            "Send only unsubscribe_token without Authorization.".to_owned()
        });
        if let Some(RefOr::T(media)) = body.content.get_mut("application/json")
            && let Some(schema) = &mut media.schema
        {
            narrow_one_of(schema, keep_index);
        }
    }
    if let Some(RefOr::T(ok)) = operation.responses.responses.get_mut("200")
        && let Some(RefOr::T(media)) = ok.content.get_mut("application/json")
        && let Some(schema) = &mut media.schema
    {
        narrow_one_of(schema, keep_index);
    }
}

fn attach_delivery_schemas(document: &mut OpenApi, routes: &[HostRoute]) {
    let components = document.components.get_or_insert_default();
    components.schemas.insert(
        "SpaceContextResponse".to_owned(),
        SpaceContextResponse::schema(),
    );
    let object_schemas: BTreeSet<String> = components
        .schemas
        .iter()
        .filter(|(_, schema)| is_object_schema(schema, &BTreeSet::new()))
        .map(|(name, _)| name.clone())
        .collect();
    for (path, item) in &mut document.paths.paths {
        let skip_delivery = is_skipped_delivery_path(path);
        let skip_notice = is_skipped_notice_path(path) || path.ends_with("/session-start");
        if host_route(routes, path).is_some()
            || path == "/v1/me/appearance"
            || path == "/v1/me/notification-settings"
            || (skip_delivery && skip_notice)
        {
            continue;
        }
        let scope = match (!skip_delivery, !skip_notice) {
            (true, true) => AugmentationScope::DeliveryAndNotice,
            (true, false) => AugmentationScope::DeliveryOnly,
            (false, true) => AugmentationScope::NoticeOnly,
            (false, false) => continue,
        };
        let fields = delivery_augmentation_schema(scope);
        for (method, operation) in [
            ("delete", item.delete.as_mut()),
            ("get", item.get.as_mut()),
            ("patch", item.patch.as_mut()),
            ("post", item.post.as_mut()),
            ("put", item.put.as_mut()),
        ] {
            let Some(operation) = operation else {
                continue;
            };
            let surfaces = core_surfaces(path, method);
            if !surfaces.contains(&"web_api")
                || surfaces.contains(&"home")
                || surfaces.contains(&"live_view")
                || surfaces.contains(&"overview")
                || surfaces.contains(&"pins")
                || surfaces.contains(&"previews")
            {
                continue;
            }
            attach_operation_delivery(operation, &object_schemas, &fields);
        }
    }
}

fn attach_operation_delivery(
    operation: &mut Operation,
    object_schemas: &BTreeSet<String>,
    fields: &RefOr<Schema>,
) {
    for (status, response) in &mut operation.responses.responses {
        if !status.starts_with('2')
            || status == "204"
            || status.len() != 3
            || !status.bytes().all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let RefOr::T(response) = response else {
            continue;
        };
        let Some(RefOr::T(media)) = response.content.get_mut("application/json") else {
            continue;
        };
        let Some(schema) = media.schema.as_ref() else {
            continue;
        };
        if !is_object_schema(schema, object_schemas) {
            continue;
        }
        let original = schema.clone();
        media.schema = Some(RefOr::T(Schema::AllOf(
            AllOfBuilder::new()
                .item(original)
                .item(fields.clone())
                .build(),
        )));
    }
}

fn is_object_schema(schema: &RefOr<Schema>, object_schemas: &BTreeSet<String>) -> bool {
    match schema {
        RefOr::Ref(reference) => reference
            .ref_location
            .strip_prefix("#/components/schemas/")
            .is_some_and(|name| object_schemas.contains(name)),
        RefOr::T(Schema::Object(object)) => {
            matches!(object.schema_type, SchemaType::Type(Type::Object))
        }
        RefOr::T(Schema::AllOf(all_of)) => all_of
            .items
            .iter()
            .any(|item| is_object_schema(item, object_schemas)),
        _ => false,
    }
}

#[derive(Clone, Copy)]
enum AugmentationScope {
    DeliveryAndNotice,
    DeliveryOnly,
    NoticeOnly,
}

fn delivery_augmentation_schema(scope: AugmentationScope) -> RefOr<Schema> {
    let mut builder = ObjectBuilder::new();
    if matches!(
        scope,
        AugmentationScope::DeliveryAndNotice | AugmentationScope::DeliveryOnly
    ) {
        builder = builder
            .property("session_start", Ref::from_schema_name("NamedStartResponse"))
            .property(
                "space_context",
                Ref::from_schema_name("SpaceContextResponse"),
            );
    }
    if matches!(
        scope,
        AugmentationScope::DeliveryAndNotice | AugmentationScope::NoticeOnly
    ) {
        builder = builder.property("notice", ObjectBuilder::new().schema_type(Type::String));
    }
    builder.into()
}

fn narrow_one_of(schema: &mut RefOr<Schema>, index: usize) {
    if let RefOr::T(Schema::OneOf(one_of)) = schema
        && let Some(selected) = one_of.items.get(index).cloned()
    {
        *schema = selected;
    }
}

pub(crate) fn core_surfaces(path: &str, method: &str) -> &'static [&'static str] {
    match path {
        "/v1/namespaces/{namespace}/preview-grants"
        | "/v1/namespaces/{namespace}/preview-grants/renewals" => &["web_api", "previews"],
        path if path.contains("/versions/{version}/preview") => &["web_api", "previews"],
        "/v1/namespaces/{namespace}/changes"
        | "/v1/namespaces/{namespace}/spaces/{space}/changes" => &["web_api", "live"],
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers"
        | "/v1/namespaces/{namespace}/spaces/{space}/viewers" => &["web_api", "presence"],
        path if is_comment_path(path) => &["web_api", "comments"],
        "/v1/namespaces/{namespace}/spaces/{space}/pins"
        | "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}"
        | "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move" => &["web_api", "pins"],
        "/v1/namespaces/{namespace}/search" => &["web_api", "search_by_key", "search_by_name"],
        "/v1/discovery" | "/v1/skill" => &[],
        "/v1/openapi.json" => &["api_reference"],
        path if path.starts_with("/v1/me/") => me_surfaces(path, method),
        path if path.starts_with("/v1/server/") => &["web_api", "server_settings"],
        "/v1/namespaces/{namespace}/links/{token}" => &["web_api", "short_links"],
        "/v1/namespaces/{namespace}/step-ups" => &["web_api", "step_up"],
        "/v1/namespaces/{namespace}/sign-ins" if method == "post" => &["oauth"],
        "/v1/namespaces/{namespace}/tokens" if method == "post" => &["web_api", "tokens"],
        "/v1/namespaces/{namespace}/tokens/{token}/revoke" => &["web_api", "tokens"],
        "/v1/namespaces/{namespace}/audit-events" => &["web_api", "audit_log"],
        "/v1/namespaces/{namespace}/inbox"
        | "/v1/namespaces/{namespace}/inbox/{update}"
        | "/v1/namespaces/{namespace}/inbox/counts"
        | "/v1/namespaces/{namespace}/inbox/mark-read" => &["web_api", "inbox"],
        "/v1/namespaces/{namespace}/since-you-looked"
        | "/v1/namespaces/{namespace}/mark-seen"
        | "/v1/namespaces/{namespace}/spaces/{space}/mark-seen" => &["web_api", "seen_state"],
        "/v1/namespaces/{namespace}/feed/mutes"
        | "/v1/namespaces/{namespace}/feed/mutes/{mute}" => &["web_api", "mutes"],
        "/v1/namespaces/{namespace}/figures/{figure}"
        | "/v1/namespaces/{namespace}/figures/agent-spend" => &["web_api", "figures"],
        "/v1/namespaces/{namespace}/figures/returned-failed"
        | "/v1/namespaces/{namespace}/spaces/{space}/tasks/outcomes" => {
            &["web_api", "figures", "returned_failed"]
        }
        path if path.starts_with("/v1/namespaces/{namespace}/home/") => &["web_api", "home"],
        "/v1/namespaces/{namespace}/views/{view}" => &["web_api", "live_view"],
        "/v1/namespaces/{namespace}/spaces/{space}/layout"
        | "/v1/namespaces/{namespace}/spaces/{space}/layout/restore"
        | "/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide"
        | "/v1/namespaces/{namespace}/spaces/{space}/template" => &["web_api", "overview"],
        _ => &["web_api"],
    }
}

fn is_comment_path(path: &str) -> bool {
    matches!(
        path,
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments"
            | "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}/text"
            | "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}"
            | "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments"
            | "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}/text"
            | "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}"
            | "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments"
            | "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}/text"
            | "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}"
            | "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/comments"
            | "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments"
            | "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text"
            | "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}"
    )
}

fn me_surfaces(path: &str, method: &str) -> &'static [&'static str] {
    match path {
        "/v1/me/notification-settings" => &["web_api", "notifications"],
        "/v1/me/profile" => &["web_api", "profile"],
        "/v1/me/email-changes/confirm" | "/v1/me/email-changes/state" => &["profile"],
        "/v1/me/account" => {
            if method == "delete" {
                &["web_api", "account_deletion"]
            } else {
                &["sign_in", "sign_up"]
            }
        }
        "/v1/me/bot-checks" => &["sign_in", "sign_up", "recovery"],
        "/v1/me/recovery-links" | "/v1/me/recovery-links/state" => &["recovery"],
        "/v1/me/account/confirmation-links" => &["sign_in", "sign_up"],
        "/v1/me/password" => &["sign_in", "recovery", "sign_in_security"],
        "/v1/me/identities" | "/v1/me/identities/{identity}" => identity_surfaces(path, method),
        "/v1/me/sessions" | "/v1/me/sessions/{session}" => session_surfaces(path, method),
        "/v1/me/sessions/refresh"
        | "/v1/me/setup-links/by-code"
        | "/v1/me/setup-links/{link}/confirm-links"
        | "/v1/me/sign-in-attempts"
        | "/v1/me/username/accept" => &["sign_in"],
        "/v1/me/device-requests/{user_code}" => &["cli_sign_in"],
        "/v1/me/cli-steps" | "/v1/me/cli-steps/{id}" => &["web_api", "cli_sign_in"],
        "/v1/me/sign-in-requests/authorize" | "/v1/me/sign-in-requests/{request}" => &["oauth"],
        _ => &["web_api"],
    }
}

fn identity_surfaces(path: &str, method: &str) -> &'static [&'static str] {
    if path == "/v1/me/identities" && method == "post" {
        &["web_api", "sign_in_security", "social_sign_in"]
    } else {
        &["web_api", "sign_in_security"]
    }
}

fn session_surfaces(path: &str, method: &str) -> &'static [&'static str] {
    if path == "/v1/me/sessions/{session}" {
        &["web_api", "sign_in", "sign_in_security"]
    } else if method == "get" {
        &["web_api", "sign_in_security"]
    } else {
        &["sign_in"]
    }
}

fn host_route<'a>(routes: &'a [HostRoute], path: &str) -> Option<&'a HostRoute> {
    routes.iter().find(|route| {
        path == route.path
            || path
                .strip_prefix(route.path)
                .is_some_and(|tail| tail.starts_with('/'))
    })
}

fn host_released(route: &HostRoute, path: &str, method: &str, released: &Released) -> bool {
    route
        .surface
        .is_none_or(|surface| released.contains(surface))
        && route.method_surfaces.iter().all(|gate| {
            let matches = path
                .strip_prefix(route.path)
                .is_some_and(|tail| tail.trim_matches('/') == gate.path.trim_matches('/'))
                && (gate.method.as_str().eq_ignore_ascii_case(method)
                    || (gate.method == Method::GET && method == "head"));
            !matches || released.contains(gate.surface)
        })
}

fn internal(operation: &Operation) -> bool {
    operation
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.get(INTERNAL_EXTENSION))
        == Some(&Value::Bool(true))
}
