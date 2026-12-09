use axum::extract::{FromRef, FromRequestParts};
use axum::http::{HeaderMap, header, request::Parts};

use crate::domain::access::verify_agent;
use crate::domain::caller::VerifiedCaller;
use crate::domain::person_sign_in;
use crate::domain::token::TokenKind;
use crate::{AuthError, AuthState};

impl<S> FromRequestParts<S> for VerifiedCaller
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AuthState::from_ref(state);
        let token = bearer(&parts.headers).ok_or(AuthError::Unauthorized)?;
        let claims = state
            .identity
            .tokens
            .decode(token, state.clock.as_ref())
            .map_err(|_| AuthError::Unauthorized)?;
        match claims.kind {
            TokenKind::AgentSignIn => Ok(Self::Agent(
                verify_agent(
                    state.database.connection(),
                    claims,
                    &state.org_tenant,
                    state.clock.as_ref(),
                )
                .await?,
            )),
            TokenKind::BrowserSession => Err(AuthError::Unauthorized),
            TokenKind::PersonSignIn => Ok(Self::Person(
                person_sign_in::verify(
                    &state.database,
                    claims,
                    &state.org_tenant,
                    state.clock.as_ref(),
                )
                .await?,
            )),
        }
    }
}

pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, value)| value)
}
