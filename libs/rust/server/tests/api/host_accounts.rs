use std::sync::Arc;
use std::sync::mpsc::channel;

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

const LINKED: &str = "linked@example.com";

struct HostPolicy;

impl SignUpPolicy for HostPolicy {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder().mode(SignUpMode::Open).build()
    }

    fn may_sign_up<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            ensure!(ask.address != LINKED, "asked about a linked identity");
            Ok(ask.address != "refused@example.com")
        })
    }
}

#[tokio::test]
async fn host_sign_up_policy_decides_every_sign_up_path() -> Result<()> {
    let mut fixture = Fixture::new().await;
    fixture.config.identity.sign_up = SignUpMode::Open;
    let outside = |address: &str| {
        OutsideAccount::builder()
            .issuer("https://id.example.com")
            .subject(address)
            .email(Some(address.to_owned()))
            .email_verified(true)
            .build()
    };
    let configured = Server::builder(fixture.config.clone());
    let host = Server::builder(fixture.config.clone()).sign_up_policy(Arc::new(HostPolicy));
    let (send, inbound) = channel();
    for builder in [configured, host] {
        let send = send.clone();
        let bind =
            move |app: &AppState| Ok(send.send(AccountInbound::new(AuthState::from_ref(app)))?);
        drop(builder.initialize(bind).build().await?);
    }
    let (configured, host) = (inbound.recv()?, inbound.recv()?);
    let linked = configured.ensure_account(outside(LINKED)).await?;
    for (inbound, refusal) in [(host, Err("sign_up.not_allowed")), (configured, Ok(()))] {
        assert_eq!(inbound.ensure_account(outside(LINKED)).await?, linked);
        for (address, expected) in [
            (" Refused@Example.COM ", refusal),
            ("other@example.com", Ok(())),
        ] {
            let asked = inbound.get_sign_up_policy(address, None).await;
            let made = inbound.ensure_account(outside(address)).await.map(drop);
            for answer in [asked, made] {
                assert_eq!(answer.map_err(|error| error.code()), expected, "{address}");
            }
        }
    }
    fixture.close().await;
    Ok(())
}
