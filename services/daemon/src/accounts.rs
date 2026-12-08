use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, FixedOffset};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_auth::UsersFileAccountMap;
use sea_orm::{DatabaseTransaction, Set};
use uuid::Uuid;

use crate::entity::lorebayd_users_file_account::ActiveModel;
use crate::repository::users_file_account::UsersFileAccountRepository;

pub(crate) struct DaemonUsersFileAccounts;

impl UsersFileAccountMap for DaemonUsersFileAccounts {
    fn all<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
    ) -> BoxFuture<'a, Result<BTreeMap<String, Uuid>>> {
        async move {
            Ok(UsersFileAccountRepository::builder()
                .connection(transaction)
                .build()
                .all()
                .await?)
        }
        .boxed()
    }

    fn insert<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        name: &'a str,
        account_id: Uuid,
        created_at: DateTime<FixedOffset>,
    ) -> BoxFuture<'a, Result<()>> {
        let name = name.to_owned();
        async move {
            UsersFileAccountRepository::builder()
                .connection(transaction)
                .build()
                .insert(ActiveModel {
                    name: Set(name),
                    account_id: Set(account_id),
                    created_at: Set(created_at),
                })
                .await?;
            Ok(())
        }
        .boxed()
    }
}
