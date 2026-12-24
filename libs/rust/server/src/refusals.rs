use std::collections::HashSet;
use std::ptr;
use std::sync::Arc;

use lorebay_core::{CORE_REQUEST_KINDS, HostRequestKind, WidgetKindEntry};
use lorebay_jobs::{Job, ProcessRole, RunnerError, check_jobs};
use lorebay_messages::{Catalogs, Locale};
use lorebay_notifications::TypeRegistryError;
use lorebay_problem::ErrorCode;
use lorebay_storage::{ErasureCause, ScopeKind};
use lorebay_types::{Bases, is_reserved};
use thiserror::Error;
use url::Url;

use crate::bases::join;
use crate::discovery::DISCOVERY_PATH;
use crate::router::{CORE_NAMESPACE_AREAS, NAMESPACES, OSS_ROUTES};
use crate::{HostRoute, Listener, catalogs};

/// The item that prevents a server from starting.
#[derive(Debug, Error)]
pub enum ServerError {
    #[error("default_language {language:?} is not a language this server offers: {offered}")]
    DefaultLanguage { language: String, offered: String },
    #[error("duplicate job {key}")]
    DuplicateJob { key: String },
    #[error("duplicate lease key {key} in class {class}")]
    DuplicateLeaseKey { class: i32, key: i32 },
    #[error("duplicate problem code {code}")]
    DuplicateProblemCode { code: String },
    #[error("duplicate purge function {name} for {scope_kind:?} and {cause:?}")]
    DuplicatePurgeFunction {
        scope_kind: ScopeKind,
        cause: ErasureCause,
        name: String,
    },
    #[error("duplicate request kind {name}")]
    DuplicateRequestKind { name: String },
    #[error("duplicate host route {path}")]
    DuplicateRoute { path: String },
    #[error("duplicate widget kind {kind}")]
    DuplicateWidgetKind { kind: String },
    #[error("host table {table} has a foreign key into OSS table {oss_table}")]
    HostForeignKeyIntoOssTable { table: String, oss_table: String },
    #[error("host migration changes OSS table {table}")]
    HostMigrationChangesOssTable { table: String },
    #[error("host problem code {code} is in one of Core's categories")]
    HostProblemCodeInCoreCategory { code: String },
    #[error("host route {path} collides with OSS route {oss_route}")]
    HostRouteCollidesWithOssRoute { path: String, oss_route: String },
    #[error("host route {path} is outside the reserved roots")]
    HostRouteOutsideReservedRoots { path: String },
    #[error("invalid host route path {path:?}")]
    InvalidRoutePath { path: String },
    #[error(
        "widget kind {kind} needs at most 100 letters, digits, `.`, `_` or `-`, and sizes among s, m and l"
    )]
    InvalidWidgetKind { kind: String },
    #[error("invalid message catalogs: {faults}")]
    MessageCatalog { faults: String },
    #[error("missing {listener} listener for role {role:?}")]
    MissingListener {
        listener: &'static str,
        role: ProcessRole,
    },
    #[error(transparent)]
    NotificationType(#[from] TypeRegistryError),
    #[error("overlapping host routes {first} and {second}")]
    OverlappingRoutes { first: String, second: String },
    #[error("unexpected {listener} listener when role {role:?} is not configured")]
    UnexpectedListener {
        listener: &'static str,
        role: ProcessRole,
    },
    #[error("widget kind {kind} needs a <prefix>.<name> form")]
    UnprefixedWidgetKind { kind: String },
    #[error("OpenAPI path {path} has no registered host route")]
    UnregisteredOpenApiPath { path: String },
}

pub(crate) fn check_routes(routes: &[HostRoute]) -> Result<(), ServerError> {
    for route in routes {
        let path = route.path;
        if !path.starts_with('/')
            || path == "/"
            || path.ends_with('/')
            || path.split('/').any(|segment| {
                segment.starts_with([':', '*'])
                    || (segment.contains(['{', '}'])
                        && segment
                            .strip_prefix('{')
                            .and_then(|name| name.strip_suffix('}'))
                            .is_none_or(|name| name.is_empty() || name.contains(['{', '}', '*'])))
            })
        {
            return Err(ServerError::InvalidRoutePath { path: path.into() });
        }
    }
    for route in routes {
        if let Some(oss_route) = OSS_ROUTES.iter().copied().chain(["/api/v1"]).find(|oss| {
            overlapping(route.path, oss) && !(*oss == NAMESPACES && host_namespace_path(route.path))
        }) {
            return Err(ServerError::HostRouteCollidesWithOssRoute {
                path: route.path.into(),
                oss_route: oss_route.into(),
            });
        }
    }
    for route in routes {
        if !is_reserved(route.path.split('/').nth(1).unwrap_or_default()) {
            return Err(ServerError::HostRouteOutsideReservedRoots {
                path: route.path.into(),
            });
        }
    }
    check_host_overlaps(routes)
}

