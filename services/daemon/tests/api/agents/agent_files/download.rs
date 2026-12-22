use std::fs;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::{Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{Server, upload_ok};
use crate::tasks::helpers::{SPACE, create, setup};

use super::helpers::{complete, content, prepare, register, registration};
use super::{MIB, part};

#[tokio::test]
async fn download_content_streams_requested_range() {
    let (server, _, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Ranges").await;
    let bytes = (0..5 * MIB + 100)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>();
    let store = registration(
        &server,
        &agent,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"report.bin","size":bytes.len(),"description":"Binary ranges"}),
    )
    .await;
    assert_eq!(store.status(), StatusCode::CREATED);
    let store = store.json::<Value>().await.unwrap();
    assert_eq!(
        part(&server, &agent, &store, 0, bytes[..5 * MIB].to_vec())
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        part(&server, &agent, &store, 5 * MIB, bytes[5 * MIB..].to_vec())
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        complete(&server, &agent, &store).await.status(),
        StatusCode::CREATED
    );
    let url = store["upload"]
        .as_str()
        .unwrap()
        .split('?')
        .next()
        .unwrap()
        .replace("/upload", "/content");
    assert_ranges(&server, &agent, &url, &bytes).await;
    let pdf_bytes = include_bytes!("../../../../../../libs/rust/core/tests/fixtures/clean.pdf");
    let pdf = registration(&server,&agent,SPACE,task["task_id"].as_str().unwrap(),
        json!({"name":"report.pdf","size":pdf_bytes.len(),"description":"PDF","content":BASE64_STANDARD.encode(pdf_bytes),"encoding":"base64"})).await;
    assert_eq!(pdf.status(), StatusCode::CREATED);
    let pdf = pdf.json::<Value>().await.unwrap();
    let url = url.replace(
        store["file"]["id"].as_str().unwrap(),
        pdf["id"].as_str().unwrap(),
    );
    let response = server
        .client
        .get(url)
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_attachment(&response, "application/pdf", pdf_bytes.len());
    server.stop().await;
}

#[tokio::test]
async fn download_content_refuses_bytes_when_key_changes() {
    let server = Server::start().await;
    let directory = server.stop().await;
    let key_file = directory.path().join("data/keys");
    let original = fs::read(&key_file).unwrap();
    let mut rotated: Value = serde_json::from_slice(&original).unwrap();
    let current = Uuid::now_v7();
    rotated["current"] = json!(current);
    rotated["masters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":current,
        "created_at":chrono::Utc::now(),"key":BASE64_STANDARD.encode([17_u8;32])}));
    fs::write(&key_file, serde_json::to_vec(&rotated).unwrap()).unwrap();
    let server = Server::restart(directory).await;
    let (_, agent, task) = prepare(&server).await;
    let plaintext = "Distinct plaintext that must never appear in a sealed blob";
    let store = register(&server, &agent, &task, plaintext.len()).await;
    upload_ok(&server, &agent, &store, plaintext).await;
    assert_eq!(
        complete(&server, &agent, &store).await.status(),
        StatusCode::CREATED
    );
    assert_eq!(
        content(&server, &agent, &store).await.status(),
        StatusCode::OK
    );
    let tenants = server.directory.path().join("data/blobs/lorebay/tenants");
    let mut objects = Vec::new();
    for tenant in fs::read_dir(tenants).unwrap() {
        for object in fs::read_dir(tenant.unwrap().path().join("versions")).unwrap() {
            objects.push(object.unwrap().path());
        }
    }
    assert_eq!(objects.len(), 1);
    let sealed = fs::read(&objects[0]).unwrap();
    assert_eq!(sealed.len() as u64, (37 + plaintext.len() + 16) as u64);
    assert!(
        !sealed
            .windows(plaintext.len())
            .any(|bytes| bytes == plaintext.as_bytes())
    );
    let directory = server.stop().await;
    // Keep the signing master; remove the later master that wrapped this file's scope key.
    fs::write(&key_file, original).unwrap();
    let server = Server::restart(directory).await;
    let response = content(&server, &agent, &store).await;
    assert_ne!(response.status(), StatusCode::OK);
    assert!(!response.text().await.unwrap().contains(plaintext));
    server.stop().await;
}

pub(super) fn assert_attachment(response: &Response, media: &str, size: usize) {
    assert_eq!(response.status(), StatusCode::OK);
    for (name, value) in [
        ("content-type", media),
        ("accept-ranges", "bytes"),
        ("x-content-type-options", "nosniff"),
        ("cache-control", "private, no-store"),
        ("content-security-policy", "sandbox"),
    ] {
        assert_eq!(response.headers()[name], value);
    }
    assert_eq!(response.headers()["content-length"], size.to_string());
    assert!(
        response.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
}

async fn assert_ranges(server: &Server, agent: &Value, url: &str, bytes: &[u8]) {
    for (range, from, to) in [
        ("bytes=0-9".to_owned(), 0, 10),
        (
            format!("bytes={}-{}", 5 * MIB - 10, 5 * MIB + 10),
            5 * MIB - 10,
            5 * MIB + 11,
        ),
        ("bytes=-10".to_owned(), bytes.len() - 10, bytes.len()),
        ("bytes=10-".to_owned(), 10, bytes.len()),
        ("bytes=10-99999999".to_owned(), 10, bytes.len()),
    ] {
        let response = server
            .client
            .get(url)
            .bearer_auth(agent["access_token"].as_str().unwrap())
            .header("range", range)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers()["content-range"],
            format!("bytes {from}-{}/{}", to - 1, bytes.len())
        );
        assert_eq!(
            response.headers()["content-length"],
            (to - from).to_string()
        );
        assert_eq!(response.bytes().await.unwrap(), bytes[from..to]);
    }
    let response = server
        .client
        .get(url)
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("range", format!("bytes={}-", bytes.len()))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.bytes().await.unwrap(), bytes);
}
