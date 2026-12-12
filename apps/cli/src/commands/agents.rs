use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::{self, Space};
use crate::args::AgentCommand;
use crate::constants::{AGENT_GROUP, CLI_CONNECTION, NAMESPACES};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Field, Fields, Outcome};

use super::{Listing, api_path, list_page};

pub(super) async fn run(command: AgentCommand, store: &Store) -> Result<Outcome> {
    match command {
        AgentCommand::Decline { agent, space } => decide(store, &agent, &space, false).await,
        AgentCommand::Disconnect { agent, yes } => disconnect(store, "agents", &agent, yes).await,
        AgentCommand::DisconnectSignIn { sign_in, yes } => {
            disconnect(store, "sign-ins", &sign_in, yes).await
        }
        AgentCommand::List(page) => {
            let session = addressing::resolve_sign_in(store, AGENT_GROUP)?;
            list_page(
                &session,
                page,
                Listing::builder()
                    .path(api_path(&[
                        NAMESPACES,
                        &session.sign_in.namespace,
                        "agents",
                    ])?)
                    .command(format!(
                        "agent list --namespace {}",
                        output::shell_word(&session.sign_in.namespace)
                    ))
                    .columns(vec!["ID", "Name", "State"])
                    .fields(vec!["id", "name", "state"])
                    .build(),
            )
            .await
        }
        AgentCommand::Ok { agent, space } => decide(store, &agent, &space, true).await,
        AgentCommand::Remove { agent, space, yes } => remove(store, &agent, &space, yes).await,
        AgentCommand::Show { agent } => {
            let session = addressing::resolve_sign_in(store, AGENT_GROUP)?;
            let body = Http::new()?
                .authorized(
                    &session,
                    Method::GET,
                    &api_path(&[NAMESPACES, &session.sign_in.namespace, "agents", &agent])?,
                    None,
                )
                .await?;
            Ok(agent_output(body))
        }
    }
}

async fn disconnect(store: &Store, collection: &str, id: &str, yes: bool) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, AGENT_GROUP)?;
    let path = api_path(&[
        NAMESPACES,
        &session.sign_in.namespace,
        collection,
        id,
        "disconnect",
    ])?;
    control(&session, Method::POST, &path, yes).await
}

async fn remove(store: &Store, agent: &str, space: &str, yes: bool) -> Result<Outcome> {
    let space = Space::resolve(store, space, AGENT_GROUP)?;
    control(
        &space.session,
        Method::DELETE,
        &space.path(&["agents", agent])?,
        yes,
    )
    .await
}

async fn control(session: &Session, method: Method, path: &str, yes: bool) -> Result<Outcome> {
    let http = Http::new()?;
    if !yes {
        let preview = http
            .authorized(
                session,
                method.clone(),
                path,
                Some(&json!({"confirm":false})),
            )
            .await?;
        output::confirm("Confirm agent control", &control_description(&preview))?;
    }
    let body = http
        .authorized(session, method, path, Some(&json!({"confirm":true})))
        .await?;
    let text = control_description(&body);
    Ok(Outcome::new(
        body,
        Fields::builder()
            .values(vec![Field::Multiline("Changed", text)])
            .build(),
    ))
}

fn control_description(body: &Value) -> String {
    let agents = body["agents"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| body.get("agent").cloned().into_iter().collect());
    let names = agents
        .iter()
        .map(|agent| {
            format!(
                "{} ({})",
                agent["name"].as_str().unwrap_or_default(),
                agent["id"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut description = format!("Agents: {names}");
    if let Some(effects) = body.get("effects").filter(|value| value.is_object()) {
        description.push_str(&format!("\nWorking tasks canceled: {}\nPlanned assignments released: {}\nRequests withdrawn: {}",effects["working_tasks"],effects["planned_assignments"],effects["requests"]));
    }
    if let Some(connections) = body["connections"].as_array() {
        description.push_str(&format!(
            "\nConnections: {}",
            connections
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    description
}

async fn decide(store: &Store, agent: &str, space: &str, approve: bool) -> Result<Outcome> {
    let space = Space::resolve(store, space, AGENT_GROUP)?;
    let http = Http::new()?;
    let id = if Uuid::parse_str(&space.slug).is_ok() {
        space.slug.clone()
    } else {
        let body = http
            .authorized(&space.session, Method::GET, &space.path(&[])?, None)
            .await?;
        body["id"]
            .as_str()
            .ok_or_else(|| Failure::local(CLI_CONNECTION, "The server returned no space ID."))?
            .to_owned()
    };
    let path = api_path(&[
        NAMESPACES,
        &space.session.sign_in.namespace,
        "agents",
        agent,
        if approve { "ok" } else { "decline" },
    ])?;
    let body = http
        .authorized(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"space":id})),
        )
        .await?;
    let fields = Fields::builder()
        .values(vec![
            Field::SingleLine("State", body["state"].as_str().unwrap_or_default().into()),
            Field::Multiline("Waiting on", body["waiting_on"].to_string()),
        ])
        .build();
    Ok(Outcome::new(body, fields))
}

fn agent_output(body: Value) -> Outcome {
    let fields = Fields::builder()
        .values(vec![
            Field::SingleLine("ID", body["id"].as_str().unwrap_or_default().into()),
            Field::SingleLine("Name", body["name"].as_str().unwrap_or_default().into()),
            Field::SingleLine("State", body["state"].as_str().unwrap_or_default().into()),
            Field::Multiline("Connections", connection_lines(&body["sign_ins"])),
        ])
        .build();
    Outcome::new(body, fields)
}

fn connection_lines(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|connection| {
            let fields = [
                ("ID", connection["id"].as_str().unwrap_or_default()),
                (
                    "Tool",
                    connection["tool"]["name"].as_str().unwrap_or_default(),
                ),
                (
                    "Version",
                    connection["tool"]["version"].as_str().unwrap_or_default(),
                ),
                (
                    "Vendor",
                    connection["vendor"]["name"].as_str().unwrap_or_default(),
                ),
                (
                    "Vendor strength",
                    connection["vendor"]["strength"]
                        .as_str()
                        .unwrap_or_default(),
                ),
                ("State", connection["state"].as_str().unwrap_or_default()),
                (
                    "Created",
                    connection["created_at"].as_str().unwrap_or_default(),
                ),
                (
                    "First use",
                    connection["first_used_at"].as_str().unwrap_or_default(),
                ),
                (
                    "Last use",
                    connection["last_used_at"].as_str().unwrap_or_default(),
                ),
            ];
            let mut lines = fields
                .iter()
                .map(|(label, value)| format!("{label}: {value}"))
                .collect::<Vec<_>>();
            lines.push(format!(
                "Posting: {} (set by {})",
                connection["posts"],
                connection["posts_set_by"].as_str().unwrap_or_default()
            ));
            if let Some(ending) = connection.get("ending").filter(|value| value.is_object()) {
                lines.push(format!(
                    "Ended: {} by {}, {}",
                    ending["at"], ending["actor"], ending["reason"]
                ));
            }
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