pub(crate) fn check_public_routes(routes: &[HostRoute], bases: &Bases) -> Result<(), ServerError> {
    for route in routes
        .iter()
        .filter(|route| route.listener == Listener::Public)
    {
        let base = if route.path.starts_with("/v1/") {
            &bases.api
        } else {
            &bases.web
        };
        let path = join(base, route.path);
        let namespaces = join(base, NAMESPACES);
        let native = public_families(bases)
            .into_iter()
            .filter(|(owner, _)| owner.origin() == base.origin())
            .map(|(_, path)| path)
            .chain(["/healthz".to_owned(), "/readyz".to_owned()]);
        let exclusive = [&bases.api, &bases.mcp]
            .into_iter()
            .filter(|other| other.origin() == base.origin() && !ptr::eq(*other, base))
            .map(|other| other.path().trim_end_matches('/').to_owned())
            .chain(
                (bases.previews.is_none() && base.origin() == bases.web.origin())
                    .then(|| join(&bases.web, "/previews")),
            );
        if let Some(oss_route) = native.chain(exclusive).find(|oss| {
            overlapping(&path, oss) && !(host_namespace_path(route.path) && *oss == namespaces)
        }) {
            return Err(ServerError::HostRouteCollidesWithOssRoute {
                path: route.path.into(),
                oss_route,
            });
        }
    }
    Ok(())
}

pub(crate) fn check_server_jobs(jobs: &[Arc<dyn Job>]) -> anyhow::Result<()> {
    check_jobs(jobs).map_err(|error| match error {
        RunnerError::DuplicateJob { key } => ServerError::DuplicateJob { key }.into(),
        RunnerError::DuplicateLeaseKey { class, key, .. } => {
            ServerError::DuplicateLeaseKey { class, key }.into()
        }
        error => error.into(),
    })
}

pub(crate) fn check_problem_codes(codes: &[ErrorCode]) -> Result<(), ServerError> {
    let core = catalogs(None);
    for (index, declared) in codes.iter().enumerate() {
        let code = declared.code;
        let category = code.split_once('.').map_or(code, |(category, _)| category);
        if CORE_PROBLEM_CATEGORIES.contains(&category) {
            return Err(ServerError::HostProblemCodeInCoreCategory { code: code.into() });
        }
        if codes[..index].iter().any(|earlier| earlier.code == code) {
            return Err(ServerError::DuplicateProblemCode { code: code.into() });
        }
        let id = message_id(code);
        if core.title(&id, &Locale::ENGLISH).is_some() {
            let faults = format!("problem code {code} has the message ID {id} of a Core code");
            return Err(ServerError::MessageCatalog { faults });
        }
        if let Some(earlier) = codes[..index]
            .iter()
            .find(|earlier| message_id(earlier.code) == id)
        {
            let earlier = earlier.code;
            let faults = format!("problem codes {earlier} and {code} share the message ID {id}");
            return Err(ServerError::MessageCatalog { faults });
        }
    }
    Ok(())
}

pub(crate) fn check_catalogs(
    catalogs: &Catalogs,
    default_language: &str,
) -> Result<(), ServerError> {
    let faults = catalogs.conflicts();
    if !faults.is_empty() {
        let faults = faults.join("; ");
        return Err(ServerError::MessageCatalog { faults });
    }
    let offered: Vec<&str> = catalogs
        .offered()
        .iter()
        .copied()
        .map(Locale::as_str)
        .collect();
    if !offered.contains(&default_language) {
        return Err(ServerError::DefaultLanguage {
            language: default_language.into(),
            offered: offered.join(", "),
        });
    }
    Ok(())
}

// Must match the ID lorebay-problem looks a code's title up by.
fn message_id(code: &str) -> String {
    code.replace(['.', '_'], "-")
}

