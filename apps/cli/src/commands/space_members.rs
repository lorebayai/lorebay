use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::Space;
use crate::args::MemberCommand;
use crate::credentials::Store;
use crate::error::Result;
use crate::http::Http;
use crate::output::{Outcome, Table};

use super::{Listing, list_page};

pub(super) async fn run(command: MemberCommand, store: &Store) -> Result<Outcome> {
    match command {
        MemberCommand::Add {
            space,
            username,
            role,
        } => add(store, &space, &username, role.as_str()).await,
        MemberCommand::List { space, page } => {
            let space = Space::resolve(store, &space, "member")?;
            list_page(
                &space.store,
                page,
                Listing::builder()
                    .path(space.path(&[SPACE_MEMBERS])?)
                    .command(format!("member list --space {}", space.argument()))
                    .columns(COLUMNS.to_vec())
                    .fields(FIELDS.to_vec())
                    .build(),
            )
            .await
        }
        MemberCommand::Remove { space, username } => remove(store, &space, &username).await,
        MemberCommand::SetRole {
            space,
            username,
            role,
        } => set_role(store, &space, &username, role.as_str()).await,
    }
}

const COLUMNS: [&str; 4] = ["Type", "Username", "Agent name", "Role"];
const FIELDS: [&str; 4] = ["type", "username", "agent_name", "role"];
const SPACE_MEMBERS: &str = "members";

async fn add(store: &Store, space: &str, username: &str, role: &str) -> Result<Outcome> {
    let space = Space::resolve(store, space, "member")?;
    let body = Http::new()?
        .authorized(
            &space.store,
            Method::POST,
            &space.path(&[SPACE_MEMBERS])?,
            Some(&json!({"person": username, "role": role})),
        )
        .await?;
    Ok(space_member_output(body))
}

async fn remove(store: &Store, space: &str, username: &str) -> Result<Outcome> {
    let space = Space::resolve(store, space, "member")?;
    Http::new()?
        .authorized(
            &space.store,
            Method::DELETE,
            &space.path(&[SPACE_MEMBERS, username])?,
            None,
        )
        .await?;
    Ok(Outcome::completion("Member removed."))
}

async fn set_role(store: &Store, space: &str, username: &str, role: &str) -> Result<Outcome> {
    let space = Space::resolve(store, space, "member")?;
    let body = Http::new()?
        .authorized(
            &space.store,
            Method::PATCH,
            &space.path(&[SPACE_MEMBERS, username])?,
            Some(&json!({"role": role})),
        )
        .await?;
    Ok(space_member_output(body))
}

fn space_member_output(body: Value) -> Outcome {
    let row = FIELDS
        .iter()
        .map(|field| body[field].as_str().unwrap_or_default().to_owned())
        .collect();
    Outcome::new(
        body,
        Table::builder()
            .columns(COLUMNS.to_vec())
            .rows(vec![row])
            .build(),
    )
}
