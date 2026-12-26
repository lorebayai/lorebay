use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use lorebay_core::{WriteOperation, WriteScope};
use lorebay_types::Clock;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Query};
use uuid::Uuid;

use super::helpers::{AuthHarness, aligned_now, with_database};
use super::tokens::run_cleanup;

#[tokio::test]
async fn expired_recovery_links_commit_each_row_through_host_adapter() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::with_people(db, &["alice", "bob", "carol"]).await?;
        let now = aligned_now()?;
        harness.clock.set(now);
        let accounts = seed_recovery_links(&harness).await?;
        harness.take_records();
        run_cleanup(&harness.state).await?;
        let records = harness.take_records();
        assert_eq!(records.len(), 2);
        let removed: Vec<_> = records.iter().flatten().collect();
        assert_eq!(removed.len(), 2);
        let owners: BTreeSet<_> = removed
            .iter()
            .map(|record| record.refs[0].record.as_ref().unwrap().id)
            .collect();
        assert_eq!(owners, accounts[..2].iter().copied().collect());
        for record in removed {
            assert_eq!(record.operation, WriteOperation::DeleteExpiredAccountLinks);
            let row = record.refs[0].record.as_ref().unwrap();
            assert_eq!(row.kind, "account_link");
            assert_eq!(record.scope, WriteScope::Account(row.id.to_string()));
        }
        run_cleanup(&harness.state).await?;
        assert!(harness.take_records().is_empty());
        harness.clock.set(now + Duration::from_secs(120));
        run_cleanup(&harness.state).await?;
        let records = harness.take_records();
        let removed: Vec<_> = records.iter().flatten().collect();
        assert_eq!(removed.len(), 1);
        assert_eq!(
            removed[0].scope,
            WriteScope::Account(accounts[2].to_string())
        );
        Ok(())
    })
    .await
}

async fn seed_recovery_links(harness: &AuthHarness) -> Result<Vec<Uuid>> {
    let mut accounts = Vec::new();
    let now = harness.clock.now();
    for (index, name) in ["alice", "bob", "carol"].iter().enumerate() {
        let personal = harness.personal_tenant(name).await?;
        let account = harness.account_id_from_records(&personal.id)?;
        accounts.push(account);
        let expires = if index < 2 {
            now - Duration::from_secs(60)
        } else {
            now + Duration::from_secs(60)
        };
        let tx = harness.state.database.begin_write().await?;
        tx.execute(
            Query::insert()
                .into_table(Alias::new("account_link"))
                .columns(
                    [
                        "account_id",
                        "purpose",
                        "code_hash",
                        "expires_at",
                        "created_at",
                        "updated_at",
                    ]
                    .map(Alias::new),
                )
                .values_panic([
                    account.into(),
                    "recovery".into(),
                    format!("recovery-{index}").into(),
                    DateTime::<Utc>::from(expires).fixed_offset().into(),
                    DateTime::<Utc>::from(now).fixed_offset().into(),
                    DateTime::<Utc>::from(now).fixed_offset().into(),
                ]),
        )
        .await?;
        harness.state.database.commit_write(tx).await?;
    }
    Ok(accounts)
}
