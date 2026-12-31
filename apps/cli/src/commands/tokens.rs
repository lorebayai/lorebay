use reqwest::Method;
use serde_json::json;

use crate::addressing::{Space, resolve_sign_in_for_surface};
use crate::args::{Page, TokenCommand};
use crate::constants::NAMESPACES;
use crate::credentials::Store;
use crate::error::Result;
use crate::http::{Http, required_text};
use crate::output::Outcome;

use super::pages::{Listing, api_path, page_outcome, read_page};

pub(super) async fn run(command: TokenCommand, store: &Store) -> Result<Outcome> {
    match command {
        TokenCommand::Create {
            name,
            space,
            can,
            expires,
        } => create(store, &name, space.as_deref(), &can, &expires).await,
        TokenCommand::List(page) => list(store, &page).await,
        TokenCommand::Revoke { token } => {
            let session = resolve_sign_in_for_surface(store, "token", "tokens").await?;
            let path = api_path(&[
                NAMESPACES,
                &session.sign_in.namespace,
                "tokens",
                &token,
                "revoke",
            ])?;
            let body = Http::for_session(&session)?
                .authorized_input(
                    &session,
                    (Method::POST, &path),
                    Some(&json!({})),
                    Some(&token),
                )
                .await?;
            if body["outcome"] == "waiting" {
                return Ok(Outcome::sentence(body, String::new()));
            }
            let name = required_text(&body, "name")?;
            let line = format!("Token {name} revoked.");
            Ok(Outcome::sentence(body, line))
        }
    }
}

async fn create(
    store: &Store,
    name: &str,
    space: Option<&str>,
    can: &str,
    expires: &str,
) -> Result<Outcome> {
    let session = resolve_sign_in_for_surface(store, "token", "tokens").await?;
    let (session, space) = match space {
        Some(space) => {
            let resolved = Space::resolve(store, space, "token").await?;
            (resolved.session, Some(resolved.slug))
        }
        None => (session, None),
    };
    let path = api_path(&[NAMESPACES, &session.sign_in.namespace, "tokens"])?;
    let input = json!({"name":name,"space":space,"can":can,"expires":expires});
    let body = Http::for_session(&session)?
        .authorized_input(&session, (Method::POST, &path), Some(&input), Some(name))
        .await?;
    if body["outcome"] == "waiting" && body["reason"].is_null() {
        return Ok(Outcome::sentence(body, String::new()));
    }
    let mut human = match body["secret"].as_str() {
        Some(secret) => format!(
            "{secret}\nLOREBAY_TOKEN={secret}\nLOREBAY_SERVER={}",
            session.sign_in.bases.api
        ),
        None => {
            format!("Token {name} already exists. Its secret is shown only when it is created.")
        }
    };
    if body["outcome"] == "waiting" {
        let reason = required_text(&body, "reason")?;
        human.push_str(&format!("\nToken {name} {reason}."));
    }
    Ok(Outcome::text(body, human))
}

async fn list(store: &Store, page: &Page) -> Result<Outcome> {
    let session = resolve_sign_in_for_surface(store, "token", "tokens").await?;
    let listing = Listing::builder()
        .path(api_path(&[
            NAMESPACES,
            &session.sign_in.namespace,
            "tokens",
        ])?)
        .command("token list")
        .columns(vec!["Name", "Device", "Can", "Expires", "Reason"])
        .fields(vec!["name", "device", "can", "expires_at", "reason"])
        .build();
    let body = read_page(&session, page, &listing).await?;
    Ok(page_outcome(&listing, &body)?.with_human_footer(
        "Agents don't use personal tokens; each agent signs in as itself.".into(),
    ))
}
