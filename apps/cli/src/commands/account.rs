use reqwest::Method;

use crate::addressing;
use crate::agent_shell;
use crate::args::AccountCommand;
use crate::constants::{ACCOUNT_DELETION_SURFACE, ACCOUNT_GROUP, OUTCOME, OUTCOME_WAITING};
use crate::credentials::Store;
use crate::error::Result;
use crate::http::{Http, invalid_response, on_bases};
use crate::login::launch_browser;
use crate::output::{self, Outcome};

pub(super) async fn run(command: AccountCommand, store: &Store) -> Result<Outcome> {
    match command {
        AccountCommand::Delete => delete(store).await,
    }
}

const ACCOUNT_PATH: &str = "/v1/me/account";
const SHORT_LINK: &str = "short_link";

async fn delete(store: &Store) -> Result<Outcome> {
    let session =
        addressing::resolve_sign_in_for_surface(store, ACCOUNT_GROUP, ACCOUNT_DELETION_SURFACE)
            .await?;
    if let Some(agent) = &store.agent {
        return agent_shell::refuse_person_only(
            store,
            agent,
            "account delete",
            Some("/settings/profile"),
        )
        .await;
    }
    let body = Http::for_session(&session)?
        .authorized(&session, Method::DELETE, ACCOUNT_PATH, None)
        .await?;
    if body[OUTCOME] != OUTCOME_WAITING {
        return Err(invalid_response());
    }
    let link = body[SHORT_LINK].as_str().ok_or_else(invalid_response)?;
    on_bases(&session.sign_in.bases, link)?;
    if !launch_browser(link.to_owned()).await.unwrap_or(false) {
        output::hint("Could not open a browser. Open the link shown to continue.")?;
    }
    let sentence = format!("Open this link in a browser to delete your account: {link}");
    Ok(Outcome::sentence(body, sentence))
}
