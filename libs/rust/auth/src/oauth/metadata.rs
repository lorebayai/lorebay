use axum::Json;
use axum::extract::State;
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain;
use crate::oauth::{
    AUTHORIZATION_CODE_GRANT, CODE_RESPONSE_TYPE, PKCE_METHOD, PUBLIC_CLIENT_AUTH_METHOD,
    REFRESH_TOKEN_GRANT,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AuthorizationServerResponse {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: String,
    device_authorization_endpoint: String,
    jwks_uri: String,
    response_types_supported: [&'static str; 1],
    grant_types_supported: [&'static str; 4],
    code_challenge_methods_supported: [&'static str; 1],
    token_endpoint_auth_methods_supported: [&'static str; 1],
    authorization_response_iss_parameter_supported: bool,
    client_id_metadata_document_supported: bool,
}

impl From<&AuthState> for AuthorizationServerResponse {
    fn from(state: &AuthState) -> Self {
        let metadata = domain::authorization_server_metadata(&state.bases);
        Self::builder()
            .issuer(metadata.issuer)
            .authorization_endpoint(metadata.authorization_endpoint)
            .token_endpoint(metadata.token_endpoint)
            .registration_endpoint(metadata.registration_endpoint)
            .device_authorization_endpoint(metadata.device_authorization_endpoint)
            .jwks_uri(metadata.jwks_uri)
            .response_types_supported([CODE_RESPONSE_TYPE])
            .grant_types_supported([
                AUTHORIZATION_CODE_GRANT,
                REFRESH_TOKEN_GRANT,
                super::DEVICE_CODE_GRANT,
                super::RUN_CODE_GRANT,
            ])
            .code_challenge_methods_supported([PKCE_METHOD])
            .token_endpoint_auth_methods_supported([PUBLIC_CLIENT_AUTH_METHOD])
            .authorization_response_iss_parameter_supported(true)
            .client_id_metadata_document_supported(state.config.client_metadata_documents)
            .build()
    }
}

pub(super) async fn authorization_server(
    State(state): State<AuthState>,
) -> Json<AuthorizationServerResponse> {
    Json(AuthorizationServerResponse::from(&state))
}
