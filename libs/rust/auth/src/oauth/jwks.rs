use axum::Json;
use axum::extract::State;
use jsonwebtoken::jwk::JwkSet;
use lorebay_http::record_server_error;
use lorebay_types::unix_millis;

use super::error::OAuthError;
use crate::AuthState;

pub(super) async fn jwks(State(state): State<AuthState>) -> Result<Json<JwkSet>, OAuthError> {
    let now = unix_millis(state.clock.now()).map_err(|error| {
        record_server_error("JWKS clock read", error);
        OAuthError::Internal
    })?;
    Ok(Json(state.identity.tokens.key_set(now)))
}
