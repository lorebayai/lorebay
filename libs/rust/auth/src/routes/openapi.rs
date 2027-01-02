use lorebay_http::set_openapi_bearer_auth;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;

use super::{
    accounts, agents, authorization, bot_checks, cli_steps, confirmation_links, device_sign_in,
    email_changes, people, person_sign_in, personal_tokens, recovery_links, server_accounts,
    sessions, setup_links, sign_in_attempts, step_ups, username, users,
};
use crate::me::{self, namespaces};

#[derive(OpenApi)]
#[openapi(
    paths(
        personal_tokens::create,
        personal_tokens::revoke,
        namespaces::list,
        users::list,
        setup_links::accept,
        people::change,
        people::remove,
        agents::list,
        agents::read,
        agents::prompt,
        agents::list_agent_sign_ins,
        agents::list_sign_ins,
        agents::read_sign_in,
        agents::disconnect,
        agents::disconnect_sign_in,
        agents::runs::add_run,
        agents::mint_renewal_token,
        agents::renew_claim,
        agents::join,
        agents::join_org,
        agents::session_start,
        agents::agent_arrivals,
        agents::agent_session_start,
        agents::approve,
        agents::decline,
        recovery_links::create,
        recovery_links::state,
        email_changes::state,
        email_changes::confirm,
        confirmation_links::create,
        sessions::create,
        accounts::create,
        bot_checks::verify,
        sessions::refresh,
        sign_in_attempts::record,
        setup_links::read,
        setup_links::create_confirm_link,
        username::accept,
        person_sign_in::log_out,
        person_sign_in::delete_cli_sign_in,
        person_sign_in::list_tokens,
        me::read,
        me::appearance::read,
        me::appearance::change,
        me::account_delete::delete,
        me::password::change,
        me::profile::change,
        me::identities::list,
        me::identities::add,
        me::identities::remove,
        me::sessions::list,
        me::sessions::delete,
        device_sign_in::read,
        device_sign_in::decide,
        cli_steps::start,
        cli_steps::poll,
        server_accounts::create_setup_link,
        authorization::get_sign_in_request,
        authorization::get_hand_off_request,
        authorization::get_link,
        authorization::create_sign_in,
        step_ups::create,
    ),
    components(schemas(
        people::RemovePersonRequest,
        agents::PersonalContextDeliveryResponse,
        agents::PersonalContextWriterResponse,
        agents::PersonalContextVendorResponse,
    ))
)]
struct AuthDocument;

/// The contract for namespaces, people, agents, the account profile, and Internal sign-in and setup routes.
pub fn openapi() -> Document {
    let mut document = AuthDocument::openapi();
    set_openapi_bearer_auth(&mut document);
    document
}
