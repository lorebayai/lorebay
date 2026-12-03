use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use lorebay_core::Caller;

use crate::{WebApiError, WebApiState};

/// Missing callers yield 401 auth.unauthorized with a Bearer challenge; failures yield 503 server.timeout with Retry-After: 1 for database timeouts, otherwise 500 server.internal.
#[derive(Clone, Debug)]
pub struct ApiCaller(pub Caller);

impl<S: WebApiState> FromRequestParts<S> for ApiCaller {
    type Rejection = WebApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        state
            .caller_resolver()
            .resolve(&parts.headers)
            .await
            .map_err(|error| WebApiError::internal(error.as_ref(), "caller verification failed"))?
            .map(Self)
            .ok_or(WebApiError::Unauthorized)
    }
}
