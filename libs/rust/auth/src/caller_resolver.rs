use std::sync::Arc;

use anyhow::{Context, Result};
use axum::http::HeaderMap;
use futures_util::future::BoxFuture;
use lorebay_core::{Caller, CallerResolver};
use lorebay_types::{Parts, Surface};
use sea_orm::DatabaseConnection;

use crate::caller::bearer;
use crate::domain::access::{AccessError, verify_agent};
use crate::domain::person_sign_in::{self, LoginError};
use crate::domain::token::TokenKind;
use crate::{Identity, VerifiedCaller};

// TODO(#348): replace the per-surface sign-in rule with the token audience check.
pub fn caller_resolver(parts: &Parts, surface: Surface) -> Result<Arc<dyn CallerResolver>> {
    Ok(Arc::new(SignInResolver {
        database: parts
            .get::<DatabaseConnection>()
            .context("missing DatabaseConnection")?,
        identity: parts.get::<Arc<Identity>>().context("missing Identity")?,
        surface,
    }))
}

struct SignInResolver {
    database: DatabaseConnection,
    identity: Arc<Identity>,
    surface: Surface,
}

impl CallerResolver for SignInResolver {
    fn resolve<'a>(&'a self, headers: &'a HeaderMap) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async move {
            let Some(value) = bearer(headers) else {
                return Ok(None);
            };
            let Ok(claims) = self.identity.signer.verify(value) else {
                return Ok(None);
            };
            if self.surface == Surface("mcp") || claims.kind == TokenKind::AgentSignIn {
                return match verify_agent(&self.database, claims).await {
                    Ok(caller) => {
                        tracing::debug!(account_id = %caller.account_id, agent_sign_in_id = %caller.agent_sign_in_id,
                            "authenticated MCP caller");
                        Ok(Some(VerifiedCaller::Agent(caller).library_caller()))
                    }
                    Err(AccessError::Unauthorized) => Ok(None),
                    Err(error) => Err(error.into()),
                };
            }
            match person_sign_in::verify(&self.database, claims).await {
                Ok(caller) => Ok(Some(VerifiedCaller::Person(caller).library_caller())),
                Err(LoginError::Unauthorized) => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
    }
}
