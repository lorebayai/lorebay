use std::sync::Arc;

use lorebay_jobs::{Job, RunnerError, check_jobs};
use lorebay_notifications::TypeRegistryError;
use lorebay_storage::{ErasureCause, ScopeKind};
use lorebay_types::is_reserved;
use thiserror::Error;

use crate::HostRoute;
use crate::router::OSS_ROUTES;

/// The item that prevents a server from starting.
#[derive(Debug, Error)]
pub enum ServerError {
    #[error("duplicate job {key}")]
    DuplicateJob { key: String },
    #[error("duplicate lease key {key} in class {class}")]
    DuplicateLeaseKey { class: i32, key: i32 },
    #[error("duplicate purge function {name} for {scope_kind:?} and {cause:?}")]
    DuplicatePurgeFunction {
        scope_kind: ScopeKind,
        cause: ErasureCause,
        name: String,
    },
    #[error("duplicate host route {path}")]
    DuplicateRoute { path: String },
    #[error("host table {table} has a foreign key into OSS table {oss_table}")]
    HostForeignKeyIntoOssTable { table: String, oss_table: String },
    #[error("host migration changes OSS table {table}")]
    HostMigrationChangesOssTable { table: String },
    #[error("host route {path} collides with OSS route {oss_route}")]
    HostRouteCollidesWithOssRoute { path: String, oss_route: String },
    #[error("host route {path} is outside the reserved roots")]
    HostRouteOutsideReservedRoots { path: String },
    #[error("invalid host route path {path:?}")]
    InvalidRoutePath { path: String },
    #[error(transparent)]
    NotificationType(#[from] TypeRegistryError),
    #[error("overlapping host routes {first} and {second}")]
    OverlappingRoutes { first: String, second: String },
}

pub(crate) fn check_routes(routes: &[HostRoute]) -> Result<(), ServerError> {
    for route in routes {
        let path = route.path;
        if !path.starts_with('/')
            || path == "/"
            || path.ends_with('/')
            || path.split('/').any(|segment| {
                segment.contains(['{', '}'])
                    && segment
                        .strip_prefix('{')
                        .and_then(|name| name.strip_suffix('}'))
                        .is_none_or(|name| name.is_empty() || name.contains(['{', '}', '*']))
            })
        {
            return Err(ServerError::InvalidRoutePath { path: path.into() });
        }
    }
    for route in routes {
        if let Some(oss_route) = OSS_ROUTES
            .iter()
            .copied()
            .chain(["/api/v1"])
            .find(|oss| overlapping(route.path, oss))
        {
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

pub(crate) fn check_server_jobs(jobs: &[Arc<dyn Job>]) -> anyhow::Result<()> {
    check_jobs(jobs).map_err(|error| match error {
        RunnerError::DuplicateJob { key } => ServerError::DuplicateJob { key }.into(),
        RunnerError::DuplicateLeaseKey { class, key, .. } => {
            ServerError::DuplicateLeaseKey { class, key }.into()
        }
        error => error.into(),
    })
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

fn overlapping(first: &str, second: &str) -> bool {
    first
        .split('/')
        .zip(second.split('/'))
        .all(|(first, second)| first == second || parameter(first) || parameter(second))
}

fn parameter(segment: &str) -> bool {
    segment.starts_with('{') && segment.ends_with('}')
}
