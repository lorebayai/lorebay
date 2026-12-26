use anyhow::{Context, Result, ensure};
use chrono::Utc;
use futures_util::future::LocalBoxFuture;
use lorebay_core::fold_letters;
use lorebay_testkit::{
    AuthKind, FixtureHost, HostCases, OrgHandle, PersonHandle, RunningServer, SetupLinks,
    TestConfig, TokenHandle,
};
use reqwest::Method;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait, TransactionTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use super::Server;
use crate::accounts::device_sign_in::{codes, exchange};
use crate::helpers::Directory;
use crate::helpers::{REDIRECT_URI, TEST_PASSWORD, TEST_USERNAME, decode_claims};

#[expect(
    dead_code,
    reason = "the shared identity fixture also exports the hosted account adapter"
)]
mod issuer {
    lorebay_testkit::identity_fixture!();
    pub use identity_fixture::{FakeIssuer, IssuerGuard, TestSigningKey};
}

use issuer::{FakeIssuer, IssuerGuard, TestSigningKey};

pub struct TestIssuer {
    issuer: FakeIssuer,
    key: TestSigningKey,
    pub guard: IssuerGuard,
}

impl TestIssuer {
    pub async fn start() -> Result<Self> {
        let (issuer, guard) = FakeIssuer::start().await?;
        let key = TestSigningKey::new("test")?;
        issuer.publish(&[&key]);
        Ok(Self { issuer, key, guard })
    }

    pub fn settings(&self) -> Value {
        let url = &self.issuer.url;
        json!({"issuer":url, "jwks_uri":format!("{url}/jwks"), "audience":AUDIENCE,
            "claims":{"fresh_methods":["pwd"],"fresh_auth_time":true}})
    }

    /// Signs a new identity's first token, with `claims` added.
    pub fn sign(&self, claims: &Value) -> Result<String> {
        let now = Utc::now().timestamp();
        let mut token = json!({"iss":self.issuer.url, "aud":AUDIENCE, "sub":Uuid::now_v7(),
            "sid":Uuid::now_v7(), "amr":["pwd"], "auth_time":now, "iat":now, "exp":now + 3600});
        for (name, value) in claims.as_object().context("claims object")? {
            token[name] = value.clone();
        }
        Ok(self.key.sign(&token)?.expose().clone())
    }
}

pub async fn start(config: TestConfig) -> Result<RunningServer> {
    let issuer = TestIssuer::start().await?;
    let server = Server::start_with(
        Directory::with_backend(config.backend).await,
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            settings["audit"] = json!(true);
            settings["release"]["comments"] = json!(true);
            settings["identity"]["sign_up"] = json!("open");
            settings["identity"]["issuers"] = json!([issuer.settings()]);
            settings["sign_in"]["advanced"]["registration"]["per_hour"] = json!(100);
        },
        None,
    )
    .await;
    Ok(RunningServer {
        config,
        client: server.client.clone(),
        public_api: server.api_base(),
        internal: format!("http://{}", server.internal_listen_address),
        oauth: format!("{}/oauth", server.api_base()),
        mcp: server.mcp_resource.clone(),
        host_cases: HostCases::default(),
        host: Box::new(DaemonHost { server, issuer }),
    })
}

const ORG_PERSON_COLS: [&str; 9] = [
    "id",
    "tenant_id",
    "username",
    "name",
    "name_folded",
    "created_at",
    "left",
    "context_owner",
    "reach",
];

// The daemon has no setup-link issuer; this fixture links hosted accounts into its org.
pub async fn link_org(server: &Server, account: &str, username: &str, role: &str) -> Result<()> {
    let database = server.open_database().await;
    let transaction = database.begin().await?;
    let person = Uuid::now_v7();
    let tenant = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("space_tenant"))
        .and_where(Expr::col(Alias::new("slug")).eq("team"))
        .to_owned();
    let select = Query::select()
        .expr(Expr::value(person))
        .expr(Expr::col(Alias::new("id")))
        .expr(Expr::value(username))
        .expr(Expr::value(username))
        .expr(Expr::value(fold_letters(username)))
        .expr(Expr::value(Utc::now().fixed_offset()))
        .expr(Expr::value(false))
        .expr(Expr::value(Uuid::now_v7()))
        .expr(Expr::value(role == "contributor"))
        .from(Alias::new("space_tenant"))
        .and_where(Expr::col(Alias::new("slug")).eq("team"))
        .to_owned();
    let columns = ORG_PERSON_COLS.map(Alias::new);
    let role = if role == "owner" { "admin" } else { "member" };
    transaction
        .execute(
            &Query::insert()
                .into_table(Alias::new("space_person"))
                .columns(columns)
                .select_from(select)?
                .to_owned(),
        )
        .await?;
    let select = Query::select()
        .expr(Expr::value(Uuid::parse_str(account)?))
        .expr(Expr::col(Alias::new("id")))
        .expr(Expr::value(person))
        .expr(Expr::value(role))
        .from_subquery(tenant, Alias::new("org"))
        .to_owned();
    transaction
        .execute(
            &Query::insert()
                .into_table(Alias::new("account_person"))
                .columns(["account_id", "tenant_id", "person_id", "role"].map(Alias::new))
                .select_from(select)?
                .to_owned(),
        )
        .await?;
    transaction.commit().await?;
    database.close().await?;
    Ok(())
}

const AUDIENCE: &str = "identity-conformance";

struct DaemonHost {
    server: Server,
    issuer: TestIssuer,
}

