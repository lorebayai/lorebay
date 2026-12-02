use axum::Router;
use typed_builder::TypedBuilder;

use crate::AppState;

/// The listener that serves a host route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Listener {
    /// Serves everyone: the CLI, agents and web apps.
    Public,
    /// Serves only the host's own web process.
    WebHost,
}

/// A host's own routes, nested under `path` on one listener.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostRoute {
    pub listener: Listener,
    pub path: &'static str,
    pub router: Router<AppState>,
    /// The capability these routes provide, such as `many_orgs`.
    #[builder(default = None)]
    pub provides: Option<&'static str>,
}
