use std::slice::from_ref;

use anyhow::Result;
use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};

use lorebay_core::{
    Caller, CallerError, LibraryState, TenantError, TenantSlug, namespace_name, tenants_by_id,
    tenants_by_slug,
};
use lorebay_database::{begin_read, is_database_timeout};
use lorebay_http::{
    AUTH_UNAUTHORIZED, CALLER_ACCOUNT_DELETED, CALLER_ACCOUNT_STOPPED, ProblemResponse,
    TargetNamespace, mark_target_namespace, server_internal,
};
use lorebay_problem::{ErrorCode, Problem};

use crate::McpState;
use crate::error::{not_found_response, timeout_response};

/// Verifies the agent's token and that the address names the token's own namespace; wrap paths returning its refusal with `lorebay_http::apply_problems`, the Host name, and `ExitCodes::Include`.
pub async fn verify_call(state: &McpState, parts: &mut Parts) -> Result<Caller, Response> {
    let Some(slug) = address_slug(parts).await else {
        return Err(not_found_response());
    };
    let library = &state.library;
    let caller = match library
        .resolve_caller(&parts.headers, &parts.extensions)
        .await
    {
        Ok(Some(caller)) => caller,
        Ok(None) => return Err(challenged(library, &slug, StatusCode::UNAUTHORIZED)),
        Err(error) => return Err(refusal(library, &slug, &error)),
    };
    match wrong_address(state, &caller, &slug).await {
        Ok(None) => Ok(caller),
        Ok(Some(detail)) => Err(challenged(
            library,
            &slug,
            problem(AUTH_UNAUTHORIZED, detail),
        )),
        Err(error) => Err(refusal(library, &slug, &error)),
    }
}

pub(crate) async fn address_slug(parts: &mut Parts) -> Option<String> {
    mark_target_namespace(parts).await;
    let TargetNamespace(slug) = parts.extensions.get::<TargetNamespace>()?;
    TenantSlug::stored(slug.clone())
        .is_ok()
        .then(|| slug.clone())
}

/// An address that names no namespace gets the same sentence, so the refusal never says which exist.
async fn wrong_address(state: &McpState, caller: &Caller, slug: &str) -> Result<Option<String>> {
    let transaction = begin_read(state.database.connection()).await?;
    let called = tenants_by_slug(&transaction, &[slug.to_owned()]).await?;
    let detail = if called
        .get(slug)
        .is_some_and(|tenant| tenant.id == caller.tenant_id)
    {
        None
    } else {
        let own = tenants_by_id(&transaction, from_ref(&caller.tenant_id))
            .await?
            .remove(&caller.tenant_id)
            .ok_or(TenantError::NotFound)?;
        let own = namespace_name(caller.tenant_kind, own.name).name;
        Some(CallerError::OtherNamespace { own }.to_string())
    };
    transaction.commit().await?;
    Ok(detail)
}

fn refusal(library: &LibraryState, slug: &str, error: &anyhow::Error) -> Response {
    if is_database_timeout(error.as_ref()) {
        tracing::warn!(%error, "caller resolution failed");
        return timeout_response();
    }
    if matches!(
        error.downcast_ref::<CallerError>(),
        Some(CallerError::AccountDeleted)
    ) {
        let detail = CallerError::AccountDeleted.to_string();
        return challenged(library, slug, problem(CALLER_ACCOUNT_DELETED, detail));
    }
    if matches!(
        error.downcast_ref::<CallerError>(),
        Some(CallerError::AccountStopped)
    ) {
        let detail = CallerError::AccountStopped.to_string();
        return challenged(library, slug, problem(CALLER_ACCOUNT_STOPPED, detail));
    }
    if let Some(
        ended @ (CallerError::AgentSignInEnded { .. } | CallerError::AgentSponsorDeparted(_)),
    ) = error.downcast_ref::<CallerError>()
    {
        return challenged(
            library,
            slug,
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
    tracing::error!(%error, "caller resolution failed");
    ProblemResponse::from(server_internal()).into_response()
}

fn problem(code: ErrorCode, detail: String) -> ProblemResponse {
    ProblemResponse::from(Problem::builder().code(code).detail(detail).build())
}

fn challenged(library: &LibraryState, slug: &str, refusal: impl IntoResponse) -> Response {
    let settings = library.settings();
    let challenge = format!(
        "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{}/{slug}\"",
        settings.public_url.trim_end_matches('/'),
        settings.mcp_path
    );
    ([(WWW_AUTHENTICATE, challenge)], refusal).into_response()
}
