//! The configured Server admins of a server that keeps its accounts in its database.

use std::collections::BTreeMap;
use std::io::{self, Write as _};

use anyhow::{Context, Result};
use lorebay_auth::{
    AuthState, UsersFileAccountMap, give_server_admin_link, join_server_admins, setup_link_address,
};
use lorebay_database::Database;
use lorebay_types::{Bases, Secret};
use sea_orm::Set;
use sea_orm::prelude::DateTimeUtc;

use crate::ServerConfig;
use crate::entity::server_reset::ActiveModel;
use crate::repository::ServerResetRepository;

/// A reset the configuration no longer asks for is forgotten, so asking again resets once more.
pub(crate) async fn forget_withdrawn_resets(database: &Database, resets: &[String]) -> Result<()> {
    database
        .write(async |transaction| {
            ServerResetRepository::builder()
                .connection(transaction)
                .build()
                .delete_unlisted(resets)
                .await
        })
        .await
        .context("could not delete withdrawn resets from server_reset")
}

/// Makes each configured Server admin an org admin and prints a setup link to each who needs one.
pub(crate) async fn set_up(
    state: &AuthState,
    config: &ServerConfig,
    map: &dyn UsersFileAccountMap,
    org_tenant_id: &str,
) -> Result<()> {
    let admins: BTreeMap<String, String> = config
        .server_admins
        .iter()
        .map(|admin| (admin.username.clone(), admin.name.clone()))
        .collect();
    let accounts = join_server_admins(state, org_tenant_id, &admins, map).await?;
    // One write each, so a start that stops keeps the links it has given.
    for (username, name) in admins {
        let account = *accounts.get(&username).context("missing admin account")?;
        let listed = config.resets.contains(&username);
        let now = DateTimeUtc::from(state.clock.now()).fixed_offset();
        let reset = ActiveModel {
            username: Set(username.clone()),
            created_at: Set(now),
        };
        let code = give_server_admin_link(state, org_tenant_id, account, async |transaction| {
            if !listed {
                return Ok(false);
            }
            let resets = ServerResetRepository::builder()
                .connection(transaction)
                .build();
            Ok(resets.insert_if_absent(reset).await?)
        })
        .await
        .with_context(|| format!("could not give Server admin {name} ({username}) a setup link"))?;
        if let Some(code) = code {
            print_link(&state.bases, &name, &username, &code)?;
        }
    }
    Ok(())
}

/// The link is a secret: it goes to standard output once, and never through the log.
fn print_link(bases: &Bases, name: &str, username: &str, code: &Secret<String>) -> Result<()> {
    let address = setup_link_address(bases, code);
    writeln!(
        io::stdout().lock(),
        "Setup link for Server admin {name} ({username}): {address}"
    )
    .context("could not print a setup link")
}
