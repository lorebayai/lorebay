use axum::Router;
use lorebay_web_api::file_routes;

use crate::previews;
use crate::{AppState, HostRoute, Listener};

pub(crate) fn router(state: AppState, host_routes: Vec<HostRoute>) -> Router {
    host_routes
        .into_iter()
        // TODO(#347): serve `WebHost` routes on the web-host listener.
        .filter(|route| route.listener == Listener::Public)
        .fold(oss_routes(), |router, route| {
            router.nest(route.path, route.router)
        })
        .with_state(state)
}

fn oss_routes() -> Router<AppState> {
    Router::new()
        .nest(
            API_PREFIX,
            lorebay_auth::routes().merge(lorebay_web_api::routes()),
        )
        .merge(lorebay_auth::oauth_routes())
        .merge(file_routes())
        .merge(lorebay_mcp::routes())
        .merge(lorebay_live::routes())
        .merge(lorebay_notifications::routes())
        .merge(previews::routes())
}

const API_PREFIX: &str = "/api/v1";
