use crate::constants::FEATURE_UNSUPPORTED;

use crate::args::{Command, OutputMode};
use crate::credentials::Store;
use crate::device;
use crate::error::{Failure, Result};
use crate::http;
use crate::output::Outcome;

mod agent_files;
mod agents;
mod audit;
mod content;
mod context;
mod knowledge;
mod knowledge_proposals;
mod knowledge_rules;
mod open;
mod pages;
mod person_requests;
mod records;
mod space_members;
mod spaces;
mod tasks;
mod users;

pub(super) use pages::{
    Listing, api_path, display_field, display_value, list_page, next_page, page_outcome, read_page,
};

pub(crate) async fn run(
    command: Command,
    namespace: Option<String>,
    json: bool,
) -> Result<Outcome> {
    let mut store = Store::from_environment()?;
    store.namespace = namespace;
    match command {
        Command::Audit { command } => audit::run(command, &store, json).await,
        Command::AgentFile { command } => agent_files::run(command, &store).await,
        Command::Context { command } => {
            context::run(
                command,
                &store,
                if json {
                    OutputMode::Json
                } else {
                    OutputMode::Human
                },
            )
            .await
        }
        Command::Knowledge { command } => knowledge::run(command, &store).await,
        Command::Login {
            server,
            no_browser,
            device: _,
        } => {
            device::login(&store, &server, no_browser).await?;
            Ok(Outcome::completion("Signed in."))
        }
        Command::Member { command } => {
            space_members::run(
                command,
                &store,
                if json {
                    OutputMode::Json
                } else {
                    OutputMode::Human
                },
            )
            .await
        }
        Command::Open { link, space } => open::run(&store, &link, space.as_deref()).await,
        Command::PersonRequest { command } => person_requests::run(command, &store).await,
        Command::Space { command } => spaces::run(command, &store).await,
        Command::Task { command } => tasks::run(command, &store).await,
        Command::Unsupported(arguments) => Err(unsupported(&arguments)),
        Command::Person { command } => users::run(command, &store).await,
        Command::Logout => {
            http::logout(&store).await?;
            Ok(Outcome::completion("Signed out."))
        }
        Command::Agent { command } => agents::run(command, &store).await,
    }
}

pub(crate) fn unsupported(arguments: &[String]) -> Failure {
    let group = arguments.first().map_or("", String::as_str);
    Failure::local(
        FEATURE_UNSUPPORTED,
        format!("This Lorebay server doesn't support `{group}`."),
    )
}
