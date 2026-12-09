use axum::extract::{FromRef, FromRequestParts};
use axum::http::{HeaderMap, header, request::Parts};
use lorebay_core::{CallerError, TenantError};
use lorebay_types::Secret;

use crate::caller_resolver::{CallerAccess, WEB_API_SURFACE, authenticate};
use crate::domain::caller::VerifiedCaller;
use crate::{AuthError, AuthState};

impl<S> FromRequestParts<S> for VerifiedCaller
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = AuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AuthState::from_ref(state);
        let access = CallerAccess::builder()
            .token_verifier(state.token_verifier.as_ref())
            .bases(&state.bases)
            .org_tenant(&state.org_tenant)
            .connection(state.database.connection())
            .build();
        match authenticate(&access, &parts.headers, &parts.extensions, WEB_API_SURFACE).await {
            Ok(Some(caller)) => Ok(caller),
            Ok(None) => Err(AuthError::Unauthorized),
            Err(error) => Err(match error.downcast::<TenantError>() {
                Ok(error) => AuthError::from(error),
                Err(error) => match error.downcast::<CallerError>() {
                    Ok(CallerError::AccountDeleted) => AuthError::AccountDeleted,
                    Ok(error) => AuthError::from(error),
                    Err(error) => AuthError::internal(error.as_ref(), "caller verification failed"),
                },
            }),
        }
    }
}

pub(crate) fn bearer(headers: &HeaderMap) -> Option<Secret<String>> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, value)| Secret::from(value.to_owned()))
}
