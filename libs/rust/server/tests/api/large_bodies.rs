use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Request, StatusCode};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::timeout;
use tower::ServiceExt;
use uuid::Uuid;

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, mcp_team_path, network_cli_credentials,
    oauth_agent_connection, users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};

#[tokio::test]
async fn web_api_and_mcp_share_persons_large_body_room() {
    let (fixture, router, person, agent) = setup().await;
    let entered = Arc::new(Notify::new());
    let done = Arc::new(Notify::new());
    let (seen, finish) = (entered.clone(), done.clone());
    let bytes = stream::once(async { Ok::<_, Infallible>(Bytes::from(vec![b' '; 10_400_000])) })
        .chain(stream::once(async move {
            seen.notify_one();
            finish.notified().await;
            Ok(Bytes::new())
        }));
    let path = format!(
        "/api/v1/namespaces/team/spaces/team/goals/{}/plan/revisions",
        Uuid::now_v7()
    );
    let web = request(&path, &person, Body::from_stream(bytes));
    let mut held = tokio::spawn(router.clone().oneshot(web));
    tokio::select! {
        entered = timeout(Duration::from_secs(60), entered.notified()) => entered.unwrap(),
        response = &mut held => {
            let response = response.unwrap().unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            panic!("held request ended before reading its body: {status}: {body:?}");
        }
    }
    let mcp = mcp_team_path(&agent);
    let small = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}).to_string();
    let large = format!("{small}{}", " ".repeat(2_600_000));
    let response = router
        .clone()
        .oneshot(request(&mcp, &agent, Body::from(large)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "1");
    assert_eq!(
        router
            .clone()
            .oneshot(request(&mcp, &agent, Body::from(small)))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    done.notify_one();
    assert_eq!(
        held.await.unwrap().unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    drop(router);
    fixture.close().await;
}

fn request(path: &str, token: &str, body: Body) -> Request<Body> {
    Request::post(path)
        .header("host", "lorebay.test")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-03-26")
        .header("mcp-method", "tools/list")
        .body(body)
        .unwrap()
}

async fn setup() -> (Fixture, Router, String, String) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let person = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &person,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &path), &person, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), &person, &prompt, "Planner").await;
    join_space_agent(
        public,
        &agent,
        prompt["space"]["id"].as_str().unwrap(),
        ("Planner", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    let bases = fixture.config.bases.resolve().unwrap();
    let person =
        network_cli_credentials(public, internal, bases.api.as_str()).await["access_token"]
            .as_str()
            .unwrap()
            .to_owned();
    serving.abort();
    let _ = serving.await;
    let router = users_file_builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    (fixture, router, person, agent)
}
