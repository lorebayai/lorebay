use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use lorebay_auth::AuthState;
use lorebay_server::{HostRoute, Listener, Server, ServerConfig};
use tower::ServiceExt;

const BODY_LIMIT: usize = 1024;

#[tokio::test]
async fn builder_builds_from_empty_config() {
    let host_router = Router::new().route(
        "/status",
        get(|State(_auth): State<AuthState>| async { "ready" }),
    );
    let host_route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/host")
        .router(host_router)
        .build();

    let router = Server::builder(ServerConfig::default())
        .routes(vec![host_route])
        .build();
    let response = router
        .oneshot(Request::get("/host/status").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), BODY_LIMIT).await.unwrap();
    assert_eq!(&body[..], b"ready");
}
