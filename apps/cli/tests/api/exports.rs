use std::fs;
use std::io::Write;

use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

use crate::helpers::{FakeServer, api, assert_success};

#[tokio::test]
async fn export_saves_ready_export_without_new_one() {
    let fake = FakeServer::start().await;
    let (exports_route, ready, zip_bytes) = mount_ready_export(&fake).await;

    let first = fake
        .run(&["export", "--space", "export-reports", "--to", "reports.zip"])
        .await;
    assert_success(&first);

    Mock::given(method("GET"))
        .and(path(exports_route))
        .and(query_param("space", "export-reports"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ready))
        .mount(&fake.server)
        .await;

    let second = fake
        .run(&["export", "--space", "export-reports", "--to", "copy.zip"])
        .await;
    assert_success(&second);

    let saved = fs::read(fake.home.directory.path().join("reports.zip")).unwrap();
    assert_eq!(saved, zip_bytes);
    assert_eq!(
        saved,
        fs::read(fake.home.directory.path().join("copy.zip")).unwrap()
    );
    let first_text = String::from_utf8(first.stdout).unwrap();
    assert!(first_text.starts_with("Saved reports.zip · "));
    assert!(first_text.contains(" · ready until "));
    assert_eq!(
        String::from_utf8(second.stdout).unwrap(),
        first_text.replacen("reports.zip", "copy.zip", 1)
    );
}

async fn mount_ready_export(fake: &FakeServer) -> (String, serde_json::Value, Vec<u8>) {
    let export_id = Uuid::now_v7().to_string();
    let exports_route = format!(
        "/api{}",
        api(&format!("/namespaces/{}/exports", fake.namespace_id))
    );
    let content_route = format!("{exports_route}/{export_id}/content");
    let mut zip_bytes = Vec::new();
    zip_bytes.extend_from_slice(b"PK\x03\x04");
    zip_bytes.write_all(b"manifest.json").unwrap();
    let ready = json!({
        "id": export_id,
        "state": "ready",
        "size": zip_bytes.len(),
        "expires_at": "2027-01-01T00:00:00Z",
    });
    Mock::given(method("GET"))
        .and(path(exports_route.clone()))
        .and(query_param("space", "export-reports"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "code": "not_found.generic", "status": 404, "exit_code": 4, "detail": "Not found."
        })))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
    Mock::given(method("POST"))
        .and(path(exports_route.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(ready.clone()))
        .expect(1)
        .mount(&fake.server)
        .await;
    Mock::given(method("GET"))
        .and(path(content_route))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(zip_bytes.clone()))
        .mount(&fake.server)
        .await;
    (exports_route, ready, zip_bytes)
}