// Core answers every code under these categories, so a Host's codes carry its own prefix.
const CORE_PROBLEM_CATEGORIES: &[&str] = &[
    "access",
    "agent",
    "agent_file",
    "agent_sign_in",
    "auth",
    "bot_check",
    "caller",
    "checkpoint",
    "cli_sign_in",
    "comment",
    "export",
    "file",
    "idempotency",
    "inbox",
    "goal",
    "figures",
    "home",
    "knowledge",
    "layout",
    "member",
    "not_found",
    "notifications",
    "password",
    "person",
    "person_request",
    "previews",
    "profile",
    "render",
    "request",
    "server",
    "session",
    "setup_link",
    "sign_in",
    "sign_out",
    "sign_up",
    "space",
    "storage",
    "task",
    "tenant",
    "validation",
];

fn public_families(bases: &Bases) -> Vec<(&Url, String)> {
    let mut families: Vec<_> = OSS_ROUTES
        .iter()
        .filter(|path| {
            path.starts_with("/v1/")
                || matches!(
                    **path,
                    "/oauth/token" | "/oauth/device" | "/oauth/jwks" | "/oauth/register"
                )
        })
        .map(|path| (&bases.api, join(&bases.api, path)))
        .chain(
            ["/oauth/authorize", "/sign-in/code"]
                .into_iter()
                .map(|path| (&bases.web, join(&bases.web, path))),
        )
        .collect();
    families.push((
        &bases.mcp,
        bases.mcp.path().trim_end_matches('/').to_owned(),
    ));
    for origin in [&bases.web, &bases.api, &bases.mcp] {
        families.push((origin, DISCOVERY_PATH.to_owned()));
        for (prefix, base) in [
            ("/.well-known/oauth-authorization-server", &bases.api),
            ("/.well-known/oauth-protected-resource", &bases.mcp),
        ] {
            families.push((
                origin,
                format!("{prefix}{}", base.path().trim_end_matches('/')),
            ));
        }
    }
    families
}

fn check_host_overlaps(routes: &[HostRoute]) -> Result<(), ServerError> {
    for (index, route) in routes.iter().enumerate() {
        for other in &routes[index + 1..] {
            if route.path == other.path {
                return Err(ServerError::DuplicateRoute {
                    path: route.path.into(),
                });
            }
            if overlapping(route.path, other.path) {
                return Err(ServerError::OverlappingRoutes {
                    first: route.path.into(),
                    second: other.path.into(),
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn overlapping(first: &str, second: &str) -> bool {
    first
        .split('/')
        .zip(second.split('/'))
        .all(|(first, second)| first == second || parameter(first) || parameter(second))
}

fn host_namespace_path(path: &str) -> bool {
    let mut segments = path.split('/').skip(1);
    segments.next() == Some("v1")
        && segments.next() == Some("namespaces")
        && segments.next() == Some("{namespace}")
        && segments.next().is_some_and(|prefix| {
            !prefix.is_empty() && !parameter(prefix) && !CORE_NAMESPACE_AREAS.contains(&prefix)
        })
}

fn parameter(segment: &str) -> bool {
    segment.starts_with('{') && segment.ends_with('}')
}

pub(crate) fn check_widget_kinds(kinds: &[WidgetKindEntry]) -> Result<(), ServerError> {
    let mut names = HashSet::new();
    for WidgetKindEntry { kind, sizes, .. } in kinds {
        // The kind is stored in a bounded column and named in a suggestion's path.
        let fits = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
        let sized = !sizes.is_empty() && sizes.iter().all(|size| ["s", "m", "l"].contains(size));
        if kind.len() > 100 || !kind.chars().all(fits) || !sized {
            return Err(ServerError::InvalidWidgetKind {
                kind: (*kind).into(),
            });
        }
        if !kind
            .split_once('.')
            .is_some_and(|(prefix, name)| !prefix.is_empty() && !name.is_empty())
        {
            return Err(ServerError::UnprefixedWidgetKind {
                kind: (*kind).into(),
            });
        }
        if !names.insert(*kind) {
            return Err(ServerError::DuplicateWidgetKind {
                kind: (*kind).into(),
            });
        }
    }
    Ok(())
}

pub(crate) fn check_request_kinds(kinds: &[Arc<dyn HostRequestKind>]) -> Result<(), ServerError> {
    let mut names = CORE_REQUEST_KINDS.to_vec();
    for kind in kinds {
        let name = kind.name();
        if names.contains(&name) {
            return Err(ServerError::DuplicateRequestKind { name: name.into() });
        }
        names.push(name);
    }
    Ok(())
}
