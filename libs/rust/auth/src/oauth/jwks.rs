use axum::Json;
use axum::extract::State;
use jsonwebtoken::jwk::JwkSet;

use crate::AuthState;

pub(super) async fn jwks(State(state): State<AuthState>) -> Json<JwkSet> {
    Json(state.identity.tokens.key_set().clone())
}
