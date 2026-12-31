use std::sync::PoisonError;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use lorebay_core::{Caller, CallerError, DeliveryCaller, TenantError};
use lorebay_http::{BodyRoom, mark_target_namespace};

use crate::{WebApiError, WebApiState};

/// Missing callers yield 401 auth.unauthorized with a Bearer challenge; tenant refusals yield 404 not_found.generic; failures yield 503 server.timeout with Retry-After: 1 for database timeouts, otherwise 500 server.internal.
#[derive(Clone, Debug)]
pub struct ApiCaller(pub Caller);

impl<S: WebApiState> FromRequestParts<S> for ApiCaller {
    type Rejection = WebApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        mark_target_namespace(parts).await;
        let caller = state
            .caller_resolver()
            .resolve(&parts.headers, &parts.extensions)
            .await
            .map_err(|error| match error.downcast::<TenantError>() {
                Ok(error) => WebApiError::from(error),
                Err(error) => match error.downcast::<CallerError>() {
                    Ok(error) => WebApiError::from(error),
                    Err(error) => {
                        WebApiError::internal(error.as_ref(), "caller verification failed")
                    }
                },
            })?
            .ok_or(WebApiError::Unauthorized)?;
        if let Some(room) = parts.extensions.get::<BodyRoom>() {
            room.for_account(caller.account_id.as_deref());
        }
        lorebay_core::record_agent_call(state.library(), &caller)
            .await
            .map_err(|error| WebApiError::internal(error.as_ref(), "agent activity"))?;
        if caller.is_agent()
            && let Some(slot) = parts.extensions.get::<DeliveryCaller>()
        {
            *slot.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(caller.clone());
        }
        Ok(Self(caller))
    }
}
