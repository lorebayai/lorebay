use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use axum::http::HeaderMap;
use futures_util::future::BoxFuture;
use lorebay_core::{Caller, CallerError, CallerResolver};
use lorebay_database::Database;
use lorebay_types::{Clock, Parts, Surface};
use sea_orm::DatabaseConnection;
use typed_builder::TypedBuilder;

use crate::caller::bearer;
use crate::domain::access::verify_agent;
use crate::domain::person_sign_in::{self, LoginError};
use crate::domain::token::TokenKind;
use crate::{Identity, VerifiedCaller};

/// Agent sign-ins alone may call this surface.
pub const MCP_SURFACE: Surface = Surface("mcp");
/// Person and agent sign-ins may call this surface.
pub const WEB_API_SURFACE: Surface = Surface("web_api");

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifierParts {
    pub connection: DatabaseConnection,
    pub database: Database,
    pub clock: Arc<dyn Clock>,
    pub identity: Arc<Identity>,
}

impl VerifierParts {
    pub(crate) fn from_parts(parts: &Parts) -> Result<Self> {
        Ok(Self::builder()
            .connection(
                parts
                    .get::<DatabaseConnection>()
                    .context("missing DatabaseConnection")?,
            )
            .database(parts.get::<Database>().context("missing Database")?)
            .clock(parts.get::<Arc<dyn Clock>>().context("missing Clock")?)
            .identity(parts.get::<Arc<Identity>>().context("missing Identity")?)
            .build())
    }
}

impl Debug for VerifierParts {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("VerifierParts")
            .field("connection", &self.connection)
            .field("database", &self.database)
            .field("clock", &"<Clock>")
            .field("identity", &self.identity)
            .finish()
    }
}

// TODO(#348): replace the per-surface sign-in rule with the token audience check.
/// MCP_SURFACE accepts agents; WEB_API_SURFACE accepts either sign-in kind; other surfaces fail.
pub fn caller_resolver(parts: &Parts, surface: Surface) -> Result<Arc<dyn CallerResolver>> {
    ensure!(
        matches!(surface, MCP_SURFACE | WEB_API_SURFACE),
        "unsupported caller surface: {}",
        surface.0
    );
    Ok(Arc::new(SignInResolver {
        parts: VerifierParts::from_parts(parts)?,
        surface,
    }))
}

pub(crate) fn map_verification_refusal<T>(error: impl Into<LoginError>) -> Result<Option<T>> {
    match error.into() {
        LoginError::AccountDeleted => Err(CallerError::AccountDeleted.into()),
        LoginError::Tenant(error) => Err(error.into()),
        LoginError::Unauthorized => Ok(None),
        error => Err(error.into()),
    }
}

struct SignInResolver {
    parts: VerifierParts,
    surface: Surface,
}

impl CallerResolver for SignInResolver {
    fn resolve<'a>(&'a self, headers: &'a HeaderMap) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            let Some(value) = bearer(headers) else {
                return Ok(None);
            };
            let Ok(claims) = self
                .parts
                .identity
                .tokens
                .decode(value, self.parts.clock.as_ref())
            else {
                return Ok(None);
            };
            if claims.kind == TokenKind::BrowserSession {
                return Ok(None);
            }
            if self.surface == MCP_SURFACE || claims.kind == TokenKind::AgentSignIn {
                return match verify_agent(
                    &self.parts.connection,
                    claims,
                    &self.parts.identity.org_tenant,
                    self.parts.clock.as_ref(),
                )
                .await
                {
                    Ok(caller) => {
                        tracing::debug!(account_id = %caller.account_id, agent_sign_in_id = %caller.agent_sign_in_id,
                            "authenticated agent caller");
                        Ok(Some(VerifiedCaller::Agent(caller).library_caller()))
                    }
                    Err(error) => map_verification_refusal(error),
                };
            }
            match person_sign_in::verify(
                &self.parts.database,
                claims,
                &self.parts.identity.org_tenant,
                self.parts.clock.as_ref(),
            )
            .await
            {
                Ok(caller) => Ok(Some(VerifiedCaller::Person(caller).library_caller())),
                Err(error) => map_verification_refusal(error),
            }
        })
    }
}
