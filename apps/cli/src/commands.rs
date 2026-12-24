use crate::agent_shell;
use crate::args::{Command, OutputMode};
use crate::constants::FEATURE_UNSUPPORTED;
use crate::credentials::{Credential, Session, Store};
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
mod goals;
mod knowledge;
mod knowledge_proposals;
mod knowledge_rules;
mod logout;
mod namespaces;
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
mod status;
mod tasks;
mod users;

pub(super) use pages::{
    Listing, api_path, display_field, display_value, list_page, list_page_with_total, next_page,
    page_outcome, read_page, shown_of_total,
};

#[derive(Clone, Debug)]
pub(super) struct AgentReader {
    is_agent: bool,
    person_id: Option<String>,
}

impl AgentReader {
    pub(super) fn from_session(session: &Session) -> Self {
        match &session.sign_in.credential {
            Credential::Agent(_) => Self {
                is_agent: true,
                person_id: None,
            },
            Credential::Person(sign_in) => Self {
                is_agent: false,
                person_id: sign_in.person_id.clone(),
            },
        }
    }

    pub(super) fn name(
        &self,
        agent: &str,
        sponsor_id: Option<&str>,
        sponsor_name: Option<&str>,
    ) -> String {
        if self.is_agent {
            return agent.to_owned();
        }
        let Some(person) = sponsor_name.filter(|name| !name.is_empty()) else {
            return agent.to_owned();
        };
        if sponsor_id.is_some() && sponsor_id == self.person_id.as_deref() {
            return agent.to_owned();
        }
        let prefix = format!("{person}'s ");
        if agent.starts_with(&prefix) {
            return agent.to_owned();
        }
        format!("{person}'s {agent}")
    }
}

pub(crate) async fn run(
    command: Command,
    namespace: Option<String>,
    json: bool,
    matches: &clap::ArgMatches,
) -> Result<Outcome> {
    let agent = agent_shell::from_environment().await?;
    let mut store = Store::from_environment()?;
    store.namespace = namespace;
    store.agent = agent;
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
        Command::Goal { command } => goals::run(command, &store, mode, matches).await,
        Command::Knowledge { command } => knowledge::run(command, &store).await,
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
            http::logout(&store).await?;
            Ok(Outcome::completion("Signed out."))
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

#[cfg(test)]
mod tests {
    use super::AgentReader;

    #[test]
    fn agent_reader_names_agents_without_doubling() {
        let sam = AgentReader {
            is_agent: false,
            person_id: Some("sam-id".into()),
        };
        assert_eq!(sam.name("Harbor", Some("sam-id"), Some("Sam")), "Harbor");
        assert_eq!(
            sam.name("Harbor", Some("dana-id"), Some("Dana")),
            "Dana's Harbor"
        );
        assert_eq!(
            sam.name("Dana's Harbor", Some("dana-id"), Some("Dana")),
            "Dana's Harbor"
        );
        assert_eq!(sam.name("Harbor", None, Some("Dana")), "Dana's Harbor");
        let agent = AgentReader {
            is_agent: true,
            person_id: None,
        };
        assert_eq!(agent.name("Harbor", Some("sam-id"), Some("Sam")), "Harbor");
        assert_eq!(
            agent.name("Dana's Harbor", Some("dana-id"), Some("Dana")),
            "Dana's Harbor"
        );
    }
}
