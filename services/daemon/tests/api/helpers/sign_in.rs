use std::fmt::Write;
use std::net::{IpAddr, Ipv4Addr};

use chrono::{DateTime, FixedOffset, TimeDelta, Utc};

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_types::sha256_hex;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use sea_orm::sea_query::{Alias, Expr, Query, SimpleExpr};
use sea_orm::{ConnectionTrait, DeriveIden, ExprTrait};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::device_sign_in::{codes, exchange};

use super::{NAMESPACE, Server, TEST_PASSWORD, TEST_USERNAME, agents_path, api, oauth};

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
    let response = server
        .create_session(
            "127.0.0.1",
            Some(device),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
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

    pub async fn tokens(&self) -> Value {
        login(self, TEST_USERNAME).await
    }

    pub async fn refresh(&self, token: &str) -> Response {
        self.json(
            Method::POST,
            &api("/sign-in/refresh"),
            json!({"refresh_token": token}),
            None,
        )
        .await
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
        let tokens = self.tokens().await;
        self.approve_code_for(client_id, tokens["access_token"].as_str().unwrap(), None)
            .await
    }

    pub async fn approve_code_with(
        &self,
        client_id: &str,
        person_token: &str,
        redirect_uri: &str,
        posts: Option<bool>,
    ) -> String {
        let team = format!("{}/{NAMESPACE}", self.mcp_resource);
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
        let team = format!("{}/{NAMESPACE}", self.mcp_resource);
        let resource = resource.unwrap_or(&team);
        let namespace = resource.rsplit('/').next().unwrap();
        let input = json!({"client_id": client_id, "redirect_uri": REDIRECT_URI,
            "response_type": "code", "code_challenge": PKCE_CHALLENGE,
            "code_challenge_method": "S256", "resource": resource});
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
            .bearer_auth(person_token)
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
            .bearer_auth(person_token)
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

    pub async fn age_rotated_at(&self, old_refresh: &str) {
        self.set_timestamp_by_hash(
            ("refresh_token_history", "token_hash", "rotated_at"),
            old_refresh,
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

    pub async fn remove_agent_sign_ins(&self) {
        let database = self.open_database().await;
        let statement = Query::delete()
            .from_table(Alias::new("agent_sign_in"))
            .to_owned();
        database.execute(&statement).await.unwrap();
        database.close().await.unwrap();
    }

    pub async fn set_oauth_code_agent_name(&self, code: &str, name: &str) {
        let hash = digest(&SHA256, code.as_bytes()).as_ref().iter().fold(
            String::with_capacity(64),
            |mut out, byte| {
                let _ = write!(out, "{byte:02x}");
                out
            },
        );
        let database = self.open_database().await;
        let statement = Query::update()
            .table(OauthCode::Table)
            .value(OauthCode::AgentName, Expr::value(name))
            .and_where(Expr::col(OauthCode::CodeHash).eq(hash))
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
    let decision = server
        .internal(
            Method::POST,
            &format!(
                "/v1/me/device-requests/{}",
                codes["user_code"].as_str().unwrap()
            ),
            "127.0.0.1",
        )
        .bearer_auth(session["access_token"].as_str().unwrap())
        .json(&json!({"decision":"confirm","namespace":namespace["slug"]}))
        .send()
        .await
        .unwrap();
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

pub async fn authorize_for_client_with(
    server: &Server,
    client: &str,
    person: &Value,
    redirect_uri: &str,
    posts: Option<bool>,
) -> AuthorizedAgent {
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
    AuthorizedAgent::builder()
        .client_id(client)
        .tokens(response.json::<Value>().await.unwrap())
        .build()
}

pub async fn authorize_for(server: &Server, tokens: &Value, name: &str) -> Value {
    let client = server.register_client(name).await;
    authorize_for_client(server, &client, tokens).await.tokens
}

pub async fn assert_taken(response: Response) {
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!response.headers().contains_key("location"));
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "type": "about:blank",
            "title": "Validation failed",
            "status": 422,
            "code": "validation.failed",
            "detail": "Some values in this call aren't valid.",
            "errors": [{
                "field": "agent_name",
                "code": "taken",
                "detail": "You already have an agent with this name."
            }],
            "exit_code": 2
        })
    );
}

pub const SECOND_LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

const PKCE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

#[derive(DeriveIden)]
enum OauthCode {
    AgentName,
    CodeHash,
    Table,
}
