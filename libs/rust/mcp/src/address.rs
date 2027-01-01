use std::slice::from_ref;

use anyhow::Result;
use axum::extract::{FromRequestParts, RawPathParams};
use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};

use lorebay_core::{
    Caller, CallerError, LibraryState, McpTarget, TenantError, TenantSlug, namespace_name,
    tenants_by_id,
};
use lorebay_database::{begin_read, is_database_timeout};
use lorebay_http::{
    AUTH_UNAUTHORIZED, BodyRoom, CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, ProblemResponse,
    record_server_error, server_internal,
};
use lorebay_problem::{ErrorCode, Problem};

use crate::McpState;
use crate::error::{agent_only, not_found_response, timeout_response};

/// Verifies the agent's token and that the address names the token's own namespace; wrap paths returning its refusal with `lorebay_http::apply_problems`, the Host name, and `ExitCodes::Include`.
pub async fn verify_call(state: &McpState, parts: &mut Parts) -> Result<Caller, Response> {
    let Some(target) = address_target(parts).await else {
        return Err(not_found_response());
    };
    let library = &state.library;
    let caller = match library
        .resolve_caller(&parts.headers, &parts.extensions)
        .await
    {
        Ok(Some(caller)) => caller,
        Ok(None) => return Err(challenged(library, &target, StatusCode::UNAUTHORIZED)),
        Err(error) => return Err(refusal(library, &target, &error)),
    };
    match wrong_address(state, &caller, &target).await {
        Ok(None) => {
            if let Some(room) = parts.extensions.get::<BodyRoom>() {
                room.for_account(caller.account_id.as_deref());
            }
            Ok(caller)
        }
        Ok(Some(detail)) => Err(challenged(
            library,
            &target,
            problem(AUTH_UNAUTHORIZED, detail),
        )),
        Err(error) => Err(refusal(library, &target, &error)),
    }
}

pub(crate) async fn address_target(parts: &mut Parts) -> Option<McpTarget> {
    let params = RawPathParams::from_request_parts(parts, &()).await.ok()?;
    let slug = params
        .iter()
        .find_map(|(name, value)| (name == "namespace").then_some(value))?;
    let id = params
        .iter()
        .find_map(|(name, value)| (name == "id").then_some(value))?;
    McpTarget::parse(slug, id)
}

pub(crate) async fn address_slug(parts: &mut Parts) -> Option<String> {
    let params = RawPathParams::from_request_parts(parts, &()).await.ok()?;
    let slug = params
        .iter()
        .find_map(|(name, value)| (name == "namespace").then_some(value))?;
    TenantSlug::stored(slug.to_owned())
        .ok()
        .map(|slug| slug.as_str().to_owned())
}

/// An address that names no namespace gets the same sentence, so the refusal never says which exist.
async fn wrong_address(
    state: &McpState,
    caller: &Caller,
    target: &McpTarget,
) -> Result<Option<String>> {
    if target.id == caller.tenant_id {
        return Ok(None);
    }
    let transaction = begin_read(state.database.connection()).await?;
    let own = tenants_by_id(&transaction, from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or(TenantError::NotFound)?;
    transaction.commit().await?;
    let own = namespace_name(caller.tenant_kind, own.name).name;
    Ok(Some(CallerError::OtherNamespace { own }.to_string()))
}

fn refusal(library: &LibraryState, target: &McpTarget, error: &anyhow::Error) -> Response {
    if is_database_timeout(error.as_ref()) {
        tracing::warn!(%error, "caller resolution failed");
        return timeout_response();
    }
    if matches!(
        error.downcast_ref::<CallerError>(),
        Some(CallerError::AccountDeleted)
    ) {
        let detail = CallerError::AccountDeleted.to_string();
        return challenged(library, target, problem(CALLER_ACCOUNT_DELETED, detail));
    }
    if matches!(
        error.downcast_ref::<CallerError>(),
        Some(CallerError::AccountStopped)
    ) {
        let detail = CallerError::AccountStopped.to_string();
        return challenged(library, target, problem(CALLER_ACCOUNT_STOPPED, detail));
    }
    if let Some(
        ended @ (CallerError::AgentSignInEnded { .. } | CallerError::AgentSponsorDeparted(_)),
    ) = error.downcast_ref::<CallerError>()
    {
        return challenged(
            library,
            target,
            problem(
                ErrorCode {
                    code: "agent_sign_in.ended",
                    status: 401,
                    title: "Tool connection ended",
                    exit_code: 3,
                },
                ended.to_string(),
            ),
        );
    }
    if matches!(
        error.downcast_ref::<TenantError>(),
        Some(TenantError::NotFound)
    ) {
        return not_found_response();
    }
    record_server_error("caller resolution", error);
    ProblemResponse::from(server_internal()).into_response()
}

fn problem(code: ErrorCode, detail: String) -> ProblemResponse {
    ProblemResponse::from(
        Problem::builder()
            .code(code)
            .detail(agent_only(detail))
            .build(),
    )
}

fn challenged(library: &LibraryState, target: &McpTarget, refusal: impl IntoResponse) -> Response {
    let settings = library.settings();
    let challenge = format!(
        "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{}/{}/{}\"",
        settings.public_url.trim_end_matches('/'),
        settings.mcp_path,
        target.slug,
        target.id
    );
    ([(WWW_AUTHENTICATE, challenge)], refusal).into_response()
}
