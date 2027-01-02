#![cfg(test)]

mod admission;
mod listeners;
mod migrations;

use std::time::Duration;

use lorebay_server::Server;
use serde_json::{Value, json};

use helpers::Fixture;
use listeners::{configure, request, request_headers, serve};

const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
// Startup migrates a fresh database on the Postgres server every scenario shares, slow on a loaded runner.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

mod account_links;
mod agent_creates;
mod audit_events;
mod auth_boundary;
mod bases;
mod blob_store;
mod bot_checks;
mod commands;
mod confirm_links;
mod discovery;
mod helpers;
mod home;
mod host_accounts;
mod host_files;
mod join_prompts;
mod languages;
mod large_bodies;
mod namespaces;
mod notifications;
mod operator;
mod org_directory;
mod personal_tokens;
mod reference_host;
mod refusals;
mod release;
mod restore;
mod returned_failed;
mod route_limits;
mod second_step;
mod server_settings;
mod sign_in_attempts;
mod sign_in_cleanup;
mod sign_up_links;
mod task_list_prompt;
mod web_proxy;
mod web_task_list;
mod write_outcomes;
mod writes;

#[tokio::test]
async fn bare_builder_serves_a_working_server() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let config = fixture.config.clone();
    let builder = Server::builder(config);
    let (serving, (public, internal, _)) = serve(builder).await;
    let address = public.unwrap();
    let response = request_headers(
        internal,
        "POST",
        "/v1/me/sessions",
        r#"{"method":"password","login":"unknown","password":"incorrect"}"#,
        "Lorebay-Device: AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8\r\n",
    )
    .await;
    let ready = request(address, "GET", "/readyz", "").await;
    assert!(ready.starts_with("HTTP/1.1 200 OK"), "{ready}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(
        headers.starts_with("HTTP/1.1 401 Unauthorized\r\n"),
        "{response}"
    );
    assert!(headers.contains("content-type: application/problem+json\r\n"));
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        json!({
            "type": "about:blank",
            "title": "Sign-in failed",
            "status": 401,
            "code": "sign_in.failed",
            "detail": "That username and password don't match."
        })
    );
}

mod database_accounts;
