use std::collections::BTreeSet;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{Server, list, namespace_path};

use super::helpers::{Gate, postgres, responses, send, wait};

#[tokio::test]
async fn create_space_claims_distinct_slugs_when_requests_contend_in_tenant() {
    if !postgres() {
        return;
    }
    let server = Server::start().await;
    let person = server.tokens().await;
    let gate = Gate::inserts(&server, "space").await;
    let requests = (0..4)
        .map(|number| {
            send(
                &server,
                &person,
                Method::POST,
                &namespace_path("/spaces"),
                json!({"name":format!("Team {number}"),"summary":"Shared work"}),
            )
        })
        .collect();
    wait(&server, 4).await;
    gate.release().await;
    let responses = responses(requests).await;
    let statuses = responses
        .iter()
        .map(|response| response.status())
        .collect::<Vec<_>>();
    assert!(
        statuses.iter().all(|status| *status == StatusCode::CREATED),
        "{statuses:?}"
    );
    let mut keys = BTreeSet::new();
    for response in responses {
        let body = response.json::<Value>().await.unwrap();
        keys.insert(body["slug"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        keys,
        (0..4).map(|number| format!("team-{number}")).collect()
    );
    assert_eq!(
        list(&server, &person, &namespace_path("/spaces"))
            .await
            .as_array()
            .unwrap()
            .len(),
        4
    );
    server.stop().await;
}
