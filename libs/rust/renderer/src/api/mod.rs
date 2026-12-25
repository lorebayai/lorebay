use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use lorebay_http::{ProblemSettings, apply_problems};
use lorebay_messages::Catalogs;
use lorebay_problem::ExitCodes;

use crate::sidecar::ServiceState;

mod openapi;
mod v1;

pub(crate) fn router(state: ServiceState) -> Router {
    let app = Router::new()
        .route("/openapi.json", get(openapi::get_openapi))
        .nest("/v1", v1::router(state.limits.request_body))
        .with_state(state);
    let catalogs = Catalogs::new(&[
        &lorebay_problem::MESSAGES,
        &lorebay_http::MESSAGES,
        &crate::MESSAGES,
    ]);
    apply_problems(
        app,
        ProblemSettings::builder()
            .exit_codes(ExitCodes::Omit)
            .host(env!("CARGO_PKG_NAME"))
            .catalogs(Arc::new(catalogs))
            .build(),
    )
}
