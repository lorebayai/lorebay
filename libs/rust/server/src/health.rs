use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use lorebay_http::Envelope;

use crate::fallback;

pub(crate) fn routes(ready: Arc<AtomicBool>) -> Router {
    Router::new()
        .route(HEALTH_PATH, get(health))
        .route(READINESS_PATH, get(readiness))
        .with_state(ready)
}

async fn health() -> Envelope<&'static str> {
    Envelope::builder().data("ok").build()
}

async fn readiness(State(ready): State<Arc<AtomicBool>>) -> Response {
    if ready.load(Ordering::Acquire) {
        health().await.into_response()
    } else {
        fallback::unavailable().into_response()
    }
}

const HEALTH_PATH: &str = "/healthz";
const READINESS_PATH: &str = "/readyz";
