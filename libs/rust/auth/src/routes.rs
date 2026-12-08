use axum::Router;
use axum::extract::FromRef;
use axum::routing::{delete, get, post};

use crate::AuthState;

pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/agents", get(agents::list))
        .route("/agents/{name}", delete(agents::revoke))
        .route("/namespaces/{namespace}/people", get(users::list))
        .route("/device-sign-in-request", post(device_sign_in::read))
        .route("/device-sign-in-decision", post(device_sign_in::decide))
        .route("/authorization-request", post(authorization::read))
        .route("/authorization-decision", post(authorization::decide))
        .route(
            "/sign-in",
            post(person_sign_in::log_in).delete(person_sign_in::log_out),
        )
        .route("/sign-in/refresh", post(person_sign_in::refresh))
}

mod agents;
mod authorization;
mod device_sign_in;
mod person_sign_in;
mod users;
