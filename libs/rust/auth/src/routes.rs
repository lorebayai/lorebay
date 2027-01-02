use axum::extract::FromRef;
use axum::handler::Handler;
use axum::middleware::from_fn_with_state;
use axum::routing::{MethodRouter, delete, get, patch, post};
use axum::{Extension, Router};
use lorebay_http::idempotency_layer;

use crate::me::namespaces;
use crate::setup_links::CONFIRM_LINK_ROUTE;
use crate::{AuthState, SecondStepRoute};

pub use agents::{
    NamedStartResponse, SpaceContextResponse, session_start_response, space_context_response,
    write_operation_for_route,
};
pub use openapi::openapi;

pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/namespaces", get(namespaces::list))
        .route("/namespaces/{namespace}/agents", get(agents::list))
        .route("/namespaces/{namespace}/agents/{agent}", get(agents::read))
        .route(
            "/namespaces/{namespace}/agents/{agent}/prompt",
            get(agents::prompt),
        )
        .route(
            "/namespaces/{namespace}/sign-ins",
            get(agents::list_sign_ins),
        )
        .route(
            "/namespaces/{namespace}/sign-ins/{sign_in}",
            get(agents::read_sign_in),
        )
        .route(
            "/namespaces/{namespace}/session-start",
            get(agents::session_start),
        )
        .route(
            "/namespaces/{namespace}/agents/{agent}/arrivals",
            get(agents::agent_arrivals),
        )
        .route(
            "/namespaces/{namespace}/agents/{agent}/session-start",
            get(agents::agent_session_start),
        )
        .route(
            "/namespaces/{namespace}/agents/{agent}/ok",
            post(agents::approve),
        )
        .route(
            "/namespaces/{namespace}/agents/{agent}/decline",
            post(agents::decline),
        )
        .route(
            "/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
            post(agents::disconnect_sign_in),
        )
        .route(
            "/namespaces/{namespace}/agents/{agent}/disconnect",
            post(agents::disconnect),
        )
        .route(
            "/namespaces/{namespace}/people",
            get(users::list).post(setup_links::accept),
        )
        .route(
            "/namespaces/{namespace}/people/{person}",
            patch(people::change).delete(people::remove),
        )
        .layer(idempotency_layer())
        .merge(agent_join_routes())
        .merge(renewal_routes())
        .merge(agent_sign_in_routes())
        .merge(sign_out_routes())
}

fn agent_join_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/namespaces/{namespace}/join", post(agents::join_org))
        .route(
            "/namespaces/{namespace}/spaces/{space}/join",
            post(agents::join),
        )
        .layer(idempotency_layer())
}

fn sign_out_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/sign-in",
            delete(person_sign_in::log_out).layer(Extension(SecondStepRoute)),
        )
        .route(
            "/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}",
            delete(person_sign_in::delete_cli_sign_in),
        )
        .route(
            "/namespaces/{namespace}/tokens",
            get(person_sign_in::list_tokens).post(personal_tokens::create),
        )
        .route(
            "/namespaces/{namespace}/tokens/{token}/revoke",
            post(personal_tokens::revoke),
        )
        .layer(idempotency_layer())
}

fn agent_sign_in_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/namespaces/{namespace}/agents/{agent}/sign-ins",
            get(agents::list_agent_sign_ins),
        )
        .route(
            "/namespaces/{namespace}/agents/{agent}/runs",
            post(agents::runs::add_run),
        )
        .layer(idempotency_layer())
}

fn renewal_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/namespaces/{namespace}/sign-ins/current/renewal-token",
            post(agents::mint_renewal_token),
        )
        .route(
            "/namespaces/{namespace}/sign-ins/current/claim-renewals",
            post(agents::renew_claim),
        )
}

/// Internal-only browser session routes, mounted behind the `sign_in` release gate.
pub fn session_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/me/sessions/refresh", post(sessions::refresh))
        .route("/me/sign-in-attempts", post(sign_in_attempts::record))
        .route("/me/username/accept", post(username::accept))
        .layer(idempotency_layer())
}

