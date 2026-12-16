use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Result, ensure};
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AuthState, OutsideAccount, SignUpAsk, SignUpCapabilities, SignUpMode,
    SignUpPolicy,
};
use lorebay_server::{AppState, Server};
use sea_orm::DatabaseTransaction;

use crate::helpers::Fixture;

const ALICE: &str = "alice@example.com";
const REFUSED: &str = "refused@example.com";

#[derive(Default)]
struct RefusedAddresses(Mutex<Vec<&'static str>>);

impl SignUpPolicy for RefusedAddresses {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder().mode(SignUpMode::Open).build()
    }

    fn may_sign_up<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let refused = self.0.lock().unwrap().contains(&ask.address.as_str());
            ensure!(!refused || ask.address != ALICE, "asked about an account");
            Ok(!refused)
        })
    }
}

fn capture(state: &Arc<OnceLock<AuthState>>) -> impl FnOnce(&AppState) -> Result<()> + use<> {
    let captured = state.clone();
    move |state| {
        captured.set(AuthState::from_ref(state)).unwrap();
        Ok(())
    }
}

fn outside(address: &str) -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://id.example.com")
        .subject(address)
        .email(Some(address.to_owned()))
        .email_verified(true)
        .build()
}

#[tokio::test]
async fn host_sign_up_policy_decides_every_sign_up_path() -> Result<()> {
    for (host_policy, refusal) in [(true, Err("sign_up.not_allowed")), (false, Ok(()))] {
        let mut fixture = Fixture::new().await;
        fixture.config.identity.sign_up = SignUpMode::Open;
        let (policy, state) = (Arc::new(RefusedAddresses::default()), Arc::default());
        let mut builder = Server::builder(fixture.config.clone()).initialize(capture(&state));
        if host_policy {
            builder = builder.sign_up_policy(policy.clone());
        }
        let _router = builder.build().await?;
        let inbound = AccountInbound::new(state.get().unwrap().clone());
        let alice = inbound.ensure_account(outside(ALICE)).await?;
        policy.0.lock().unwrap().extend([ALICE, REFUSED]);
        assert_eq!(inbound.ensure_account(outside(ALICE)).await?, alice);
        for (address, expected) in [(REFUSED, refusal), ("other@example.com", Ok(()))] {
            let typed = format!(" {} ", address.replace("example.com", "Example.COM"));
            let asked = inbound.get_sign_up_policy(&typed, None).await;
            assert_eq!(asked.map_err(|error| error.code()), expected, "{address}");
            let made = inbound.ensure_account(outside(address)).await.map(drop);
            assert_eq!(made.map_err(|error| error.code()), expected, "{address}");
        }
        fixture.close().await;
    }
    Ok(())
}
