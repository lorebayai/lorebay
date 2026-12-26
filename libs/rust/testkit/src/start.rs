//! Host-neutral contracts for executable API scenarios.

use std::env;
use std::fmt::{self, Debug, Formatter};

use anyhow::Result;
use futures_util::future::LocalBoxFuture;
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::TwoTenants;

/// Additional host routes and tools, executed by the shared sweep.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostCases {
    #[builder(default = Vec::new())]
    pub routes: Vec<RouteCase>,
    #[builder(default = Vec::new())]
    pub tools: Vec<McpToolCase>,
}

/// Credentials exercise the distinct browser, CLI and agent boundaries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthKind {
    AgentSignIn,
    BrowserSession,
    CliDevice,
}

/// Database selection is passed to the host without changing process state.
#[derive(Clone, Copy, Debug)]
pub enum DbBackend {
    Postgres,
    Sqlite,
}

/// The two acceptance modes use separately provisioned accounts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NamespaceMode {
    OrgAndPersonal,
    PersonalOnly,
}

/// The host's account store determines the exact unknown setup-link refusal.
#[derive(Clone, Copy, Debug)]
pub enum SetupLinks {
    Offered,
    Unavailable,
}

impl SetupLinks {
    pub fn refusal(self) -> (StatusCode, &'static str) {
        match self {
            Self::Offered => (StatusCode::NOT_FOUND, "not_found.generic"),
            Self::Unavailable => (StatusCode::CONFLICT, "setup_link.not_offered"),
        }
    }
}

/// Host configuration shared by the fixture and isolation acceptance suite.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TestConfig {
    pub backend: DbBackend,
    pub mode: NamespaceMode,
}

impl TestConfig {
    pub fn from_environment(mode: NamespaceMode) -> Self {
        let backend = if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
            DbBackend::Postgres
        } else {
            DbBackend::Sqlite
        };
        Self::builder().backend(backend).mode(mode).build()
    }
}

/// Provisioning belongs to the host; shared scenarios only use HTTP and MCP.
pub trait FixtureHost: Send + Sync {
    fn setup_links(&self) -> SetupLinks;

    /// Hosts without a configured server org refuse account setup links even if the store offers links.
    fn server_account_setup_links(&self) -> SetupLinks {
        self.setup_links()
    }

    /// The isolation sweep provisions its org contributor with reach.
    fn make_person(
        &self,
        name: &str,
        org_role: Option<&str>,
    ) -> LocalBoxFuture<'_, Result<PersonHandle>>;

    fn org(&self, person: &PersonHandle) -> LocalBoxFuture<'_, Result<OrgHandle>>;

    fn mint_token<'a>(
        &'a self,
        person: &'a PersonHandle,
        namespace: &'a OrgHandle,
        kind: AuthKind,
    ) -> LocalBoxFuture<'a, Result<TokenHandle>>;

    fn set_space_hold<'a>(
        &'a self,
        tenant_id: &'a str,
        space_id: Option<Uuid>,
        hold: Option<(&'a str, &'a str)>,
    ) -> LocalBoxFuture<'a, Result<()>>;

    fn finish(self: Box<Self>) -> LocalBoxFuture<'static, Result<()>>;
}

/// A discovered namespace, including Personal namespaces.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgHandle {
    pub id: String,
    pub slug: String,
}

/// An account and its runtime-created Personal namespace.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonHandle {
    pub account_id: String,
    pub username: String,
    pub personal: OrgHandle,
    pub browser: TokenHandle,
}

/// Bearer secrets are redacted from debug output.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TokenHandle {
    pub kind: AuthKind,
    pub bearer: String,
    #[builder(default = None)]
    pub refresh: Option<String>,
}

impl Debug for TokenHandle {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TokenHandle")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// A host case must return only after asserting its isolation outcome.
pub type CaseDriver =
    for<'a> fn(&'a RunningServer, &'a TwoTenants) -> LocalBoxFuture<'a, Result<()>>;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RouteCase {
    pub method: String,
    pub path: String,
    pub run: CaseDriver,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct McpToolCase {
    pub name: String,
    pub run: CaseDriver,
}

/// Owns the executable and its identity issuer until `finish`.
pub struct RunningServer {
    pub config: TestConfig,
    pub client: Client,
    pub public_api: String,
    pub internal: String,
    pub oauth: String,
    pub mcp: String,
    pub host_cases: HostCases,
    pub host: Box<dyn FixtureHost>,
}

impl RunningServer {
    pub fn request(
        &self,
        method: Method,
        path: &str,
        token: Option<&TokenHandle>,
    ) -> RequestBuilder {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.internal))
            .header("Lorebay-Client-Address", "127.0.0.1");
        if let Some(token) = token {
            request = request.bearer_auth(&token.bearer);
        }
        request
    }

    pub async fn finish(self) -> Result<()> {
        self.host.finish().await
    }
}
