use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::Space;
use crate::args::MemberCommand;
use crate::constants::MEMBER_GROUP;
use crate::credentials::Store;
use crate::error::Result;
use crate::http::Http;
use crate::output::{Outcome, Table};

use super::{Listing, api_path, list_page};

pub(super) async fn run(command: MemberCommand, store: &Store) -> Result<Outcome> {
    match command {
        MemberCommand::Add {
            space,
            username,
            role,
        } => add(store, &space, &username, role.as_str()).await,
        MemberCommand::List { space, page } => {
            let space = Space::resolve(store, &space, MEMBER_GROUP)?;
            list_page(
                &space.session,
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
        MemberCommand::Change {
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
    let space = Space::resolve(store, space, MEMBER_GROUP)?;
    let body = Http::new()?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[SPACE_MEMBERS])?,
            Some(&json!({"person": username, "role": role})),
        )
        .await?;
    Ok(space_member_output(body))
}

async fn remove(store: &Store, space: &str, username: &str) -> Result<Outcome> {
    api_path(&[username])?;
    let space = Space::resolve(store, space, MEMBER_GROUP)?;
    let body = Http::new()?
        .authorized(
            &space.session,
            Method::DELETE,
            &space.path(&[SPACE_MEMBERS, username])?,
            None,
        )
        .await?;
    Ok(Outcome::completion_with_body(body, "Member removed."))
}

async fn set_role(store: &Store, space: &str, username: &str, role: &str) -> Result<Outcome> {
    api_path(&[username])?;
    let space = Space::resolve(store, space, MEMBER_GROUP)?;
    let body = Http::new()?
        .authorized(
            &space.session,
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
