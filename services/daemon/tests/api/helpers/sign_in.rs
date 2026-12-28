use sea_orm::ExprTrait;
use std::net::{IpAddr, Ipv4Addr};

use anyhow::{Result, ensure};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_types::sha256_hex;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query, SimpleExpr};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::accounts::device_sign_in::{codes, decide, exchange};

use super::{
    NAMESPACE, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, agents_path, api, invoke_at,
    oauth,
};

pub const DEVICE_A: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

pub const REDIRECT_URI: &str = "http://127.0.0.1:46137/callback";
pub const PKCE_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AuthorizedAgent {
    pub client_id: String,
    pub tokens: Value,
}

pub fn password_session(login: &str, password: &str) -> Value {
    json!({"method": "password", "login": login, "password": password})
}

pub async fn create_password_session_ok(server: &Server, device: &str) -> Value {
    create_password_session_for(server, TEST_USERNAME, device).await
}

pub async fn create_password_session_for(server: &Server, username: &str, device: &str) -> Value {
    let response = server
        .create_session(
            "127.0.0.1",
            Some(device),
            None,
            password_session(username, TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

pub fn decode_claims(token: &str) -> Value {
    let payload = token.split('.').nth(1).unwrap();
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap()
}

impl Server {
    pub fn internal(&self, method: Method, path: &str, address: &str) -> RequestBuilder {
        self.client
            .request(
                method,
                format!("http://{}{path}", self.internal_listen_address),
            )
            .header("Lorebay-Client-Address", address)
    }

    pub fn public_from(&self, method: Method, path: &str, source: IpAddr) -> RequestBuilder {
        reqwest::Client::builder()
            .no_proxy()
            .local_address(source)
            .build()
            .unwrap()
            .request(
                method,
                format!("http://{}{path}", self.listener_addresses[0]),
            )
    }

    /// Posts from `username`'s signed-in browser, the one place an Approval counts from.
    pub async fn browser_post(&self, username: &str, path: &str, body: &Value) -> Response {
        let session = create_password_session_for(self, username, DEVICE_A).await;
        self.internal(Method::POST, path, "127.0.0.1")
            .bearer_auth(session["access_token"].as_str().unwrap())
            .json(body)
            .send()
            .await
            .unwrap()
    }

    pub async fn create_session(
        &self,
        address: &str,
        device: Option<&str>,
        agent: Option<&str>,
        body: Value,
    ) -> Response {
        let mut request = self.internal(Method::POST, "/v1/me/sessions", address);
        if let Some(device) = device {
            request = request.header("Lorebay-Device", device);
        }
        if let Some(agent) = agent {
            request = request.header("Lorebay-Client-Agent", agent);
        }
        request.json(&body).send().await.unwrap()
    }

    pub async fn create_hosted_session(&self, bearer: &str) -> Result<Response> {
        let request = self
            .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
            .header("Lorebay-Device", DEVICE_A)
            .bearer_auth(bearer)
            .json(&json!({"method":"hosted"}));
        Ok(request.send().await?)
    }

    pub async fn hosted_profile(&self, bearer: &str) -> Result<Value> {
        let created = self.create_hosted_session(bearer).await?;
        let status = created.status();
        ensure!(
            status == StatusCode::CREATED,
            "hosted session: {status} {}",
            created.text().await?
        );
        let profile = self.internal(Method::GET, "/v1/me/profile", "127.0.0.1");
        let profile = profile.bearer_auth(bearer).send().await?;
        Ok(profile.error_for_status()?.json().await?)
    }

    pub async fn tokens(&self) -> Value {
        login(self, TEST_USERNAME).await
    }

    pub async fn refresh(&self, token: &str) -> Response {
        self.internal(Method::POST, "/v1/me/sessions/refresh", "127.0.0.1")
            .json(&json!({"refresh_token": token}))
            .send()
            .await
            .unwrap()
    }

    pub async fn log_out(&self, token: Option<&str>) -> Response {
        self.json(Method::DELETE, &api("/sign-in"), Value::Null, token)
            .await
    }

    pub async fn expire_person_sign_ins(&self) {
        let database = self.open_database().await;
        let statement = Query::update()
            .table(Alias::new("person_sign_in"))
            .value(
                Alias::new("expires_at"),
                Expr::value(DateTime::UNIX_EPOCH.fixed_offset()),
            )
            .to_owned();
        database.execute(&statement).await.unwrap();
        database.close().await.unwrap();
    }

    pub async fn assert_token_issuer(&self, tokens: &Value) {
        let claims = decode_claims(tokens["access_token"].as_str().unwrap());
        assert_eq!(claims["iss"], self.api_issuer);
        let expected_aud = if claims["kind"] == "agent_sign_in" {
            json!([self.mcp_resource, self.api_issuer])
        } else {
            json!([self.api_issuer])
        };
        assert_eq!(claims["aud"], expected_aud);
        let tenant = claims["tenant_id"].as_str().unwrap();
        assert_eq!(
            Uuid::parse_str(tenant).unwrap().hyphenated().to_string(),
            tenant
        );
        let metadata = self
            .get("/.well-known/oauth-authorization-server/api")
            .await;
        assert_eq!(metadata.status(), StatusCode::OK);
        let metadata = metadata.json::<Value>().await.unwrap();
        assert_eq!(claims["iss"], metadata["issuer"]);
    }

    pub async fn register_client_with(&self, body: Value) -> String {
        let response = self
            .json(Method::POST, &oauth("/register"), body, None)
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        response.json::<Value>().await.unwrap()["client_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub async fn register_client(&self, name: &str) -> String {
        self.register_client_with(json!({
            "client_name": name,
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await
    }

    pub async fn approve_code(&self, client_id: &str) -> String {
        let session = create_password_session_ok(self, DEVICE_A).await;
        self.approve_code_for(client_id, session["access_token"].as_str().unwrap(), None)
            .await
    }

    pub async fn approve_code_with(
        &self,
        client_id: &str,
        person_token: &str,
        redirect_uri: &str,
        posts: Option<bool>,
    ) -> String {
        let id = self.namespace_id(Some(person_token), NAMESPACE).await;
        let team = format!("{}/{NAMESPACE}/{id}", self.mcp_resource);
        let input = json!({"client_id": client_id, "redirect_uri": redirect_uri,
            "response_type": "code", "code_challenge": PKCE_CHALLENGE,
            "code_challenge_method": "S256", "resource": team});
        self.approve_code_request(&input, person_token, NAMESPACE, posts)
            .await
    }

    pub async fn approve_code_for(
        &self,
        client_id: &str,
        person_token: &str,
        resource: Option<&str>,
    ) -> String {
        let team = match resource {
            Some(resource) => resource.to_owned(),
            None => {
                let id = self.namespace_id(Some(person_token), NAMESPACE).await;
                format!("{}/{NAMESPACE}/{id}", self.mcp_resource)
            }
        };
        let namespace = team.rsplit('/').nth(1).unwrap_or(NAMESPACE);
        let input = json!({"client_id": client_id, "redirect_uri": REDIRECT_URI,
            "response_type": "code", "code_challenge": PKCE_CHALLENGE,
            "code_challenge_method": "S256", "resource": team});
        self.approve_code_request(&input, person_token, namespace, Some(false))
            .await
    }

    async fn approve_code_request(
        &self,
        input: &Value,
        person_token: &str,
        namespace: &str,
        posts: Option<bool>,
    ) -> String {
        let session_token = browser_token(self, person_token).await;
        let mut query = form_urlencoded::Serializer::new(String::new());
        for (key, value) in input.as_object().unwrap() {
            query.append_pair(key, value.as_str().unwrap());
        }
        let details = self
            .internal(
                Method::GET,
                &format!("/v1/me/sign-in-requests/authorize?{}", query.finish()),
                "127.0.0.1",
            )
            .bearer_auth(&session_token)
            .send()
            .await
            .unwrap();
        assert_eq!(details.status(), StatusCode::OK);
        let details: Value = details.json().await.unwrap();
        assert_eq!(details["tenant"]["slug"], namespace);
        let mut body = json!({"request": input, "decision": "connect"});
        if let Some(posts) = posts {
            body["posts"] = json!(posts);
        }
        let response = self
            .internal(
                Method::POST,
                &format!("/v1/namespaces/{namespace}/sign-ins"),
                "127.0.0.1",
            )
            .bearer_auth(&session_token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let body = response.json::<Value>().await.unwrap();
        let redirect = Url::parse(body["redirect"].as_str().unwrap()).unwrap();
        redirect
            .query_pairs()
            .find(|(key, _)| key == "code")
            .unwrap()
            .1
            .into_owned()
    }

    pub async fn exchange_code(&self, client_id: &str, code: &str) -> Response {
        self.exchange_code_at(client_id, code, REDIRECT_URI).await
    }

    pub async fn exchange_code_at(
        &self,
        client_id: &str,
        code: &str,
        redirect_uri: &str,
    ) -> Response {
        self.token_request(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", PKCE_VERIFIER),
        ])
        .await
    }

    pub async fn token_request(&self, parameters: &[(&str, &str)]) -> Response {
        self.client
            .post(format!("http://{}{}", self.address, oauth("/token")))
            .form(parameters)
            .send()
            .await
            .unwrap()
    }

    pub async fn refresh_oauth(&self, client_id: &str, token: &str) -> Response {
        self.token_request(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", token),
        ])
        .await
    }

    pub async fn authorize_agent(&self, name: &str) -> AuthorizedAgent {
        let client_id = self.register_client(name).await;
        let tokens = self.tokens().await;
        authorize_for_client(self, &client_id, &tokens).await
    }

    pub async fn agent_names(&self, tokens: &Value) -> Vec<String> {
        let response = self
            .json(
                Method::GET,
                &agents_path(),
                Value::Null,
                tokens["access_token"].as_str(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        response.json::<Value>().await.unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|agent| agent["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub async fn expire_oauth_credential(&self, table: &str, column: &str) {
        let database = self.open_database().await;
        let statement = Query::update()
            .table(Alias::new(table))
            .value(
                Alias::new(column),
                Expr::value(DateTime::UNIX_EPOCH.fixed_offset()),
            )
            .to_owned();
        database.execute(&statement).await.unwrap();
        database.close().await.unwrap();
    }

    /// Ends every stored lifetime that runs out by `deadline`, as though that time had come.
    pub async fn lapse_through(&self, table: &str, column: &str, deadline: DateTime<FixedOffset>) {
        let database = self.open_database().await;
        let statement = Query::update()
            .table(Alias::new(table))
            .value(
                Alias::new(column),
                Expr::value(DateTime::UNIX_EPOCH.fixed_offset()),
            )
            .and_where(Expr::col(Alias::new(column)).lte(deadline))
            .to_owned();
        database.execute(&statement).await.unwrap();
        database.close().await.unwrap();
    }

    pub async fn set_timestamp_by_hash(
        &self,
        (table, hash_column, time_column): (&str, &str, &str),
        raw_value: &str,
        timestamp: DateTime<FixedOffset>,
    ) {
        self.set_timestamp(
            (table, hash_column, time_column),
            Expr::value(sha256_hex(raw_value)),
            timestamp,
        )
        .await;
    }

    pub async fn set_timestamp_by_id(
        &self,
        (table, time_column): (&str, &str),
        id: Uuid,
        timestamp: DateTime<FixedOffset>,
    ) {
        self.set_timestamp((table, "id", time_column), Expr::value(id), timestamp)
            .await;
    }

    pub async fn age_rotated_at(&self, prior_refresh: &str) {
        self.set_timestamp_by_hash(
            ("refresh_token_history", "token_hash", "rotated_at"),
            prior_refresh,
            (Utc::now() - TimeDelta::seconds(15)).fixed_offset(),
        )
        .await;
    }

    async fn set_timestamp(
        &self,
        (table, key_column, time_column): (&str, &str, &str),
        key_value: SimpleExpr,
        timestamp: DateTime<FixedOffset>,
    ) {
        let database = self.open_database().await;
        let statement = Query::update()
            .table(Alias::new(table))
            .value(Alias::new(time_column), Expr::value(timestamp))
            .and_where(Expr::col(Alias::new(key_column)).eq(key_value))
            .to_owned();
        let result = database.execute(&statement).await.unwrap();
        assert_eq!(result.rows_affected(), 1);
        database.close().await.unwrap();
    }
}

pub async fn login(server: &Server, username: &str) -> Value {
    let session = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session(username, TEST_PASSWORD),
        )
        .await;
    assert_eq!(session.status(), StatusCode::CREATED);
    let session: Value = session.json().await.unwrap();
    let codes = codes(server).await;
    let namespaces = server
        .internal(Method::GET, "/v1/namespaces", "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(namespaces.status(), StatusCode::OK);
    let namespaces = namespaces.json::<Value>().await.unwrap();
    let items = namespaces["items"].as_array().unwrap();
    let namespace = items
        .iter()
        .find(|namespace| namespace["kind"] == "org")
        .unwrap_or(&items[0]);
    let decision = decide(
        server,
        &codes,
        &session,
        "confirm",
        Some(namespace["slug"].as_str().unwrap()),
    )
    .await;
    assert_eq!(decision.status(), StatusCode::OK);
    let tokens = exchange(server, "lorebay-cli", &codes).await;
    assert_eq!(tokens.status(), StatusCode::OK);
    tokens.json().await.unwrap()
}

pub async fn authorize_for_client(
    server: &Server,
    client: &str,
    person: &Value,
) -> AuthorizedAgent {
    authorize_for_client_with(server, client, person, REDIRECT_URI, Some(false)).await
}

pub async fn exchange_client_with(
    server: &Server,
    client: &str,
    person: &Value,
    redirect_uri: &str,
    posts: Option<bool>,
) -> Value {
    let code = server
        .approve_code_with(
            client,
            person["access_token"].as_str().unwrap(),
            redirect_uri,
            posts,
        )
        .await;
    let response = server.exchange_code_at(client, &code, redirect_uri).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()
}

pub async fn authorize_for_client_with(
    server: &Server,
    client: &str,
    person: &Value,
    redirect_uri: &str,
    posts: Option<bool>,
) -> AuthorizedAgent {
    let tokens = exchange_client_with(server, client, person, redirect_uri, posts).await;
    join_authorized_agent(server, person, &tokens).await;
    AuthorizedAgent::builder()
        .client_id(client)
        .tokens(tokens)
        .build()
}

pub async fn named_agent_id(server: &Server, tokens: &Value) -> String {
    let start = super::list_page(
        server,
        tokens,
        &super::namespace_path("/session-start"),
        &[],
    )
    .await;
    start["agent"]["id"].as_str().unwrap().to_owned()
}

pub async fn join_authorized_agent(server: &Server, person: &Value, tokens: &Value) {
    let bearer = tokens["access_token"].as_str();
    let start = server
        .json(
            Method::GET,
            &super::namespace_path("/session-start"),
            Value::Null,
            bearer,
        )
        .await;
    assert_eq!(start.status(), StatusCode::OK);
    let start: Value = start.json().await.unwrap();
    let connection = start["connection"].as_str().unwrap();
    let facts = server
        .json(
            Method::GET,
            &super::namespace_path(&format!("/sign-ins/{connection}")),
            Value::Null,
            person["access_token"].as_str(),
        )
        .await;
    assert_eq!(facts.status(), StatusCode::OK);
    let facts: Value = facts.json().await.unwrap();
    let name = facts["tool"]["name"].as_str().unwrap();
    let spaces = super::list_page(
        server,
        person,
        &super::namespace_path("/spaces"),
        &[("limit", "100")],
    )
    .await;
    let mut spaces = spaces["items"].as_array().unwrap().clone();
    spaces.retain(|space| space["role"].is_string());
    if spaces.is_empty() {
        let owner = decode_claims(person["access_token"].as_str().unwrap())["sub"]
            .as_str()
            .unwrap()
            .to_owned();
        let response = server
            .json(
                Method::POST,
                &super::namespace_path("/spaces"),
                json!({"name":format!("Agent setup {owner}")}),
                person["access_token"].as_str(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        spaces.push(response.json().await.unwrap());
    }
    for space in spaces {
        join_agent_in_space(server, person, tokens, space["id"].as_str().unwrap(), name).await;
    }
}

pub async fn join_agent_in_space(
    server: &Server,
    person: &Value,
    tokens: &Value,
    space: &str,
    name: &str,
) {
    join_agent_in_namespace(server, person, tokens, (NAMESPACE, space), name).await;
}

pub async fn join_agent_in_namespace(
    server: &Server,
    person: &Value,
    tokens: &Value,
    target: (&str, &str),
    name: &str,
) {
    let (namespace, space) = target;
    let response = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{namespace}/spaces/{space}/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(person["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let prompt: Value = response.json().await.unwrap();
    let path = format!("/api/v1/namespaces/{namespace}/spaces/{space}/join");
    let body = json!({"name":name,"code":prompt["join_code"]});
    let joined = server
        .json(Method::POST, &path, body, tokens["access_token"].as_str())
        .await;
    if joined.status() == StatusCode::ACCEPTED {
        let waiting: Value = joined.json().await.unwrap();
        if waiting["join"] == "pending" {
            approve_pending_join(server, person, namespace, &waiting).await;
        } else {
            confirm_agent_join(server, person, &waiting).await;
        }
    } else {
        assert_eq!(
            joined.status(),
            StatusCode::OK,
            "{}",
            joined.text().await.unwrap()
        );
    }
}

async fn approve_pending_join(server: &Server, person: &Value, namespace: &str, waiting: &Value) {
    let session_token = browser_token(server, person["access_token"].as_str().unwrap()).await;
    let id = waiting["request_id"].as_str().unwrap();
    let response = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/requests/{id}/approve"),
            "127.0.0.1",
        )
        .bearer_auth(&session_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
}

pub async fn confirm_agent_join(server: &Server, person: &Value, waiting: &Value) {
    let session_token = browser_token(server, person["access_token"].as_str().unwrap()).await;
    let code = waiting["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let response = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{NAMESPACE}/links/{code}"),
            "127.0.0.1",
        )
        .bearer_auth(&session_token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let resolved: Value = response.json().await.unwrap();
    let response = server
        .internal(
            Method::POST,
            &super::namespace_path("/sign-ins"),
            "127.0.0.1",
        )
        .bearer_auth(&session_token)
        .json(&json!({"request":resolved["request"],"decision":"connect"}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.status(),
        StatusCode::CREATED,
        "{}",
        response.text().await.unwrap()
    );
}

async fn browser_token(server: &Server, person_token: &str) -> String {
    if decode_claims(person_token)["kind"] != "person_sign_in" {
        return person_token.to_owned();
    }
    let profile = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(person_token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let session = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session(profile["username"].as_str().unwrap(), TEST_PASSWORD),
        )
        .await;
    assert_eq!(session.status(), StatusCode::CREATED);
    session.json::<Value>().await.unwrap()["access_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn authorize_for(server: &Server, tokens: &Value, name: &str) -> Value {
    let client = server.register_client(name).await;
    authorize_for_client(server, &client, tokens).await.tokens
}

/// Makes `username`'s Personal space and joins an agent to it; `session` is that person's browser session.
pub async fn connect_personal_agent(server: &Server, session: &Value, username: &str) -> Value {
    let bearer = session["access_token"].as_str().unwrap();
    let created = server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{username}/spaces"),
            "127.0.0.1",
        )
        .bearer_auth(bearer)
        .json(&json!({"name":"Personal"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let prompt: Value = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{username}/spaces/personal/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(bearer)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let client = server.register_client("Personal agent").await;
    let id = server.namespace_id(Some(bearer), username).await;
    let resource = format!("{}/{username}/{id}", server.mcp_resource);
    let code = server
        .approve_code_for(&client, bearer, Some(&resource))
        .await;
    let response = server.exchange_code(&client, &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    let agent: Value = response.json().await.unwrap();
    let mcp = format!("/mcp/{username}/{id}");
    let joined = invoke_at(
        (server, &mcp),
        &agent,
        "join_space",
        json!({"name":"Personal agent", "code":prompt["join_code"]}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(joined["isError"], false, "{joined}");
    agent
}

pub const SECOND_LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

pub const PKCE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