lorebay_testkit::__fixture_space_hold!(lorebay_testkit::hold_messages);

impl Server {
    pub async fn set_test_space_hold(
        &self,
        tenant_id: &str,
        space_id: Option<Uuid>,
        hold: Option<&str>,
    ) -> Result<()> {
        set_fixture_hold(
            self.directory.database_url().unwrap_or_else(|| {
                format!(
                    "sqlite:{}",
                    self.directory.path().join("data/lorebay.sqlite3").display()
                )
            }),
            tenant_id,
            space_id,
            hold,
        )
        .await
    }
}

impl FixtureHost for DaemonHost {
    fn set_space_hold<'a>(
        &'a self,
        tenant_id: &'a str,
        space_id: Option<Uuid>,
        hold: Option<&'a str>,
    ) -> LocalBoxFuture<'a, Result<()>> {
        Box::pin(self.server.set_test_space_hold(tenant_id, space_id, hold))
    }

    fn setup_links(&self) -> SetupLinks {
        SetupLinks::Unavailable
    }

    fn make_person(
        &self,
        name: &str,
        org_role: Option<&str>,
    ) -> LocalBoxFuture<'_, Result<PersonHandle>> {
        let username = format!("{name}-{}", &Uuid::now_v7().simple().to_string()[20..]);
        let role = org_role.map(str::to_owned);
        Box::pin(async move {
            let bearer = self.issuer.sign(&json!({
                "email":format!("{username}@example.com"), "email_verified":true,
                "name":username, "preferred_username":username}))?;
            let profile = self.server.hosted_profile(&bearer).await?;
            let browser = TokenHandle::builder()
                .kind(AuthKind::BrowserSession)
                .bearer(bearer)
                .build();
            let account_id = profile["id"].as_str().context("profile id")?.to_owned();
            if let Some(role) = role {
                link_org(&self.server, &account_id, &username, &role).await?;
            }
            let namespaces: Value = self
                .server
                .internal(Method::GET, "/v1/namespaces", "127.0.0.1")
                .bearer_auth(&browser.bearer)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            let personal = namespaces["items"]
                .as_array()
                .context("namespaces items")?
                .iter()
                .find(|item| item["slug"] == profile["username"])
                .context("personal namespace")?;
            Ok(PersonHandle::builder()
                .account_id(account_id)
                .username(profile["username"].as_str().context("username")?)
                .personal(namespace_handle(personal)?)
                .browser(browser)
                .build())
        })
    }

    fn org(&self, person: &PersonHandle) -> LocalBoxFuture<'_, Result<OrgHandle>> {
        let bearer = person.browser.bearer.clone();
        Box::pin(async move {
            let namespace: Value = self
                .server
                .internal(Method::GET, "/v1/namespaces/team", "127.0.0.1")
                .bearer_auth(bearer)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            namespace_handle(&namespace)
        })
    }

    fn mint_token<'a>(
        &'a self,
        person: &'a PersonHandle,
        namespace: &'a OrgHandle,
        kind: AuthKind,
    ) -> LocalBoxFuture<'a, Result<TokenHandle>> {
        Box::pin(async move {
            let tokens = match kind {
                AuthKind::BrowserSession => return Ok(person.browser.clone()),
                AuthKind::CliDevice => self.cli_token(person, namespace).await?,
                AuthKind::AgentSignIn => {
                    let client = self
                        .server
                        .register_client(&format!("sweep-{}", Uuid::now_v7()))
                        .await;
                    let resource = format!(
                        "{}/{}/{}",
                        self.server.mcp_resource, namespace.slug, namespace.id
                    );
                    let code = self
                        .server
                        .approve_code_for(&client, &person.browser.bearer, Some(&resource))
                        .await;
                    self.server
                        .exchange_code_at(&client, &code, REDIRECT_URI)
                        .await
                        .error_for_status()?
                        .json::<Value>()
                        .await?
                }
            };
            Ok(TokenHandle::builder()
                .kind(kind)
                .bearer(tokens["access_token"].as_str().context("access token")?)
                .refresh(tokens["refresh_token"].as_str().map(str::to_owned))
                .build())
        })
    }

    fn finish(self: Box<Self>) -> LocalBoxFuture<'static, Result<()>> {
        Box::pin(async move {
            self.server.stop().await;
            self.issuer.guard.finish().await
        })
    }
}

impl DaemonHost {
    async fn cli_token(&self, person: &PersonHandle, namespace: &OrgHandle) -> Result<Value> {
        let pending = codes(&self.server).await;
        let path = format!(
            "/v1/me/device-requests/{}",
            pending["user_code"].as_str().context("user code")?
        );
        let response = self
            .server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(&person.browser.bearer)
            .json(&json!({"decision":"confirm", "namespace":namespace.slug}))
            .send()
            .await?;
        ensure!(
            response.status().is_success(),
            "CLI approval: {}",
            response.text().await?
        );
        let tokens: Value = exchange(&self.server, "lorebay-cli", &pending)
            .await
            .error_for_status()?
            .json()
            .await?;
        let claims = decode_claims(
            tokens["access_token"]
                .as_str()
                .context("CLI access token")?,
        );
        ensure!(
            claims["tenant_id"] == namespace.id,
            "CLI token must bind to the selected namespace"
        );
        Ok(tokens)
    }
}

fn namespace_handle(value: &Value) -> Result<OrgHandle> {
    Ok(OrgHandle::builder()
        .id(value["id"].as_str().context("namespace id")?)
        .slug(value["slug"].as_str().context("namespace slug")?)
        .build())
}
