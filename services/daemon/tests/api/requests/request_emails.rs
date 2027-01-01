use anyhow::{Context, Result, ensure};
use chrono::Utc;
use lorebay_testkit::MailStub;
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::helpers::server::TestIssuer;
use crate::helpers::{
    REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, authorize_for_client, decode_claims, login,
    namespace_path, namespace_space_path,
};

pub(super) const TXN_DOMAIN: &str = "txn.example.com";
pub(super) const USERS: [(&str, &str); 4] = [
    (TEST_USERNAME, TEST_PASSWORD),
    ("bob", TEST_PASSWORD),
    ("ana", TEST_PASSWORD),
    ("cam", TEST_PASSWORD),
];

pub(super) async fn email_env() -> Result<(TestIssuer, MailStub, Url)> {
    let issuer = TestIssuer::start().await?;
    let stub = MailStub::start().await?;
    let stub_url = stub.base_url()?;
    Ok((issuer, stub, stub_url))
}

pub(super) async fn person_with_email(
    server: &Server,
    username: &str,
    email: &str,
) -> Result<(Uuid, Value)> {
    let tokens = login(server, username).await;
    let claims = decode_claims(tokens["access_token"].as_str().context("tokens")?);
    let account = Uuid::parse_str(claims["sub"].as_str().context("account id")?)?;
    set_account_email(server, account, email).await?;
    Ok((account, tokens))
}

async fn set_account_email(server: &Server, account: Uuid, email: &str) -> Result<()> {
    let database = server.open_database().await;
    let update = Query::update()
        .table(Alias::new("account"))
        .value(Alias::new("email"), email)
        .value(Alias::new("email_key"), format!("test:{email}"))
        .value(Alias::new("email_verified_at"), Utc::now().fixed_offset())
        .and_where(Expr::col(Alias::new("id")).eq(account))
        .to_owned();
    database.execute(&update).await?;
    database.close().await?;
    Ok(())
}

async fn send_person(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    server
        .internal(method, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}

pub(super) async fn create_space_as(server: &Server, tokens: &Value, name: &str) -> Result<Value> {
    let response = send_person(
        server,
        tokens,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name": name}),
    )
    .await;
    ensure!(
        response.status() == StatusCode::CREATED,
        "create space failed: {}",
        response.text().await?
    );
    let mut body: Value = response.json().await?;
    ensure!(
        body.as_object_mut().and_then(|body| body.remove("outcome")) == Some(json!("done")),
        "create space did not finish"
    );
    Ok(body)
}

async fn list_page_as(server: &Server, tokens: &Value, path: &str) -> Result<Value> {
    let response = send_person(server, tokens, Method::GET, path, Value::Null).await;
    ensure!(
        response.status() == StatusCode::OK,
        "list failed: {}",
        response.text().await?
    );
    Ok(response.json().await?)
}

pub(super) async fn authorized_agent(server: &Server, sponsor: &Value, name: &str) -> Value {
    let client = server
        .register_client_with(json!({
            "client_name": name,
            "software_id": "claude-code",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await;
    authorize_for_client(server, &client, sponsor).await.tokens
}

pub(super) async fn add_member(
    server: &Server,
    owner: &Value,
    slug: &str,
    username: &str,
    role: &str,
) -> Result<()> {
    let path = format!("{}/members", namespace_space_path(slug));
    let response = send_person(
        server,
        owner,
        Method::POST,
        &path,
        json!({"person": username, "role": role}),
    )
    .await;
    ensure!(
        response.status() == StatusCode::CREATED,
        "add member failed: {}",
        response.text().await?
    );
    Ok(())
}

pub(super) async fn remove_member(
    server: &Server,
    owner: &Value,
    slug: &str,
    username: &str,
) -> Result<()> {
    let path = format!("{}/members/{username}", namespace_space_path(slug));
    let preview = send_person(
        server,
        owner,
        Method::DELETE,
        &path,
        json!({"confirm": false}),
    )
    .await;
    ensure!(
        preview.status() == StatusCode::UNPROCESSABLE_ENTITY,
        "remove member preview failed: {}",
        preview.text().await?
    );
    let confirmation = preview.json::<Value>().await?["confirmation"]
        .as_str()
        .context("missing confirmation")?
        .to_owned();
    let response = send_person(
        server,
        owner,
        Method::DELETE,
        &path,
        json!({"confirm": true, "confirmation": confirmation}),
    )
    .await;
    ensure!(
        response.status() == StatusCode::OK,
        "remove member failed: {}",
        response.text().await?
    );
    Ok(())
}

pub(super) async fn person_id(server: &Server, tokens: &Value, username: &str) -> Result<Uuid> {
    let page = list_page_as(server, tokens, &namespace_path("/people")).await?;
    let id = page["items"]
        .as_array()
        .context("people items")?
        .iter()
        .find(|person| person["username"] == username)
        .and_then(|person| person["id"].as_str())
        .with_context(|| format!("missing person {username}"))?;
    Ok(Uuid::parse_str(id)?)
}
