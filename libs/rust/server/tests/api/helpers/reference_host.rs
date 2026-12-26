use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use futures_util::future::LocalBoxFuture;
use lorebay_testkit::isolation_text as text;
use lorebay_testkit::{
    AuthKind, FixtureHost, OrgHandle, PersonHandle, RunningServer, SetupLinks, TestConfig,
    TokenHandle,
};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use self::identity_fixture::{FakeIssuer, IssuerGuard, TestSigningKey};
use self::process::{Process, TIMEOUT};

pub use cases::foreign_person;
pub use credentials::caller_token;

mod cases;
mod credentials;
mod process;

lorebay_testkit::identity_fixture!();

pub const DEVICE: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

pub async fn start(config: TestConfig) -> Result<RunningServer> {
    Ok(start_with_provider(config).await?.0)
}

pub async fn start_with_provider(config: TestConfig) -> Result<(RunningServer, String)> {
    let host = open_host(&config, "0s").await?;
    let provider_url = host.issuer.url.clone();
    Ok((server_handle(config, host), provider_url))
}

pub async fn start_with_fresh_sign_in(
    config: TestConfig,
) -> Result<(
    RunningServer,
    impl Fn((Uuid, Uuid), u64) -> Result<TokenHandle>,
    String,
)> {
    let host = open_host(&config, "10m").await?;
    let issuer = host.issuer.url.clone();
    let key = host.key.clone();
    let sign = move |ids, auth_time| signed_browser(&key, &issuer, "alice", ids, auth_time);
    let database_url = host.process.database_url();
    Ok((server_handle(config, host), sign, database_url))
}

pub async fn start_with_sign_up(
    config: TestConfig,
    mode: Option<&str>,
) -> Result<(RunningServer, PersonHandle, PersonHandle, String)> {
    let mut host = open_host(&config, "0s").await?;
    let owner = host.make_person("alice", Some("owner")).await?;
    let existing = if mode == Some("closed") {
        Some(host.make_person("bob", None).await?)
    } else {
        None
    };
    host.process.restart_with_sign_up(mode).await?;
    let existing = if let Some(person) = existing {
        person
    } else {
        let person = host.make_person("bob", Some("contributor")).await?;
        host.process.restart_with_sign_up(mode).await?;
        person
    };
    host.client = Client::builder().no_proxy().timeout(TIMEOUT).build()?;
    let provider_url = host.issuer.url.clone();
    Ok((server_handle(config, host), owner, existing, provider_url))
}

async fn open_host(config: &TestConfig, fresh_sign_in_for: &str) -> Result<ReferenceHost> {
    let (issuer, guard) = FakeIssuer::start().await?;
    let key = TestSigningKey::new("reference")?;
    issuer.publish(&[&key]);
    let process = Process::start(
        config.backend,
        json!({"issuer":issuer.url,"jwks_uri":format!("{}/jwks",issuer.url),"audience":"identity-conformance",
            "claims":{"fresh_methods":["pwd"],"fresh_auth_time":true}}),
        fresh_sign_in_for,
    ).await?;
    Ok(ReferenceHost {
        process,
        client: Client::builder().no_proxy().timeout(TIMEOUT).build()?,
        issuer,
        key,
        guard,
        org: OnceLock::new(),
    })
}

fn server_handle(config: TestConfig, host: ReferenceHost) -> RunningServer {
    RunningServer {
        config,
        client: host.client.clone(),
        public_api: format!("{}/api", host.process.public),
        internal: host.process.internal.clone(),
        oauth: format!("{}/api/oauth", host.process.public),
        mcp: format!("{}/mcp", host.process.public),
        host_cases: cases::host_cases(),
        host: Box::new(host),
    }
}

struct ReferenceHost {
    process: Process,
    client: Client,
    issuer: FakeIssuer,
    key: TestSigningKey,
    guard: IssuerGuard,
    org: OnceLock<(OrgHandle, PersonHandle)>,
}

lorebay_testkit::__fixture_space_hold!(lorebay_testkit::hold_messages);

