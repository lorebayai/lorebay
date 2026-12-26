use serde_json::json;

use crate::agent_shell;
use crate::args::{Command, OutputMode};
use crate::constants::{DETAIL, FEATURE_UNSUPPORTED};
use crate::credentials::Store;
use crate::device;
use crate::error::{Failure, Result};
use crate::http;
use crate::output::Outcome;

mod agent_files;
mod agents;
mod audit;
mod comments;
mod content;
mod context;
mod exports;
mod feed;
mod goals;
mod knowledge;
mod knowledge_proposals;
mod knowledge_rules;
mod logout;
mod namespaces;
mod not_me;
mod open;
mod pages;
mod person_add;
mod person_remove;
mod person_requests;
mod pins;
mod profile;
mod records;
mod request_words;
mod search;
mod space_members;
mod space_use;
mod spaces;
mod spend;
mod status;
mod tasks;
mod users;

pub(super) use pages::{
    Listing, api_path, display_field, display_time, display_value, format_age, list_page,
    list_page_with_total, next_page, page_outcome, read_page, shown_of_total,
};

pub(crate) async fn run(
    command: Command,
    namespace: Option<String>,
    json: bool,
    matches: &clap::ArgMatches,
) -> Result<Outcome> {
    let mut store = Store::from_environment()?;
    (store.namespace, store.agent) = (namespace, agent_shell::from_environment().await?);
    let mode = if json {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    match command {
        Command::Audit { command } => audit::run(command, &store, json).await,
        Command::Comment { command } => comments::run(command, &store, mode).await,
        Command::AgentFile { command } => agent_files::run(command, &store).await,
        Command::Context { command } => context::run(command, &store, mode).await,
        Command::Export { space, to, .. } => {
            exports::run(&store, space.as_deref(), &to, mode).await
        }
        Command::Feed { command } => feed::run(command, &store).await,
        Command::Goal { command } => goals::run(command, &store, mode, matches).await,
        Command::Knowledge { command } => knowledge::run(command, &store, mode).await,
        Command::Login {
            server,
            no_browser,
            device: _,
        } => {
            if let Some(agent) = &store.agent {
                return agent_shell::refuse_login(&store, agent).await;
            }
            device::login(&store, server, no_browser).await
        }
        Command::Member { command } => space_members::run(command, &store, mode).await,
        Command::Namespace { command } => namespaces::run(command, &store).await,
        Command::Open { link, space } => open::run(&store, &link, space.as_deref()).await,
        Command::PersonRequest { command } => person_requests::run(command, &store, mode).await,
        Command::Pin { command } => pins::run(command, &store, mode).await,
        Command::Profile { command } => profile::run(command, &store).await,
        Command::Search { words, space } => search::run(&store, &words, space.as_deref()).await,
        Command::Server { command } => users::server(command, &store).await,
        Command::Space { command } => spaces::run(command, &store, mode).await,
        Command::Status => status::run(&store).await,
        Command::Task { command } => tasks::run(command, &store, mode).await,
        Command::Unsupported(arguments) => Err(unsupported(&arguments)),
        Command::Person { command } => users::run(command, &store, mode).await,
        Command::Logout { device } => {
            if let Some(agent) = &store.agent {
                return agent_shell::refuse_person_only(&store, agent, "logout", None).await;
            }
            if let Some(device) = device {
                return logout::other_device(&store, &device).await;
            }
            Ok(match http::logout(&store).await? {
                None => Outcome::completion("Signed out."),
                Some(slug) => {
                    let detail = format!("Signed out. {}", http::now_current(&slug));
                    Outcome::sentence(json!({(DETAIL): detail}), detail)
                }
            })
        }
        Command::Agent { command } => agents::run(command, &store, mode).await,
    }
}

pub(crate) fn unsupported(arguments: &[String]) -> Failure {
    let group = arguments.first().map_or("", String::as_str);
    Failure::local(
        FEATURE_UNSUPPORTED,
        format!("This Lorebay server doesn't support `{group}`."),
    )
}
