use axum::body::Body;
use axum::http::{Request, StatusCode};
use lorebay_server::{Server, ServerConfig};
use tower::ServiceExt;

#[tokio::test]
async fn builder_builds_from_empty_config() {
    let router = Server::builder(ServerConfig::default()).build();

    let response = router
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
