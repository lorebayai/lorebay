use reqwest::StatusCode;
use sea_orm::ConnectionTrait;
use serde_json::Value;

use crate::helpers::{Server, oauth};

use super::helpers::postgres;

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
    let codes = response.json::<Value>().await.unwrap();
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
