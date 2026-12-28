use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AppDocumentSettings, AuthState, ClientDocumentFetchError, ClientDocumentSource,
    default_client_document_source, state as auth_state,
};
use serde_json::{Value, json};
use tokio::sync::{Notify, RwLock};
use url::{Url, form_urlencoded};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, PKCE_CHALLENGE, PKCE_VERIFIER, TestDatabase, auth_request, create_browser_session,
    response_json, token, with_database,
};

const APP: &str = "https://desktop.ledger.example/oauth/client.json";
const CALLBACK: &str = "https://desktop.ledger.example/oauth/callback";
const STALE: Duration = Duration::from_secs(5 * 60 + 1);
const OTHERS: [&str; 10] = [
    "bea", "cal", "dee", "eli", "fay", "gus", "hal", "ida", "jon", "kit",
];

/// Serves the documents a test publishes and counts the reads.
#[derive(Default)]
struct Documents {
    pages: Mutex<HashMap<String, Result<Value, ClientDocumentFetchError>>>,
    reads: AtomicUsize,
    entered: Notify,
    gate: RwLock<()>,
}

struct Apps {
    harness: AuthHarness,
    state: AuthState,
    documents: Arc<Documents>,
    session: String,
    elapsed: Duration,
}

impl Documents {
    fn publish(&self, url: &str, document: Value) {
        self.set(url, Ok(document));
    }

    fn set(&self, url: &str, page: Result<Value, ClientDocumentFetchError>) {
        self.pages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(url.to_owned(), page);
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl ClientDocumentSource for Documents {
    fn fetch<'a>(
        &'a self,
        url: &'a Url,
    ) -> BoxFuture<'a, Result<Vec<u8>, ClientDocumentFetchError>> {
        async move {
            self.reads.fetch_add(1, Ordering::SeqCst);
            // The answer is what the app served when the read arrived, however late it lands.
            let page = self
                .pages
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(url.as_str())
                .cloned()
                .unwrap_or(Err(ClientDocumentFetchError::Response));
            self.entered.notify_one();
            let _open = self.gate.read().await;
            page.map(|document| document.to_string().into_bytes())
        }
        .boxed()
    }
}

impl Apps {
    async fn new(db: &TestDatabase) -> Result<Self> {
        Self::on(AuthHarness::new(db).await?).await
    }

    async fn on(harness: AuthHarness) -> Result<Self> {
        let seed = Uuid::now_v7();
        harness.create_org(seed, "seed").await?;
        let people = [&["alice"], OTHERS.as_slice()].concat();
        let (_, mut parts) = harness.apply_org(seed, "seed", &people).await?;
        let documents = Arc::new(Documents::default());
        parts.insert(documents.clone() as Arc<dyn ClientDocumentSource>);
        let state = auth_state(&parts)?;
        let mut apps = Self {
            harness,
            state,
            documents,
            session: String::new(),
            elapsed: Duration::ZERO,
        };
        apps.advance(Duration::ZERO).await?;
        Ok(apps)
    }

    /// Moves the clock on and signs alice in again, since a session can end meanwhile.
    async fn advance(&mut self, by: Duration) -> Result<()> {
        self.elapsed += by;
        self.harness.clock.set(SystemTime::now() + self.elapsed);
        self.sign_in("alice").await
    }

    async fn sign_in(&mut self, name: &str) -> Result<()> {
        let session = create_browser_session(&self.state, name).await?;
        self.session = token(&session)?.to_owned();
        Ok(())
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Value,
        expected: StatusCode,
    ) -> Result<Value> {
        let response = auth_request(&self.state, method, path, body, Some(&self.session)).await?;
        response_json(response, expected).await
    }

    async fn consent(&self, client: &str, redirect: &str, expected: StatusCode) -> Result<Value> {
        let mut query = form_urlencoded::Serializer::new(String::new());
        for (key, value) in request(&self.state, client, redirect)?
            .as_object()
            .context("request")?
        {
            query.append_pair(key, value.as_str().context("parameter")?);
        }
        let path = format!("/me/sign-in-requests/authorize?{}", query.finish());
        self.call(Method::GET, &path, Value::Null, expected).await
    }

    async fn decide(&self, client: &str, redirect: &str, expected: StatusCode) -> Result<Value> {
        let body = json!({
            "request": request(&self.state, client, redirect)?, "decision": "connect", "posts": false,
        });
        self.call(Method::POST, "/namespaces/seed/sign-ins", body, expected)
            .await
    }

