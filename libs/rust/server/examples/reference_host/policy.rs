use std::future::ready;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_auth::{SignUpAsk, SignUpCapabilities, SignUpPolicy};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, Refusal, RefusalKind,
    space_of_target,
};
use sea_orm::DatabaseTransaction;

pub struct RefCallerPolicy;

/// Wraps the configured policy to refuse new addresses that start with `held-`.
pub struct RefSignUp(pub Arc<dyn SignUpPolicy>);

impl SignUpPolicy for RefSignUp {
    fn capabilities(&self) -> SignUpCapabilities {
        self.0.capabilities()
    }

    fn may_sign_up<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        if ask.address.starts_with("held-") {
            return Box::pin(ready(Ok(false)));
        }
        self.0.may_sign_up(transaction, ask)
    }
}

impl CallerPolicy for RefCallerPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        Box::pin(async move {
            if matches!(call.operation, CallOperation::Write(_))
                && let Some(space) = space_of_target(transaction, call.caller, call.target).await?
                && space.name.starts_with("Frozen ")
            {
                return Ok(Allowance::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("ref.space_frozen")
                        .sentence("This space is frozen by host policy.")
                        .build(),
                ));
            }
            Ok(Allowance::Allowed)
        })
    }
}
