use anyhow::{Context, Result, ensure};
use lorebay_testkit::isolation_text as text;
use lorebay_testkit::{AuthKind, OrgHandle, PersonHandle, RunningServer, TokenHandle};
use lorebay_testkit::{call_isolation_tool as tool, read_isolation_json as read};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::{Url, form_urlencoded};
use uuid::Uuid;

use super::{ReferenceHost, body};

const REDIRECT: &str = "http://127.0.0.1:46137/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

pub async fn caller_token(
    server: &RunningServer,
    person: &PersonHandle,
    namespace: &OrgHandle,
    kind: AuthKind,
) -> Result<TokenHandle> {
    let token = server.host.mint_token(person, namespace, kind).await?;
    if kind != AuthKind::AgentSignIn {
        return Ok(token);
    }
    let path = format!("/v1/namespaces/{}/spaces", namespace.slug);
    let spaces = read(server, &path, &person.browser).await?;
    let space = if let Some(space) = spaces["items"].as_array().and_then(|items| {
        items.iter().find(|space| {
            space["role"].is_string()
                && !space["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with("Frozen "))
        })
    }) {
        space.clone()
    } else {
        body(
            server
                .request(Method::POST, &path, Some(&person.browser))
                .json(&json!({"name":"Host case admission"}))
                .send()
                .await?,
            StatusCode::CREATED,
        )
        .await?
    };
    let prompt = read(
        server,
        &format!("{path}/{}/join-prompt?tool=other", text(&space, "slug")?),
        &person.browser,
    )
    .await?;
    let joined = tool(
        server,
        namespace,
        &token,
        "join_space",
        json!({"name":format!("host-agent-{}", Uuid::now_v7()),"code":prompt["join_code"]}),
    )
    .await?;
    ensure!(
        joined["join"] == "joined",
        "Host fixture agent did not join: {joined}"
    );
    Ok(token)
}

impl ReferenceHost {
    pub async fn cli_token(&self, person: &PersonHandle, namespace: &OrgHandle) -> Result<Value> {
        let oauth = format!("{}/api/oauth", self.process.public);
        let codes = body(
            self.client
                .post(format!("{oauth}/device"))
                .form(&[("client_id", "lorebay-cli")])
                .send()
                .await?,
            StatusCode::OK,
        )
        .await?;
        let path = format!("/v1/me/device-requests/{}", text(&codes, "user_code")?);
        body(
            self.internal(Method::POST, &path, &person.browser)
                .json(&json!({"decision":"confirm","namespace":namespace.slug}))
                .send()
                .await?,
            StatusCode::OK,
        )
        .await?;
        body(
            self.client
                .post(format!("{oauth}/token"))
                .form(&[
                    ("client_id", "lorebay-cli"),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", text(&codes, "device_code")?),
                ])
                .send()
                .await?,
            StatusCode::OK,
        )
        .await
    }

    pub async fn agent_token(&self, person: &PersonHandle, namespace: &OrgHandle) -> Result<Value> {
        let oauth = format!("{}/api/oauth", self.process.public);
        let registered = self.register_client(&oauth).await?;
        let input = json!({"client_id":registered["client_id"],"redirect_uri":REDIRECT,
            "response_type":"code","code_challenge":CHALLENGE,"code_challenge_method":"S256",
            "resource":format!("{}/mcp/{}/{}",self.process.public,namespace.slug,namespace.id)});
        let pairs = input
            .as_object()
            .context("OAuth request")?
            .iter()
            .map(|(key, value)| Ok((key.as_str(), value.as_str().context("OAuth field")?)))
            .collect::<Result<Vec<_>>>()?;
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.extend_pairs(pairs);
        body(
            self.internal(
                Method::GET,
                &format!("/v1/me/sign-in-requests/authorize?{}", query.finish()),
                &person.browser,
            )
            .send()
            .await?,
            StatusCode::OK,
        )
        .await?;
        let decision = body(
            self.internal(
                Method::POST,
                &format!("/v1/namespaces/{}/sign-ins", namespace.slug),
                &person.browser,
            )
            .json(&json!({"request":input,"decision":"connect","posts":false}))
            .send()
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        let redirect = Url::parse(text(&decision, "redirect")?)?;
        let code = redirect
            .query_pairs()
            .find(|(key, _)| key == "code")
            .context("OAuth code")?
            .1
            .into_owned();
        body(
            self.client
                .post(format!("{oauth}/token"))
                .form(&[
                    ("grant_type", "authorization_code"),
                    ("client_id", text(&registered, "client_id")?),
                    ("code", &code),
                    ("redirect_uri", REDIRECT),
                    ("code_verifier", VERIFIER),
                ])
                .send()
                .await?,
            StatusCode::OK,
        )
        .await
    }
    async fn register_client(&self, oauth: &str) -> Result<Value> {
        body(self.client.post(format!("{oauth}/register")).json(&json!({
            "client_name":format!("reference-{}",Uuid::now_v7()),"redirect_uris":[REDIRECT],
            "token_endpoint_auth_method":"none","grant_types":["authorization_code","refresh_token"]}))
            .send().await?,StatusCode::CREATED).await
    }
}
