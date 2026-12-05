use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};
use url::Url;

use crate::helpers::{REDIRECT_URI, Server, api, create_space, oauth, request, space_path};

use super::helpers::{Gate, expire_client, postgres, send, wait, wait_for_cleanup};

#[tokio::test]
async fn authorize_client_keeps_first_code_when_cleanup_contends() {
    if !postgres() {
        return;
    }
    let server = Server::configured(|config| {
        config["credential_cleanup_interval_seconds"] = json!(1);
        config["unused_client_lifetime_seconds"] = json!(5);
    })
    .await;
    let gate = Gate::authorization(&server).await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team", "Shared work").await;
    let client = server.register_client("Concurrent consent").await;
    let cleanup = Gate::credential_cleanup(&server).await;
    expire_client(&server, &client).await;
    wait(&server, 1).await;
    let approval = send(
        &server,
        &person,
        Method::POST,
        &api("/authorization-decision"),
        json!({"client_id":client, "redirect_uri":REDIRECT_URI, "response_type":"code",
            "code_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            "code_challenge_method":"S256", "decision":"approve", "agent_name":"Concurrent agent"}),
    );
    wait(&server, 2).await;
    cleanup.release().await;
    wait_for_cleanup(&server).await;
    gate.release().await;
    let approval = approval.await.unwrap();
    assert_eq!(approval.status(), StatusCode::OK);
    let body = approval.json::<Value>().await.unwrap();
    let redirect = Url::parse(body["data"]["redirect_url"].as_str().unwrap()).unwrap();
    let code = redirect
        .query_pairs()
        .find(|(name, _)| name == "code")
        .unwrap()
        .1
        .into_owned();
    let response = server.exchange_code(&client, &code).await;
    assert_eq!(response.status(), StatusCode::OK);
    let tokens = response.json::<Value>().await.unwrap();
    let read = request(
        &server,
        &tokens,
        Method::GET,
        &space_path("SPACE-1"),
        Value::Null,
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(
        read.json::<Value>().await.unwrap()["data"]["role"],
        "contributor"
    );
    server.stop().await;
}

#[tokio::test]
async fn request_device_code_recovers_when_first_allocation_collides() {
    if !postgres() {
        return;
    }
    let server = Server::start().await;
    assert_eq!(device_request(&server).await.status(), StatusCode::OK);
    let database = server.open_database().await;
    force_first_collision(&database).await;
    let response = device_request(&server).await;
    assert_eq!(response.status(), StatusCode::OK);
    let codes = response.json::<serde_json::Value>().await.unwrap();
    assert!(codes["device_code"].is_string());
    assert!(codes["user_code"].is_string());
    database.close().await.unwrap();
    server.stop().await;
}

async fn device_request(server: &Server) -> reqwest::Response {
    server
        .client
        .post(format!("http://{}{}", server.address, oauth("/device")))
        .form(&[("client_id", "lorebay-cli")])
        .send()
        .await
        .unwrap()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery cannot build the sequence and trigger that force one otherwise random code collision"
)]
async fn force_first_collision(database: &sea_orm::DatabaseConnection) {
    database
        .execute_unprepared(
            "CREATE SEQUENCE device_collision;
         CREATE FUNCTION collide_first_device_code() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF nextval('device_collision') = 1 THEN
             NEW.user_code_hash = (SELECT user_code_hash FROM device_sign_in_request LIMIT 1);
           END IF;
           RETURN NEW;
         END $$;
         CREATE TRIGGER collide_first_device_code BEFORE INSERT ON device_sign_in_request
         FOR EACH ROW EXECUTE FUNCTION collide_first_device_code()",
        )
        .await
        .unwrap();
}
