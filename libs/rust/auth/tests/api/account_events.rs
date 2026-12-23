use std::sync::Arc;

use anyhow::Result;
use lorebay_auth::{
    AccountInbound, ConfiguredSignUp, OutsideAccount, OutsideIdentity, SignUpMode,
    account_identities_in, delete_account,
};
use lorebay_database::begin_read;

use super::helpers::{AuthHarness, wait_for_events, with_database};

#[tokio::test]
async fn ensure_account_records_account_created_once_when_first_uses_race() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let inbound = open_sign_up(&harness);
        let (first, second) = tokio::join!(
            inbound.ensure_account(outside_alice()),
            inbound.ensure_account(outside_alice()),
        );
        let account = first?;
        assert_eq!(second?, account);
        let events = wait_for_events(db.database.connection(), 1, |event| {
            event.kind == "account.created"
        })
        .await?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].account_id, Some(account));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn account_identities_read_hides_linked_identity_when_deletion_starts() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let outside = outside_alice();
        let account = open_sign_up(&harness)
            .ensure_account(outside.clone())
            .await?;
        let connection = db.database.connection();
        let identity = OutsideIdentity {
            issuer: outside.issuer,
            subject: outside.subject,
        };
        assert_eq!(
            account_identities_in(connection, account).await?,
            [identity]
        );
        delete_account(&harness.state, account).await?;
        let tx = begin_read(connection).await?;
        assert!(account_identities_in(&tx, account).await?.is_empty());
        Ok(())
    })
    .await
}

pub(super) fn open_sign_up(harness: &AuthHarness) -> AccountInbound {
    let mut state = harness.state.clone();
    state.sign_up_policy = Arc::new(ConfiguredSignUp::builder().mode(SignUpMode::Open).build());
    AccountInbound::new(state)
}

pub(super) fn outside_alice() -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://issuer.example")
        .subject("outside-alice")
        .email(Some("alice@example.test".to_owned()))
        .email_verified(true)
        .build()
}
