use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use axum::http::Method;
use futures_util::future::BoxFuture;
use lorebay_http::RouteLimits;
use lorebay_types::Surface;
use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{AppState, SignatureCheck};

/// Capabilities a host's routes contribute to discovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    /// Offered only when the route has no surface or its surface is released.
    CreateOrg,
    /// Offered whenever the route declares it, regardless of its surface.
    ManyOrgs,
}

/// An extension a host registers for discovery and the rendered agent skill.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostExtension {
    /// Snake-case extension code matching its surface name.
    pub name: String,
    /// The words the rendered skill names this extension by.
    pub description: String,
    /// The surface whose release lists the extension; `None` for an extension no surface gates.
    #[builder(default = None)]
    pub surface: Option<Surface>,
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

/// Resolves the web page an emailed confirm link opens for a setup link.
pub trait ConfirmLinkPage: Send + Sync {
    /// Returns an absolute path on the web base, or `None` if this route has no page for the link.
    fn confirm_link_page<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        setup_link_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<String>>>;
}

/// Public logical `/v1/...` paths mount beneath `bases.api` (`/api/v1` by default).
/// Only unsigned Public `/v1/...` routes also mount at their direct Internal paths.
/// Use `internal_only` with `Listener::Internal` and no whole-route or method surfaces.
///
/// For unsigned routes a closed gate verifies any sent bearer before refusing the request,
/// ahead of route limits. Signed routes read within body limits and verify the signature
/// before either release gate, with no bearer verification by the gates.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostRoute {
    pub listener: Listener,
    /// For namespace paths, handlers use `lorebay_core::resolve_caller_namespace`, which takes a
    /// slug or ID and returns not found for a missing one, a nonmember, or a namespace outside the
    /// CLI sign-in's binding, even when the caller belongs to both namespaces.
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
    /// Overrides the shared setup page for links this route owns.
    #[builder(default = None)]
    pub confirm_link_page: Option<Arc<dyn ConfirmLinkPage>>,
    /// Lets a session held at the second step reach these routes.
    #[builder(default = false)]
    pub second_step: bool,
}

impl Debug for HostRoute {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("HostRoute")
            .field("listener", &self.listener)
            .field("path", &self.path)
            .field("router", &self.router)
            .field("limits", &self.limits)
            .field("surface", &self.surface)
            .field("method_surfaces", &self.method_surfaces)
            .field("provides", &self.provides)
            .field("signature", &self.signature)
            .field("confirm_link_page", &self.confirm_link_page.is_some())
            .field("second_step", &self.second_step)
            .finish()
    }
}
