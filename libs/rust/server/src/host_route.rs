use axum::Router;
use lorebay_http::RouteLimits;
use lorebay_types::Surface;
use typed_builder::TypedBuilder;

use crate::{AppState, SignatureCheck};

/// Capabilities a host's routes contribute to discovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    /// Offered only when the route has no surface or its surface is released.
    CreateOrg,
    /// Offered whenever the route declares it, regardless of its surface.
    ManyOrgs,
}

/// The listener that serves a host route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Listener {
    /// Serves only the host's own web process.
    Internal,
    /// Serves everyone: the CLI, agents and web apps.
    Public,
}

/// Public logical `/v1/...` routes mount beneath `bases.api` (`/api/v1` by default); Internal stays direct.
/// With a surface, routes must not contain `internal_only`; select `Listener::Internal` for Internal-only host routes.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostRoute {
    pub listener: Listener,
    pub path: &'static str,
    pub router: Router<AppState>,
    #[builder(default = RouteLimits::builder().build())]
    pub limits: RouteLimits,
    #[builder(default = None)]
    pub surface: Option<Surface>,
    /// The capabilities these routes provide.
    #[builder(default = Vec::new())]
    pub provides: Vec<Capability>,
    /// Checks external callbacks before the release gate, method and media type, after a bounded body read.
    #[builder(default = None)]
    pub signature: Option<SignatureCheck>,
}
