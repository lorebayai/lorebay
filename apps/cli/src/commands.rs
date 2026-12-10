use reqwest::Method;
use serde_json::Value;

use crate::constants::{CLI_CONNECTION, CLIENT_ID_FIELD, FEATURE_UNSUPPORTED};

use crate::args::{AgentCommand, Command, Page};
use crate::credentials::Store;
use crate::device;
use crate::error::{Failure, Result};
use crate::http::{self, Http};
use crate::output::{self, Outcome, Table};
use crate::time;

mod agent_files;
mod checkpoints;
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
        Command::Checkpoint { command } => checkpoints::run(command, &store).await,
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
            let namespace = agent_namespace(&store)?;
            let path = api_path(&["namespaces", &namespace, AGENTS, &name, "disconnect"])?;
            if !yes {
                output::confirm("Revoke agent", &name)?;
            }
            Http::new()?
                .authorized(&store, Method::POST, &path, None)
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

fn agent_namespace(store: &Store) -> Result<String> {
    let entry = store.load()?.ok_or_else(Failure::login_required)?;
    if !entry.surfaces.iter().any(|surface| surface == "web_api") {
        return Err(unsupported(&["agent".to_owned()]));
    }
    Ok(entry.namespace)
}

async fn list(store: &Store, page: Page) -> Result<Outcome> {
    let namespace = agent_namespace(store)?;
    let mut url = url::Url::parse("http://localhost")
        .map_err(|_| Failure::local(CLI_CONNECTION, "Could not construct the agents path."))?;
    url.set_path(&api_path(&["namespaces", &namespace, AGENTS])?);
    if let Some(cursor) = &page.after {
        url.query_pairs_mut().append_pair("cursor", cursor);
    }
    let body = Http::new()?
        .authorized(store, Method::GET, &url[url::Position::BeforePath..], None)
        .await?;
    let items = body["items"].as_array().ok_or_else(|| {
        Failure::local(CLI_CONNECTION, "The server returned an invalid agent list.")
    })?;
    let rows: Vec<_> = items
        .iter()
        .map(|item| {
            vec![
                text(&item["name"]),
                text(&item[CLIENT_ID_FIELD]),
                time::display(&item["created_at"]),
            ]
        })
        .collect();
    let mut outcome = Outcome::list(
        items.clone(),
        Table::builder()
            .columns(vec!["Name", "Client ID", "Created at"])
            .rows(rows)
            .build(),
    );
    outcome.next = body["next_cursor"].as_str().map(|cursor| {
        pages::next_page(
            &format!("agent list --namespace {}", output::shell_word(&namespace)),
            cursor,
        )
    });
    Ok(outcome)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}