/// Browser setup-link routes, mounted on the Internal listener behind the sign-in gate.
pub fn setup_link_routes<S>(state: &S) -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    let confirm = Router::new()
        .route(
            CONFIRM_LINK_ROUTE,
            post(setup_links::create_confirm_link.layer(idempotency_layer())),
        )
        .method_not_allowed_fallback(setup_links::method_not_allowed)
        .layer(from_fn_with_state(
            AuthState::from_ref(state),
            setup_links::confirm_link_gate,
        ));
    Router::new()
        .route("/me/setup-links/by-code", get(setup_links::read))
        .merge(confirm)
}

/// Internal-only CLI sign-in device approval routes, mounted behind the `cli_sign_in` release gate.
pub fn cli_sign_in_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/me/device-requests/{user_code}",
            get(device_sign_in::read).post(device_sign_in::decide),
        )
        .layer(idempotency_layer())
}

/// CLI command confirmation routes, mounted behind the `cli_sign_in` release gate.
pub fn cli_step_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/me/cli-steps", post(cli_steps::start))
        .route("/me/cli-steps/{id}", get(cli_steps::poll))
        .layer(idempotency_layer())
}

/// The server's account operations, which a Host gates by `server_settings`.
pub fn server_account_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/server/accounts/{account}/setup-links",
            post(server_accounts::create_setup_link),
        )
        .layer(idempotency_layer())
}

/// The internal consent POST, for Hosts sharing its path with connection reads.
pub fn consent_decision_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(authorization::create_sign_in).layer(idempotency_layer())
}

/// Internal consent request reads; Hosts mount the decision's POST separately when sharing its path.
pub fn consent_request_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/me/sign-in-requests/authorize",
            get(authorization::get_sign_in_request),
        )
        .route(
            "/me/sign-in-requests/{request}",
            get(authorization::get_hand_off_request),
        )
        .layer(idempotency_layer())
}

/// The link read, `get_link`, which Hosts mount on the Web API.
pub fn link_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route(
        "/namespaces/{namespace}/links/{token}",
        get(authorization::get_link),
    )
}

/// The step-up proof route, `create_step_up`, which Hosts mount on the Web API.
pub fn step_up_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/namespaces/{namespace}/step-ups", post(step_ups::create))
        .layer(idempotency_layer())
}

mod accounts;
mod agents;
mod authorization;
mod bot_checks;
mod cli_steps;
mod confirmation_links;
mod device_sign_in;
mod email_changes;
mod openapi;
pub(crate) mod people;
mod person_sign_in;
pub(crate) mod personal_tokens;
mod recovery_links;
mod server_accounts;
pub(crate) mod sessions;
mod setup_links;
mod sign_in_attempts;
mod step_ups;
mod username;
mod users;

/// Internal sign-up POST, gated by sign-in for setup links and by sign-up otherwise.
/// Kept separate from `delete_account_route` so Hosts merging only account creation stay unchanged.
pub fn create_account_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(accounts::create)
}

/// Internal password sign-in POST, for Hosts sharing its path with session reads.
pub fn create_session_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(sessions::create)
}

/// Internal verification POST for signed-out account flows.
pub fn bot_check_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(bot_checks::verify).layer(idempotency_layer())
}

/// Internal recovery requests, gated by the recovery surface and store capability.
pub fn recovery_link_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(recovery_links::create)
}

/// Internal read-only check of whether a recovery link is live, gated like `recovery_link_route`.
pub fn recovery_link_state_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(recovery_links::state)
}

/// Confirms a local email change signed out on the Internal listener, behind Profile.
pub fn confirm_email_change_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(email_changes::confirm)
}

/// Internal read-only check of a local email change link's new address, gated like `confirm_email_change_route`.
pub fn email_change_state_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(email_changes::state)
}

/// Internal requests for a new sign-up confirmation link.
pub fn confirmation_link_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(confirmation_links::create)
}
