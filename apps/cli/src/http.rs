use std::env;
use std::fs;
use std::future::Future;
use std::time::{Duration, SystemTime};

use httpdate::parse_http_date;
use reqwest::header::{ACCEPT, CONTENT_TYPE, RETRY_AFTER};
use tokio::time::{Instant, sleep, timeout, timeout_at};

use lorebay_types::Secret;
use reqwest::redirect::Policy;
use reqwest::retry;
use reqwest::{Certificate, Client, ClientBuilder, Method, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::{Host, Url, form_urlencoded};
use uuid::Uuid;

use crate::agent_shell::AgentShell;
use crate::cli_env::{
    CliEnv, DEFAULT_DEVICE_NAME_MAX_CHARS, DEFAULT_REQUEST_TIMEOUT, DiscoveryLimits,
    REQUEST_TIMEOUT_BUFFER, ResolvedLimits, lossy_opt,
};
use crate::constants::{
    ACCESS_DENIED, AGENT_HEADER, AUTH_UNAUTHORIZED, CLI_CONNECTION, CLI_CREDENTIALS,
    CLI_DECISION_NOT_RECEIVED, CLI_DECISION_REFUSED, CLI_LOGIN_REQUIRED, CLI_USAGE,
    CLIENT_ID_FIELD, CODE, CONNECTION_EXIT, DETAIL, DEVICE_CODE, DISCOVERY_PATH, ERROR, EXIT_CODE,
    FAILURE_EXIT, GRANT_TYPE, IDEMPOTENCY_IN_PROGRESS, IDEMPOTENCY_KEY, INVALID_GRANT,
    LOGIN_REQUIRED_EXIT, REFRESH_TOKEN, RESOURCE, SESSION_HEADER, SIGN_IN_PATH,
};

use crate::credentials::{
    Bases, CliSignIn, Credential, PrivateWriteIndex, Session, SignIn, Store, now,
};
use crate::error::{Failure, Result};
use crate::fresh;
use crate::links::authority;
use crate::writes::WriteKey;

pub(crate) const CLIENT_ID: &str = "lorebay-cli";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Http {
    pub client: Client,
    env: CliEnv,
    request_timeout: Duration,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Metadata {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub device_authorization_endpoint: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Discovery {
    pub bases: Bases,
    pub surfaces: Vec<String>,
    pub edition: Option<String>,
    pub extensions: Option<Vec<Extension>>,
    #[serde(default)]
    #[builder(default = Vec::new())]
    pub commands: Vec<DiscoveredCommand>,
    #[serde(default, deserialize_with = "lossy_opt")]
    #[builder(default = None)]
    pub limits: Option<DiscoveryLimits>,
}

impl Discovery {
    pub fn resolved_limits(&self) -> ResolvedLimits {
        self.limits
            .as_ref()
            .map_or_else(ResolvedLimits::default, DiscoveryLimits::resolve)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DiscoveredCommand {
    pub group: String,
    pub verb: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Extension {
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Tokens {
    pub access_token: Secret<String>,
    pub refresh_token: Secret<String>,
    pub expires_in: u64,
    pub token_type: String,
    pub namespace: Option<String>,
    pub namespace_id: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SignedOut {
    pub bases: Bases,
    pub device: Option<String>,
    pub current: Option<String>,
    #[builder(default = DEFAULT_DEVICE_NAME_MAX_CHARS)]
    pub device_name_max_chars: usize,
}

impl Http {
    pub fn default_for(env: CliEnv) -> Result<Self> {
        Self::with_timeout(env, DEFAULT_REQUEST_TIMEOUT)
    }

    pub fn for_discovery(env: CliEnv, discovery: &Discovery) -> Result<Self> {
        Self::with_timeout(env, discovery.resolved_limits().request_timeout)
    }

    pub fn for_session(session: &Session) -> Result<Self> {
        Self::for_sign_in(session.store.env, &session.sign_in)
    }

    pub fn for_sign_in(env: CliEnv, sign_in: &SignIn) -> Result<Self> {
        Self::with_timeout(env, sign_in.limits().request_timeout)
    }

    pub fn for_agent(env: CliEnv, agent: &AgentShell) -> Result<Self> {
        Self::with_timeout(env, agent.limits().request_timeout)
    }

    pub fn with_timeout(env: CliEnv, request_timeout: Duration) -> Result<Self> {
        let total = request_timeout.saturating_add(REQUEST_TIMEOUT_BUFFER);
        let client = Self::build_client(Client::builder().timeout(total), env)?;
        Ok(Self::builder()
            .client(client)
            .env(env)
            .request_timeout(request_timeout)
            .build())
    }

    fn build_client(builder: ClientBuilder, env: CliEnv) -> Result<Client> {
        let mut builder = builder
            .redirect(Policy::none())
            .retry(retry::never())
            .connect_timeout(env.connect_timeout);
        if let Some(path) = env::var_os("SSL_CERT_FILE") {
            let pem = fs::read(path)
                .map_err(|_| Failure::local(CLI_CONNECTION, "Could not read SSL_CERT_FILE."))?;
            let certificates = Certificate::from_pem_bundle(&pem).map_err(|_| {
                Failure::local(
                    CLI_CONNECTION,
                    "SSL_CERT_FILE must contain PEM certificate authorities.",
                )
            })?;
            builder = builder.tls_certs_only(certificates);
        }
        builder.build().map_err(Failure::connection)
    }

    pub async fn discover(&self, address: &str) -> Result<Discovery> {
        let url = server_url(address)?
            .join(DISCOVERY_PATH)
            .map_err(|_| invalid_url())?;
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(Failure::connection)?;
        let discovery: Discovery =
            serde_json::from_value(decode(response, &[]).await?).map_err(|_| invalid_response())?;
        let bases = &discovery.bases;
        for base in [&bases.web, &bases.api, &bases.mcp]
            .into_iter()
            .chain(bases.previews.iter())
        {
            let url = Url::parse(base).map_err(|_| invalid_response())?;
            if !allowed(&url) {
                return Err(Failure::local(
                    CLI_CONNECTION,
                    "The server's discovery answer lists an address that isn't HTTPS (or HTTP on this machine) with no user, query or fragment.",
                ));
            }
        }
        Ok(discovery)
    }

    pub async fn metadata(&self, bases: &Bases) -> Result<Metadata> {
        let api = Url::parse(&bases.api).map_err(|_| invalid_response())?;
        if !allowed(&api) {
            return Err(outside_bases());
        }
        let mut url = api.clone();
        url.set_path(&format!(
            "/.well-known/oauth-authorization-server{}",
            api.path().trim_end_matches('/')
        ));
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(Failure::connection)?;
        let metadata: Metadata =
            serde_json::from_value(decode(response, &[]).await?).map_err(|_| invalid_response())?;
        for address in [
            &metadata.issuer,
            &metadata.authorization_endpoint,
            &metadata.token_endpoint,
        ]
        .into_iter()
        .chain(metadata.device_authorization_endpoint.iter())
        {
            on_bases(bases, address)?;
        }
        Ok(metadata)
    }

    pub async fn tokens(&self, url: &str, form: &[(&str, &str)]) -> Result<Tokens> {
        let response = self
            .client
            .post(url)
            .form(form)
            .send()
            .await
            .map_err(Failure::connection)?;
        let secrets: Vec<_> = form
            .iter()
            .filter(|(key, _)| matches!(*key, DEVICE_CODE | REFRESH_TOKEN))
            .map(|(_, value)| *value)
            .collect();
        tokens_from_value(decode(response, &secrets).await?)
    }

    pub async fn authorized(
        &self,
        session: &Session,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        self.authorized_input(session, (method, path), body, None)
            .await
    }

    /// Reads with a sign-in not yet saved, so a refusal neither refreshes nor removes it.
    pub async fn get_unsaved(&self, sign_in: &CliSignIn, path: &str) -> Result<Value> {
        let request = ApiRequest::builder()
            .method(Method::GET)
            .path(path)
            .body(None)
            .write(None)
            .build();
        let response = self
            .call(&CallAuth::person(sign_in), &request, &mut None)
            .await?;
        decode(response, &[]).await
    }

    /// Reads with a run's access token before its agent is known; both secrets are redacted.
    pub async fn get_with_token(
        &self,
        bases: &Bases,
        (access_token, refresh_token): (&str, &str),
        path: &str,
    ) -> Result<Value> {
        let request = ApiRequest::builder()
            .method(Method::GET)
            .path(path)
            .body(None)
            .write(None)
            .build();
        let auth = CallAuth {
            bases,
            access_token,
            refresh_token,
            agent: None,
        };
        let response = self.call(&auth, &request, &mut None).await?;
        decode(response, &[]).await
    }

    pub async fn authorized_without_key(
        &self,
        session: &Session,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        self.execute(
            session,
            ApiRequest::builder()
                .method(method)
                .path(path)
                .body(body)
                .write(None)
                .build(),
        )
        .await
        .map(|(_, body)| body)
    }

    pub async fn authorized_input(
        &self,
        session: &Session,
        target: (Method, &str),
        body: Option<&Value>,
        input_digest: Option<&str>,
    ) -> Result<Value> {
        let answered = self.authorized_status(session, target, body, input_digest);
        answered.await.map(|(_, body)| body)
    }

    /// As `authorized_input`, with the status, which tells a new record from one already there.
    pub async fn authorized_status(
        &self,
        session: &Session,
        (method, path): (Method, &str),
        body: Option<&Value>,
        input_digest: Option<&str>,
    ) -> Result<(StatusCode, Value)> {
        let store = &session.store;
        let sign_in = session.sign_in.clone();
        let write = if method == Method::GET {
            None
        } else {
            Some(WriteKey::begin(store, &sign_in, input_digest).await?)
        };
        let request = ApiRequest::builder()
            .method(method)
            .path(path)
            .body(body)
            .write(write.as_ref())
            .build();
        let result = self.execute(session, request).await;
        if let Some(write) = write {
            write
                .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
                .await?;
        }
        result
    }

    pub async fn authorized_private_write(
        &self,
        session: &Session,
        (method, path): (Method, &str),
        body: Option<&Value>,
        index: PrivateWriteIndex,
    ) -> Result<Value> {
        let store = &session.store;
        let write = WriteKey::begin_private(store, &session.sign_in, index).await?;
        let request = ApiRequest::builder()
            .method(method)
            .path(path)
            .body(body)
            .write(Some(&write))
            .build();
        let result = self.execute(session, request).await;
        write
            .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
            .await?;
        result.map(|(_, body)| body)
    }

    pub async fn authorized_write(
        &self,
        session: &Session,
        (method, path): (Method, &str),
        body: &Value,
        write: &WriteKey,
    ) -> Result<Value> {
        self.authorized_keyed(session, (method, path), Some(body), write)
            .await
    }

    pub async fn authorized_keyed(
        &self,
        session: &Session,
        (method, path): (Method, &str),
        body: Option<&Value>,
        write: &WriteKey,
    ) -> Result<Value> {
        self.execute(
            session,
            ApiRequest::builder()
                .method(method)
                .path(path)
                .body(body)
                .write(Some(write))
                .build(),
        )
        .await
        .map(|(_, body)| body)
    }

    pub async fn authorized_bytes(
        &self,
        session: &Session,
        (method, path): (Method, &str),
        bytes: &[u8],
    ) -> Result<Value> {
        self.execute(
            session,
            ApiRequest::builder()
                .method(method)
                .path(path)
                .body(None)
                .bytes(Some(bytes))
                .write(None)
                .build(),
        )
        .await
        .map(|(_, body)| body)
    }

    pub async fn decision(
        &self,
        session: &Session,
        path: &str,
        body: &Value,
        input_digest: Option<&str>,
    ) -> Result<Value> {
        let write = WriteKey::begin(&session.store, &session.sign_in, input_digest).await?;
        let result = self.keyed_decision(session, path, body, &write).await;
        write
            .finish(
                &session.store,
                result.as_ref().err().map_or(0, Failure::exit_code),
            )
            .await?;
        result
    }

    pub async fn keyed_decision(
        &self,
        session: &Session,
        path: &str,
        body: &Value,
        write: &WriteKey,
    ) -> Result<Value> {
        if session.store.agent.is_some() {
            return self
                .authorized_write(session, (Method::POST, path), body, write)
                .await;
        }
        if !write.reused {
            let result = self
                .execute(
                    session,
                    ApiRequest::builder()
                        .method(Method::POST)
                        .path(path)
                        .body(Some(body))
                        .write(Some(write))
                        .in_progress(InProgress::Return)
                        .build(),
                )
                .await;
            match result {
                Err(error) if error.exit_code() == CONNECTION_EXIT => {}
                result => return result.map(|(_, body)| body),
            }
        }
        self.decision_outcome(session, write).await
    }

    pub async fn decision_outcome(&self, session: &Session, write: &WriteKey) -> Result<Value> {
        let namespace = session
            .sign_in
            .namespace_id()
            .ok_or_else(invalid_response)?;
        let path = format!(
            "/v1/namespaces/{namespace}/write-keys/{}/outcome",
            write.key
        );
        let (_, body) = self
            .execute(
                session,
                ApiRequest::builder()
                    .method(Method::POST)
                    .path(path.as_str())
                    .body(None)
                    .write(None)
                    .in_progress(InProgress::Poll)
                    .build(),
            )
            .await?;
        match body["state"].as_str() {
            Some("accepted") => Ok(body),
            Some("refused") => Err(Failure::local(
                CLI_DECISION_REFUSED,
                "That didn’t go through.",
            )),
            Some("not_received") => Err(Failure::local(
                CLI_DECISION_NOT_RECEIVED,
                "Your decision didn’t arrive. Choose again.",
            )),
            _ => Err(invalid_response()),
        }
    }

    async fn execute(
        &self,
        session: &Session,
        request: ApiRequest<'_>,
    ) -> Result<(StatusCode, Value)> {
        let http = self
            .with_ensured_limits(&session.store, &session.sign_in)
            .await?;
        let mut retry = None;
        let response = http
            .request(
                &session.store,
                session.sign_in.clone(),
                &request,
                &mut retry,
            )
            .await?;
        let status = response.status();
        let body = within_retry(retry.as_ref(), decode(response, &[])).await?;
        Ok((status, body))
    }

    pub async fn content(&self, session: &Session, path: &str) -> Result<Response> {
        self.stream(session, path, None).await
    }

    pub async fn csv(&self, session: &Session, path: &str) -> Result<Response> {
        self.stream(session, path, Some("text/csv")).await
    }

    async fn stream(
        &self,
        session: &Session,
        path: &str,
        accept: Option<&str>,
    ) -> Result<Response> {
        let http = self
            .with_ensured_limits(&session.store, &session.sign_in)
            .await?;
        // Large downloads can outlast the request deadline while still making progress.
        let idle = http.request_timeout.saturating_add(REQUEST_TIMEOUT_BUFFER);
        let client = Self::build_client(Client::builder().read_timeout(idle), http.env)?;
        let request = ApiRequest::builder()
            .method(Method::GET)
            .path(path)
            .client(Some(&client))
            .body(None)
            .write(None)
            .accept(accept)
            .build();
        http.request(&session.store, session.sign_in.clone(), &request, &mut None)
            .await
    }

    async fn with_ensured_limits(&self, store: &Store, sign_in: &SignIn) -> Result<Self> {
        sign_in.ensure_limits(store).await?;
        let request_timeout = sign_in.limits().request_timeout;
        if request_timeout == self.request_timeout {
            return Ok(self.clone());
        }
        Self::with_timeout(self.env, request_timeout)
    }

    async fn request(
        &self,
        store: &Store,
        sign_in: SignIn,
        request: &ApiRequest<'_>,
        retry: &mut Option<WriteRetry>,
    ) -> Result<Response> {
        let refreshed_limits = sign_in.discovery_limits();
        match sign_in.credential {
            Credential::Agent(agent) => {
                self.request_agent(&agent, &sign_in.bases, request, retry)
                    .await
            }
            Credential::Token(token) => {
                let auth = CallAuth {
                    bases: &sign_in.bases,
                    access_token: token.secret.expose(),
                    refresh_token: "",
                    agent: None,
                };
                self.call(&auth, request, retry).await
            }
            Credential::Person(mut person) => {
                if let Some(limits) = refreshed_limits {
                    person.limits = limits;
                }
                self.request_person(store, &mut person, request, retry)
                    .await
            }
        }
    }

    async fn request_agent(
        &self,
        agent: &AgentShell,
        bases: &Bases,
        request: &ApiRequest<'_>,
        retry: &mut Option<WriteRetry>,
    ) -> Result<Response> {
        let token = agent.token().await;
        let headers = AgentHeaders {
            agent: agent.id.to_string(),
            session: agent.session().map(str::to_owned),
        };
        let auth = CallAuth {
            bases,
            access_token: token.expose(),
            refresh_token: "",
            agent: Some(&headers),
        };
        match self.call(&auth, request, retry).await {
            Err(error) if error.body()[CODE] == AUTH_UNAUTHORIZED => {
                let new_token = within_retry(retry.as_ref(), agent.refresh_token()).await?;
                let retry_auth = CallAuth {
                    bases,
                    access_token: new_token.expose(),
                    refresh_token: "",
                    agent: Some(&headers),
                };
                match self.call(&retry_auth, request, retry).await {
                    Err(err) if err.body()[CODE] == AUTH_UNAUTHORIZED => Err(agent.ended()),
                    other => other,
                }
            }
            other => other,
        }
    }

    async fn request_person(
        &self,
        store: &Store,
        sign_in: &mut CliSignIn,
        request: &ApiRequest<'_>,
        retry: &mut Option<WriteRetry>,
    ) -> Result<Response> {
        let result = async {
            let result = self.call_with_refresh(store, sign_in, request, retry).await;
            let Err(mut error) = result else {
                return result;
            };
            let Some(challenge) = fresh::take_challenge(&mut error) else {
                return Err(error);
            };
            *retry = None;
            fresh::confirm(self, store, sign_in, &challenge).await?;
            self.call_with_refresh(store, sign_in, request, retry)
                .await
                .map_err(|mut error| {
                    if fresh::take_challenge(&mut error).is_some()
                        && let Some(suggestion) = error.body()["suggestion"].as_str()
                    {
                        return error.context(suggestion);
                    }
                    error
                })
        }
        .await;
        match result {
            Err(error) if error.is_ended() => {
                let _lock = store.lock().await?;
                Err(store.remove_ended(sign_in, error)?)
            }
            result => result,
        }
    }

    async fn call_with_refresh(
        &self,
        store: &Store,
        sign_in: &mut CliSignIn,
        request: &ApiRequest<'_>,
        retry: &mut Option<WriteRetry>,
    ) -> Result<Response> {
        let mut refreshed = false;
        if sign_in.expires_at <= now() {
            *sign_in = self.refresh_latest(store, sign_in).await?;
            refreshed = true;
        }
        match self.call(&CallAuth::person(sign_in), request, retry).await {
            Err(error) if !refreshed && can_refresh(&error) => {
                *sign_in =
                    within_retry(retry.as_ref(), self.refresh_latest(store, sign_in)).await?;
                self.call(&CallAuth::person(sign_in), request, retry).await
            }
            result => result,
        }
    }

    pub(crate) async fn refresh_latest(
        &self,
        store: &Store,
        snapshot: &CliSignIn,
    ) -> Result<CliSignIn> {
        let _lock = store.lock().await?;
        let latest = store
            .read()?
            .sign_ins
            .into_iter()
            .find(|entry| entry.id == snapshot.id)
            .ok_or_else(Failure::login_required)?;
        if latest.expires_at > now()
            && latest.access_token.expose() != snapshot.access_token.expose()
        {
            return Ok(latest);
        }
        self.refresh(store, latest).await
    }

    pub async fn refresh(&self, store: &Store, mut sign_in: CliSignIn) -> Result<CliSignIn> {
        on_bases(&sign_in.bases, &sign_in.token_endpoint)?;
        let result = self.refresh_grant(&sign_in).await;
        let tokens = match result {
            Ok(tokens) => tokens,
            Err(error) if error.body()[CODE] == ACCESS_DENIED => {
                return Err(error.require_login());
            }
            // Every refresh of a saved sign-in runs inside `request_person`, which removes it.
            Err(error) if error.is_ended() => return Err(error.require_login()),
            Err(error) if error.body()[CODE] == INVALID_GRANT => {
                let web = Url::parse(&sign_in.bases.web).map_err(|_| invalid_response())?;
                let host = web.host_str().ok_or_else(invalid_response)?;
                let address = login_address(&web);
                let refusal = Failure::local(
                    CLI_LOGIN_REQUIRED,
                    format!("Not signed in to {host}. Run lorebay login --server {address}."),
                );
                return Err(store.remove_ended(&sign_in, refusal)?);
            }
            Err(error) => return Err(error),
        };
        sign_in.access_token = tokens.access_token;
        sign_in.refresh_token = tokens.refresh_token;
        sign_in.expires_at = now().saturating_add(tokens.expires_in);
        store.update(&sign_in)?;
        Ok(sign_in)
    }

    async fn refresh_grant(&self, sign_in: &CliSignIn) -> Result<Tokens> {
        self.tokens(
            &sign_in.token_endpoint,
            &[
                (RESOURCE, sign_in.bases.api.as_str()),
                (GRANT_TYPE, REFRESH_TOKEN),
                (CLIENT_ID_FIELD, CLIENT_ID),
                (REFRESH_TOKEN, sign_in.refresh_token.expose().as_str()),
            ],
        )
        .await
    }

    /// Ends a sign-in already dropped from this device; says whether it is ended.
    pub async fn end_dropped(&self, sign_in: CliSignIn, limit: Duration) -> bool {
        match timeout(limit, self.delete_dropped(sign_in)).await {
            Ok(Ok(())) => true,
            // Any other refusal can follow a refresh that proved the sign-in live.
            Ok(Err(error)) => error.is_ended() || error.body()[CODE] == INVALID_GRANT,
            Err(_) => false,
        }
    }

    // No tokens are saved and no retry key is kept: the entry is gone from the file.
    async fn delete_dropped(&self, mut sign_in: CliSignIn) -> Result<()> {
        let request = ApiRequest::builder()
            .method(Method::DELETE)
            .path(SIGN_IN_PATH)
            .body(None)
            .write(None)
            .build();
        if sign_in.expires_at > now() {
            let auth = CallAuth::person(&sign_in);
            match self.call(&auth, &request, &mut None).await {
                Err(error) if can_refresh(&error) => {}
                result => return result.map(drop),
            }
        }
        on_bases(&sign_in.bases, &sign_in.token_endpoint)?;
        sign_in.access_token = self.refresh_grant(&sign_in).await?.access_token;
        let auth = CallAuth::person(&sign_in);
        self.call(&auth, &request, &mut None).await.map(drop)
    }

    async fn call(
        &self,
        auth: &CallAuth<'_>,
        request: &ApiRequest<'_>,
        retry: &mut Option<WriteRetry>,
    ) -> Result<Response> {
        loop {
            let response = within_retry(retry.as_ref(), self.send(auth, request)).await?;
            if response.status().is_success() {
                return Ok(response);
            }
            let status = response.status();
            let delay = retry_after(&response)
                .unwrap_or(DEFAULT_WRITE_RETRY_DELAY)
                .max(DEFAULT_WRITE_RETRY_DELAY);
            let error = match within_retry(
                retry.as_ref(),
                decode(response, &[auth.access_token, auth.refresh_token]),
            )
            .await
            {
                Err(error) => error,
                Ok(_) => return Err(invalid_response()),
            };
            let poll = match request.in_progress {
                InProgress::Poll => true,
                InProgress::Return => false,
                InProgress::Replay => request.write.is_some(),
            };
            if !poll
                || status != StatusCode::SERVICE_UNAVAILABLE
                || error.body()[CODE] != IDEMPOTENCY_IN_PROGRESS
            {
                return Err(error);
            }
            if let Some(retry) = retry {
                retry.problem = error.body();
            } else {
                *retry = Some(
                    WriteRetry::builder()
                        .deadline(Instant::now() + self.env.retry_for)
                        .problem(error.body())
                        .build(),
                );
            }
            within_retry(retry.as_ref(), async {
                sleep(delay).await;
                Ok(())
            })
            .await?;
        }
    }

    async fn send(&self, auth: &CallAuth<'_>, request: &ApiRequest<'_>) -> Result<Response> {
        let url = api_url(auth.bases, request.path)?;
        let mut outgoing = request
            .client
            .unwrap_or(&self.client)
            .request(request.method.clone(), url)
            .bearer_auth(auth.access_token);
        if let Some(agent) = auth.agent {
            outgoing = outgoing.header(AGENT_HEADER, &agent.agent);
            if let Some(session) = &agent.session {
                outgoing = outgoing.header(SESSION_HEADER, session);
            }
        }
        if let Some(accept) = request.accept {
            outgoing = outgoing.header(ACCEPT, accept);
        }
        if let Some(body) = request.body {
            outgoing = outgoing.json(body);
        } else if let Some(bytes) = request.bytes {
            outgoing = outgoing
                .header(CONTENT_TYPE, "application/octet-stream")
                .body(bytes.to_vec());
        }
        if let Some(write) = request.write {
            outgoing = outgoing.header(IDEMPOTENCY_KEY, write.key.to_string());
        }
        outgoing.send().await.map_err(Failure::connection)
    }
}

/// Returns the sign-in that ended and the namespace that became current, if it changed.
pub(crate) async fn logout(store: &Store) -> Result<Option<SignedOut>> {
    let loaded = store.load();
    if loaded
        .as_ref()
        .is_err_and(|error| error.body()[CODE] == CLI_CREDENTIALS)
    {
        let _lock = store.lock().await?;
        store.remove()?;
    }
    let Some(sign_in) = loaded? else {
        return Ok(None);
    };
    let wrapped = SignIn::from(sign_in.clone());
    wrapped.ensure_limits(store).await?;
    let device_name_max_chars = wrapped.limits().device_name_max_chars;
    let result = async {
        let write = WriteKey::begin(store, &wrapped, None).await?;
        let request = ApiRequest::builder()
            .method(Method::DELETE)
            .path(SIGN_IN_PATH)
            .body(None)
            .write(Some(&write))
            .build();
        Http::for_sign_in(store.env, &wrapped)?
            .request(store, wrapped, &request, &mut None)
            .await
    }
    .await;
    let _lock = store.lock().await?;
    let ended_before = result.as_ref().is_err_and(already_ended);
    // A sign-in the server ended leaves the current namespace unselected.
    let moved = if ended_before && store.is_current(&sign_in)? {
        store.remove_sign_in(&sign_in)?;
        None
    } else {
        store.sign_out(&sign_in)?
    };
    match result {
        Err(error) if !ended_before => {
            let kept = "Local credentials removed; the sign-in was not ended on the server.";
            let error = error.context(kept);
            Err(match moved {
                Some(slug) => error.context(&now_current(&slug)),
                None => error,
            })
        }
        _ => Ok(Some(
            SignedOut::builder()
                .bases(sign_in.bases)
                .device(sign_in.device)
                .current(moved)
                .device_name_max_chars(device_name_max_chars)
                .build(),
        )),
    }
}

pub(crate) fn now_current(slug: &str) -> String {
    format!("Commands on this device now act in {slug}.")
}

fn already_ended(error: &Failure) -> bool {
    // A stopped account's refusals ask for a sign-in too, but leave this one live on the server.
    if error.is_stopped() || error.body()[CODE] == ACCESS_DENIED {
        return false;
    }
    error.exit_code() == LOGIN_REQUIRED_EXIT
        || error.is_ended()
        || error.body()[CODE] == INVALID_GRANT
}

pub(crate) fn on_bases(bases: &Bases, address: &str) -> Result<()> {
    let url = Url::parse(address).map_err(|_| invalid_response())?;
    let on_base = [&bases.web, &bases.api, &bases.mcp]
        .into_iter()
        .filter_map(|base| Url::parse(base).ok())
        .filter(allowed)
        .any(|base| base.origin() == url.origin());
    if !on_base
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(outside_bases());
    }
    Ok(())
}

/// Verifies `address` sits under `bases.api` and returns its relative API path without `key`.
pub(crate) fn upload_api_path(bases: &Bases, address: &str) -> Result<String> {
    on_bases(bases, address)?;
    let api = Url::parse(&bases.api).map_err(|_| invalid_response())?;
    let url = Url::parse(address).map_err(|_| invalid_response())?;
    if !allowed(&api) || url.origin() != api.origin() {
        return Err(outside_bases());
    }
    let base_path = api.path().trim_end_matches('/');
    let rest_path = if base_path.is_empty() {
        url.path()
    } else {
        url.path()
            .strip_prefix(base_path)
            .filter(|rest| rest.starts_with('/'))
            .ok_or_else(outside_bases)?
    };
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for (name, value) in url.query_pairs() {
        if name != "key" {
            serializer.append_pair(&name, &value);
        }
    }
    let query = serializer.finish();
    if query.is_empty() {
        Ok(rest_path.to_owned())
    } else {
        Ok(format!("{rest_path}?{query}"))
    }
}

pub(crate) fn sign_in_from_tokens(
    bases: Bases,
    surfaces: Vec<String>,
    token_endpoint: String,
    tokens: Tokens,
) -> Result<CliSignIn> {
    let required = |text: Option<String>| {
        text.filter(|text| !text.is_empty())
            .ok_or_else(invalid_response)
    };
    Ok(CliSignIn::builder()
        .id(Uuid::now_v7())
        .namespace(required(tokens.namespace)?)
        .namespace_id(required(tokens.namespace_id)?)
        .surfaces(surfaces)
        .bases(bases)
        .token_endpoint(token_endpoint)
        .access_token(tokens.access_token)
        .refresh_token(tokens.refresh_token)
        .expires_at(now().saturating_add(tokens.expires_in))
        .build())
}

pub(crate) fn tokens_from_value(value: Value) -> Result<Tokens> {
    let tokens: Tokens = serde_json::from_value(value).map_err(|_| invalid_response())?;
    if tokens.access_token.expose().is_empty()
        || tokens.refresh_token.expose().is_empty()
        || !tokens.token_type.eq_ignore_ascii_case("bearer")
        || tokens.expires_in == 0
    {
        return Err(invalid_response());
    }
    Ok(tokens)
}

/// The text a server record must hold in `field`.
pub(crate) fn required_text<'a>(record: &'a Value, field: &str) -> Result<&'a str> {
    record[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(invalid_response)
}

pub(crate) async fn decode(response: Response, secrets: &[&str]) -> Result<Value> {
    let status = response.status();
    if status == StatusCode::NO_CONTENT {
        return Ok(Value::Null);
    }
    let url = response.url().clone();
    let body = response.json::<Value>().await.map_err(|error| {
        if error.is_timeout() || error.is_body() {
            Failure::connection(error.with_url(url))
        } else {
            invalid_response()
        }
    })?;
    decode_body(status, body, secrets)
}

pub(crate) fn decode_body(status: StatusCode, body: Value, secrets: &[&str]) -> Result<Value> {
    if status.is_success() {
        return Ok(body);
    }
    let mut body = if let Some(code) = body[ERROR].as_str() {
        json!({(CODE): body[CODE].as_str().unwrap_or(code), (EXIT_CODE): FAILURE_EXIT, (DETAIL): body["error_description"].as_str().unwrap_or("OAuth request failed.")})
    } else {
        body
    };
    if !body.is_object() || !body[CODE].is_string() {
        return Err(invalid_response());
    }
    redact(&mut body, secrets);
    Err(Failure::server(body))
}

pub(crate) fn retry_after(response: &Response) -> Option<Duration> {
    response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    parse_http_date(value)
                        .ok()?
                        .duration_since(SystemTime::now())
                        .ok()
                })
        })
}

pub(crate) fn poll_interval(body: &Value, default: Duration) -> Duration {
    body.get("interval")
        .and_then(Value::as_u64)
        .map_or(default, |seconds| Duration::from_secs(seconds.max(1)))
}

const DEFAULT_WRITE_RETRY_DELAY: Duration = Duration::from_secs(1);

struct AgentHeaders {
    agent: String,
    session: Option<String>,
}

struct CallAuth<'a> {
    bases: &'a Bases,
    access_token: &'a str,
    refresh_token: &'a str,
    agent: Option<&'a AgentHeaders>,
}

impl<'a> CallAuth<'a> {
    fn person(sign_in: &'a CliSignIn) -> Self {
        Self {
            bases: &sign_in.bases,
            access_token: sign_in.access_token.expose(),
            refresh_token: sign_in.refresh_token.expose(),
            agent: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum InProgress {
    Poll,
    Replay,
    Return,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ApiRequest<'a> {
    #[builder(default = None)]
    accept: Option<&'a str>,
    #[builder(default = None)]
    client: Option<&'a Client>,
    method: Method,
    path: &'a str,
    body: Option<&'a Value>,
    #[builder(default = None)]
    bytes: Option<&'a [u8]>,
    write: Option<&'a WriteKey>,
    #[builder(default = InProgress::Replay)]
    in_progress: InProgress,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WriteRetry {
    deadline: Instant,
    problem: Value,
}

async fn within_retry<T>(
    retry: Option<&WriteRetry>,
    operation: impl Future<Output = Result<T>>,
) -> Result<T> {
    match retry {
        Some(retry) => timeout_at(retry.deadline, operation)
            .await
            .unwrap_or_else(|_| Err(Failure::server(retry.problem.clone()))),
        None => operation.await,
    }
}

pub(crate) fn can_refresh(error: &Failure) -> bool {
    error.body()["status"] == StatusCode::UNAUTHORIZED.as_u16()
        && !error.is_ended()
        && !error.is_stopped()
}

pub(crate) fn redact(value: &mut Value, secrets: &[&str]) {
    match value {
        Value::String(text) => {
            for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
                *text = text.replace(secret, "<redacted>");
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|value| redact(value, secrets)),
        Value::Object(values) => values.values_mut().for_each(|value| redact(value, secrets)),
        _ => {}
    }
}

/// The `--server` value that names the server at `url` in a printed login step.
pub(crate) fn login_address(url: &Url) -> String {
    let address = authority(url);
    // `login` reads a bare address as HTTPS, and accepts HTTP only on this machine.
    if url.scheme() == "http" && loopback(url) {
        format!("http://{address}")
    } else {
        address
    }
}

fn outside_bases() -> Failure {
    Failure::local(
        CLI_CONNECTION,
        "The server returned an endpoint outside its bases.",
    )
}

fn loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    }
}

pub(crate) fn allowed(url: &Url) -> bool {
    url.host().is_some()
        && (url.scheme() == "https" || url.scheme() == "http" && loopback(url))
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

pub(crate) fn api_url(bases: &Bases, path: &str) -> Result<Url> {
    let api = Url::parse(&bases.api).map_err(|_| invalid_response())?;
    let url = Url::parse(&format!("{}{path}", bases.api.trim_end_matches('/')))
        .map_err(|_| invalid_response())?;
    if !allowed(&api) || url.origin() != api.origin() {
        return Err(outside_bases());
    }
    Ok(url)
}

/// The address `text` writes, path included; a bare host is read as HTTPS.
pub(crate) fn written_url(text: &str) -> Result<Url> {
    let text = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    let url = Url::parse(&text).map_err(|_| invalid_url())?;
    if !allowed(&url) {
        return Err(invalid_url());
    }
    Ok(url)
}

fn server_url(text: &str) -> Result<Url> {
    let mut url = written_url(text)?;
    url.set_path("/");
    Ok(url)
}

pub(crate) fn invalid_response() -> Failure {
    Failure::local(CLI_CONNECTION, "The server returned an invalid response.")
}

fn invalid_url() -> Failure {
    Failure::local(
        CLI_USAGE,
        "Name the server by its host, such as lorebay.example.com, or one of its addresses: HTTPS, or HTTP on localhost, 127.0.0.0/8 or ::1, with no credentials, query or fragment.",
    )
}