impl FixtureHost for ReferenceHost {
    fn set_space_hold<'a>(
        &'a self,
        tenant_id: &'a str,
        space_id: Option<Uuid>,
        hold: Option<&'a str>,
    ) -> LocalBoxFuture<'a, Result<()>> {
        Box::pin(async move {
            set_fixture_hold(self.process.database_url(), tenant_id, space_id, hold).await
        })
    }

    fn setup_links(&self) -> SetupLinks {
        SetupLinks::Offered
    }

    fn server_account_setup_links(&self) -> SetupLinks {
        SetupLinks::Unavailable
    }

    fn make_person(
        &self,
        name: &str,
        org_role: Option<&str>,
    ) -> LocalBoxFuture<'_, Result<PersonHandle>> {
        let username = name.to_owned();
        let role = org_role.map(str::to_owned);
        Box::pin(async move {
            if role.as_deref() == Some("contributor") {
                let (org, owner) = self.org.get().context("owner must create org first")?;
                let cli = self.cli_token(owner, org).await?;
                let added = body(
                    self.client
                        .post(format!(
                            "{}/api/v1/ref/orgs/{}/people",
                            self.process.public, org.slug
                        ))
                        .bearer_auth(text(&cli, "access_token")?)
                        .json(&json!({"username":username,"name":username}))
                        .send()
                        .await?,
                    StatusCode::CREATED,
                )
                .await?;
                self.process
                    .grant_reach(Uuid::parse_str(text(&added["person"], "id")?)?)
                    .await?;
            }
            let (browser, _) = self.session(&username).await?;
            let profile = body(
                self.internal(Method::GET, "/v1/me/profile", &browser)
                    .send()
                    .await?,
                StatusCode::OK,
            )
            .await?;
            let namespaces = body(
                self.internal(Method::GET, "/v1/namespaces", &browser)
                    .send()
                    .await?,
                StatusCode::OK,
            )
            .await?;
            let personal = namespaces["items"]
                .as_array()
                .context("namespaces")?
                .iter()
                .find(|item| item["slug"] == profile["username"])
                .context("personal")?;
            let person = PersonHandle::builder()
                .account_id(text(&profile, "id")?)
                .username(text(&profile, "username")?)
                .personal(namespace(personal)?)
                .browser(browser)
                .build();
            if role.as_deref() == Some("owner") {
                let org = self.create_org(&person).await?;
                self.org
                    .set((org, person.clone()))
                    .map_err(|_| anyhow::anyhow!("org already initialized"))?;
            }
            Ok(person)
        })
    }

    fn org(&self, _person: &PersonHandle) -> LocalBoxFuture<'_, Result<OrgHandle>> {
        Box::pin(async { Ok(self.org.get().context("missing org")?.0.clone()) })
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
                AuthKind::AgentSignIn => self.agent_token(person, namespace).await?,
            };
            Ok(TokenHandle::builder()
                .kind(kind)
                .bearer(text(&tokens, "access_token")?)
                .refresh(tokens["refresh_token"].as_str().map(str::to_owned))
                .build())
        })
    }

    fn finish(self: Box<Self>) -> LocalBoxFuture<'static, Result<()>> {
        Box::pin(async move {
            self.process.finish().await?;
            self.guard.finish().await
        })
    }
}

impl ReferenceHost {
    fn internal(&self, method: Method, path: &str, token: &TokenHandle) -> RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.process.internal))
            .header("Lorebay-Client-Address", "127.0.0.1")
            .bearer_auth(&token.bearer)
    }

    async fn session(&self, username: &str) -> Result<(TokenHandle, Value)> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let browser = signed_browser(
            &self.key,
            &self.issuer.url,
            username,
            (Uuid::now_v7(), Uuid::now_v7()),
            now,
        )?;
        let response = body(
            self.internal(Method::POST, "/v1/me/sessions", &browser)
                .header("Lorebay-Device", DEVICE)
                .json(&json!({"method":"hosted"}))
                .send()
                .await?,
            StatusCode::CREATED,
        )
        .await?;
        Ok((browser, response))
    }

    async fn create_org(&self, person: &PersonHandle) -> Result<OrgHandle> {
        let cli = self.cli_token(person, &person.personal).await?;
        let created = body(self.client.post(format!("{}/api/v1/ref/orgs",self.process.public))
            .bearer_auth(text(&cli,"access_token")?).json(&json!({"name":"Reference org","slug":format!("org-{}",Uuid::now_v7().simple())}))
            .send().await?,StatusCode::CREATED).await?;
        namespace(&created["tenant"])
    }
}

fn signed_browser(
    key: &TestSigningKey,
    issuer: &str,
    username: &str,
    (subject, sid): (Uuid, Uuid),
    auth_time: u64,
) -> Result<TokenHandle> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let token = key.sign(&json!({"iss":issuer,"aud":"identity-conformance",
        "sub":subject,"email":format!("{username}@lorebay.example.com"),
        "email_verified":true,"name":username,"preferred_username":username,
        "sid":sid,"amr":["pwd"],"auth_time":auth_time,"iat":now,"exp":now+3600}))?;
    Ok(TokenHandle::builder()
        .kind(AuthKind::BrowserSession)
        .bearer(token.expose().clone())
        .build())
}

pub async fn body(response: Response, expected: StatusCode) -> Result<Value> {
    let status = response.status();
    let body = response.json().await?;
    ensure!(
        status == expected,
        "expected {expected}, got {status}: {body}"
    );
    Ok(body)
}

pub fn namespace(value: &Value) -> Result<OrgHandle> {
    Ok(OrgHandle::builder()
        .id(text(value, "id")?)
        .slug(text(value, "slug")?)
        .build())
}