    async fn code(&self, client: &str, redirect: &str) -> Result<String> {
        let answer = self.decide(client, redirect, StatusCode::CREATED).await?;
        let redirect = Url::parse(answer["redirect"].as_str().context("redirect")?)?;
        let code = redirect.query_pairs().find(|(key, _)| key == "code");
        Ok(code.context("code")?.1.into_owned())
    }

    async fn grant(&self, form: Value, expected: StatusCode) -> Result<Value> {
        let response = auth_request(&self.state, Method::POST, "/oauth/token", form, None).await?;
        response_json(response, expected).await
    }

    async fn exchange(
        &self,
        client: &str,
        redirect: &str,
        code: &str,
        expected: StatusCode,
    ) -> Result<Value> {
        self.grant(code_grant(client, redirect, code), expected)
            .await
    }

    async fn refresh(&self, client: &str, tokens: &Value, expected: StatusCode) -> Result<Value> {
        let form = json!({
            "grant_type": "refresh_token", "client_id": client,
            "refresh_token": tokens["refresh_token"],
        });
        self.grant(form, expected).await
    }
}

fn document(url: &str, name: &str, redirect: &str) -> Value {
    json!({"client_id": url, "client_name": name, "redirect_uris": [redirect]})
}

fn request(state: &AuthState, client: &str, redirect: &str) -> Result<Value> {
    let seed_id = state.org_tenant.get().context("missing seed tenant")?;
    Ok(json!({
        "client_id": client, "redirect_uri": redirect, "response_type": "code",
        "code_challenge": PKCE_CHALLENGE, "code_challenge_method": "S256",
        "resource": format!("http://127.0.0.1:8080/mcp/seed/{seed_id}"),
    }))
}

fn code_grant(client: &str, redirect: &str, code: &str) -> Value {
    json!({
        "grant_type": "authorization_code", "client_id": client, "code": code,
        "redirect_uri": redirect, "code_verifier": PKCE_VERIFIER,
    })
}

