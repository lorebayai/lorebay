use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};

use super::{agents, authorization, people, sessions, setup_links, username, users};
use crate::me;

#[derive(OpenApi)]
#[openapi(
    paths(
        users::list,
        setup_links::accept,
        people::change,
        people::remove,
        agents::list,
        agents::disconnect,
        sessions::create,
        setup_links::read,
        username::accept,
        me::read,
        authorization::get_sign_in_request,
        authorization::create_sign_in,
    ),
    security(("bearer" = [])),
)]
struct AuthDocument;

/// The contract for people, agents, the account profile, and Internal session, setup-link and consent routes.
pub fn openapi() -> Document {
    let mut document = AuthDocument::openapi();
    let bearer = HttpBuilder::new()
        .scheme(HttpAuthScheme::Bearer)
        .description(Some(
            "Send a bearer token in the Authorization header. Browser session bearer tokens are accepted only on the Internal listener.",
        ))
        .build();
    document
        .components
        .get_or_insert_default()
        .add_security_scheme("bearer", SecurityScheme::Http(bearer));
    document
}
