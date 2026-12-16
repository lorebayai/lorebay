use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_auth::{AuthState, account_is_live};
use lorebay_core::{Caller, Scope, check_live_scopes};

use typed_builder::TypedBuilder;

use crate::ScopeCheck;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LiveScopeCheck {
    pub(crate) auth: AuthState,
    pub(crate) caller: Caller,
}

impl ScopeCheck for LiveScopeCheck {
    fn check<'a>(&'a self, scopes: &'a [Scope]) -> BoxFuture<'a, Result<Vec<bool>>> {
        Box::pin(async move {
            let mut allowed = if scopes
                .iter()
                .all(|scope| matches!(scope, Scope::Account { .. }))
            {
                vec![false; scopes.len()]
            } else {
                check_live_scopes(&self.auth.library, &self.caller, scopes).await?
            };
            for (index, scope) in scopes.iter().enumerate() {
                if let Scope::Account { account_id } = scope {
                    allowed[index] = account_is_live(&self.auth, *account_id).await?;
                }
            }
            Ok(allowed)
        })
    }
}
