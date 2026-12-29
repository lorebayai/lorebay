use std::future::ready;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_auth::{SignUpAsk, SignUpCapabilities, SignUpPolicy};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, OrgRole, Refusal,
    RefusalKind, TenantKind, WriteOperation, space_of_target,
};
use lorebay_messages::message;
use sea_orm::DatabaseTransaction;

use crate::kinds::messages;
use crate::routes::verbatim;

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
            if call.operation == CallOperation::Write(WriteOperation::DeleteTenant)
                && call.caller.tenant_kind == TenantKind::Org
                && call.caller.org_role != Some(OrgRole::Admin)
            {
                return Ok(Allowance::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("ref.admin_only")
                        .sentence(verbatim("Only an org admin can delete this org."))
                        .build(),
                ));
            }
            if matches!(call.operation, CallOperation::Write(_))
                && let Some(space) = space_of_target(transaction, call.caller, call.target).await?
                && space.name.starts_with("Frozen ")
            {
                return Ok(Allowance::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code("ref.space_frozen")
                        .sentence(message!(messages, "ref-space-frozen"))
                        .build(),
                ));
            }
            Ok(Allowance::Allowed)
        })
    }
}
