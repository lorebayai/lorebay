use axum::Router;
use axum::http::Method;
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

/// Gates one method at one router-local path. A closed GET also closes HEAD.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MethodSurface {
    pub method: Method,
    /// Path within the router, ignoring surrounding slashes. Use `/` for the mounted root.
    pub path: &'static str,
    pub surface: Surface,
}

/// Public logical `/v1/...` paths mount beneath `bases.api` (`/api/v1` by default).
/// Only unsigned Public `/v1/...` routes also mount at their direct Internal paths.
/// Use `internal_only` with `Listener::Internal` and no whole-route or method surfaces.
///
/// For unsigned routes a closed gate verifies any sent bearer before refusing the request,
/// ahead of route limits. Signed routes read within body limits and verify the signature
/// before either release gate, with no bearer verification by the gates.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostRoute {
    pub listener: Listener,
    /// For namespace paths, handlers use `lorebay_core::resolve_caller_namespace` to return not
    /// found for a missing slug, a nonmember, or a namespace outside the CLI sign-in's binding,
    /// even when the caller belongs to both namespaces.
    pub path: &'static str,
    pub router: Router<AppState>,
    #[builder(default = RouteLimits::builder().build())]
    pub limits: RouteLimits,
    /// The whole-route gate runs before any method gates.
    #[builder(default = None)]
    pub surface: Option<Surface>,
    /// Independent gates for methods on specific paths within the router.
    #[builder(default = Vec::new())]
    pub method_surfaces: Vec<MethodSurface>,
    /// The capabilities these routes provide.
    #[builder(default = Vec::new())]
    pub provides: Vec<Capability>,
    /// Checks external callbacks after a bounded body read, before release gates, method and media type.
    #[builder(default = None)]
    pub signature: Option<SignatureCheck>,
}