#[tokio::test]
async fn sign_in_connects_and_disconnects_app_that_identifies_by_document() -> Result<()> {
    with_database(async |db| {
        let apps = Apps::new(db).await?;
        apps.documents
            .publish(APP, document(APP, "Ledger Desktop", CALLBACK));

        let details = apps.consent(APP, CALLBACK, StatusCode::OK).await?;
        assert_eq!(details["tool"]["name"], "Ledger Desktop");
        assert_eq!(details["tool"]["document_host"], "desktop.ledger.example");

        let code = apps.code(APP, CALLBACK).await?;
        let mut asserted = code_grant(APP, CALLBACK, &code);
        asserted["client_assertion"] = json!("signed");
        let refused = apps.grant(asserted, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "invalid_client");

        let tokens = apps.exchange(APP, CALLBACK, &code, StatusCode::OK).await?;
        let list = "/namespaces/seed/sign-ins";
        let listed = apps
            .call(Method::GET, list, Value::Null, StatusCode::OK)
            .await?;
        assert_eq!(listed["items"][0]["client_id"], APP);
        let tokens = apps.refresh(APP, &tokens, StatusCode::OK).await?;
        let id = listed["items"][0]["id"].as_str().context("sign-in")?;
        let disconnect = format!("{list}/{id}/disconnect");
        let confirmed = json!({"confirm": true});
        apps.call(Method::POST, &disconnect, confirmed, StatusCode::OK)
            .await?;
        let ended = apps.refresh(APP, &tokens, StatusCode::BAD_REQUEST).await?;
        assert_eq!(ended["error"], "invalid_grant");
        assert_eq!(apps.documents.reads(), 1);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn token_refuses_code_when_document_no_longer_lists_its_redirect_address() -> Result<()> {
    with_database(async |db| {
        let mut apps = Apps::new(db).await?;
        let moved = "https://desktop.ledger.example/oauth/moved";
        apps.documents
            .publish(APP, document(APP, "Ledger Desktop", CALLBACK));
        apps.consent(APP, CALLBACK, StatusCode::OK).await?;
        // A code and a document both last five minutes, so the code is issued later.
        apps.advance(Duration::from_secs(4 * 60)).await?;
        let code = apps.code(APP, CALLBACK).await?;
        apps.documents
            .publish(APP, document(APP, "Ledger Desktop", moved));
        apps.advance(Duration::from_secs(61)).await?;
        apps.consent(APP, moved, StatusCode::OK).await?;

        let refused = apps
            .exchange(APP, CALLBACK, &code, StatusCode::BAD_REQUEST)
            .await?;

        assert_eq!(refused["error"], "invalid_grant");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn token_refuses_run_code_when_app_document_was_refused() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.fresh_for = Some("15m".into());
        let config = harness.state.config.clone();
        let store = harness.store.clone();
        harness.configure(config, store, Vec::new()).await?;
        let seed = Uuid::now_v7();
        harness.create_org(seed, "seed").await?;
        let people = [&["alice"], OTHERS.as_slice()].concat();
        let (_, mut parts) = harness.apply_org(seed, "seed", &people).await?;
        let documents = Arc::new(Documents::default());
        parts.insert(documents.clone() as Arc<dyn ClientDocumentSource>);
        let state = auth_state(&parts)?;
        let mut apps = Apps {
            harness,
            state,
            documents,
            session: String::new(),
            elapsed: Duration::ZERO,
        };
        apps.advance(Duration::ZERO).await?;
        apps.documents
            .publish(APP, document(APP, "Claude Code", CALLBACK));
        apps.consent(APP, CALLBACK, StatusCode::OK).await?;
        let code = apps.code(APP, CALLBACK).await?;
        let tool = apps.exchange(APP, CALLBACK, &code, StatusCode::OK).await?;
        let person = super::helpers::cli_sign_in(&apps.state, "alice").await?;
        let owner =
            super::tokens::token_caller(&apps.state, super::helpers::token(&person)?, "seed")
                .await?;
        let library = &apps.state.library;
        lorebay_core::create_space_as_owner(
            library,
            &owner,
            lorebay_core::NewSpace::new("Team".into(), None)?,
        )
        .await?;
        let prompt = lorebay_core::get_space_join_prompt(library, &owner, "team").await?;
        super::named_agents::seed_joined_agent(&apps.state, &prompt, &tool, "Moss").await?;
        let path = "/namespaces/seed/agents/Moss/runs";
        let run = apps
            .call(Method::POST, path, json!({}), StatusCode::CREATED)
            .await?;
        apps.documents
            .set(APP, Err(ClientDocumentFetchError::Response));
        apps.advance(STALE).await?;
        apps.consent(APP, CALLBACK, StatusCode::UNPROCESSABLE_ENTITY)
            .await?;

        let form = json!({
            "grant_type": "urn:lorebay:params:oauth:grant-type:run-code",
            "client_id": APP,
            "code": run["code"],
        });
        let refused = apps.grant(form, StatusCode::BAD_REQUEST).await?;
        assert_eq!(refused["error"], "invalid_grant");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn get_sign_in_request_limits_document_reads_when_account_made_ten() -> Result<()> {
    with_database(async |db| {
        let mut apps = Apps::new(db).await?;
        // Ten others use up one host's reads; what it then refuses alice must cost her nothing.
        for name in OTHERS.iter().chain(&["alice"]) {
            apps.sign_in(name).await?;
            let expected = if *name == "alice" {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            for number in 0..10 {
                let address = format!("https://busy.example/{name}-{number}.json");
                apps.consent(&address, CALLBACK, expected).await?;
            }
        }
        apps.documents
            .publish(APP, document(APP, "Ledger Desktop", CALLBACK));
        apps.consent(APP, CALLBACK, StatusCode::OK).await?;
        for number in 1..10 {
            let missing = format!("https://app{number}.example/client.json");
            apps.consent(&missing, CALLBACK, StatusCode::UNPROCESSABLE_ENTITY)
                .await?;
        }

        let another = "https://another.example/client.json";
        let limited = apps
            .consent(another, CALLBACK, StatusCode::TOO_MANY_REQUESTS)
            .await?;
        apps.advance(STALE).await?;
        apps.consent(APP, CALLBACK, StatusCode::OK).await?;

        assert_eq!(limited["code"], "sign_in.too_many_app_checks");
        assert!(limited["retry_at"].is_string(), "{limited}");
        assert_eq!(apps.documents.reads(), 110);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn default_client_document_source_connects_to_no_address_on_this_machine() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let source = default_client_document_source(&AppDocumentSettings::default())?;

    for host in ["localhost", "127.0.0.1"] {
        let url = Url::parse(&format!("https://{host}:{port}/client.json"))?;
        assert_eq!(
            source.fetch(&url).await,
            Err(ClientDocumentFetchError::Unreachable)
        );
    }

    let accepted = listener.accept();
    assert!(accepted.is_err_and(|error| error.kind() == ErrorKind::WouldBlock));
    Ok(())
}
