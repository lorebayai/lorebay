use reqwest::Method;

use crate::constants::{AGENT_GROUP, CLIENT_ID_FIELD, FEATURE_UNSUPPORTED, NAMESPACES};

use crate::addressing;
use crate::args::{AgentCommand, Command, Page};
use crate::credentials::Store;
use crate::device;
use crate::error::{Failure, Result};
use crate::http::{self, Http};
use crate::output::{self, Outcome};

mod agent_files;
mod content;
mod deletion;
mod knowledge;
mod pages;
mod person_requests;
mod space_members;
mod spaces;
mod tasks;
mod users;

pub(super) use deletion::delete;
pub(super) use pages::{Listing, api_path, display_field, display_value, list_page};

pub(crate) async fn run(command: Command, namespace: Option<String>) -> Result<Outcome> {
    let mut store = Store::from_environment()?;
    store.namespace = namespace;
    match command {
        Command::AgentFile { command } => agent_files::run(command, &store).await,
        Command::Knowledge { command } => knowledge::run(command, &store).await,
        Command::Login {
            server,
            no_browser,
            device: _,
        } => {
            device::login(&store, &server, no_browser).await?;
            Ok(Outcome::completion("Signed in."))
        }
        Command::Member { command } => space_members::run(command, &store).await,
        Command::PersonRequest { command } => person_requests::run(command, &store).await,
        Command::Space { command } => spaces::run(command, &store).await,
        Command::Task { command } => tasks::run(command, &store).await,
        Command::Unsupported(arguments) => Err(unsupported(&arguments)),
        Command::User { command } => users::run(command, &store).await,
        Command::Logout => {
            http::logout(&store).await?;
            Ok(Outcome::completion("Signed out."))
        }
        Command::Agent {
            command: AgentCommand::List(page),
        } => list(&store, page).await,
        Command::Agent {
            command: AgentCommand::Revoke { name, yes },
        } => {
            let session = addressing::resolve_sign_in(&store, AGENT_GROUP)?;
            let namespace = &session.sign_in.namespace;
            let path = api_path(&[NAMESPACES, namespace, AGENTS, &name, "disconnect"])?;
            if !yes {
                output::confirm("Revoke agent", &name)?;
            }
            Http::new()?
                .authorized(&session, Method::POST, &path, None)
                .await?;
            Ok(Outcome::completion("Agent revoked."))
        }
    }
}

pub(crate) fn unsupported(arguments: &[String]) -> Failure {
    let group = arguments.first().map_or("", String::as_str);
    Failure::local(
        FEATURE_UNSUPPORTED,
        format!("This Lorebay server doesn't support `{group}`."),
    )
}

const AGENTS: &str = "agents";

async fn list(store: &Store, page: Page) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, AGENT_GROUP)?;
    let namespace = &session.sign_in.namespace;
    list_page(
        &session,
        page,
        Listing::builder()
            .path(api_path(&[NAMESPACES, namespace, AGENTS])?)
            .command(format!(
                "agent list --namespace {}",
                output::shell_word(namespace)
            ))
            .columns(vec!["Name", "Client ID", "Created at"])
            .fields(vec!["name", CLIENT_ID_FIELD, "created_at"])
            .build(),
    )
    .await
}
