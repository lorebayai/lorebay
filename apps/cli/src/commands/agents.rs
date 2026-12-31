use std::collections::HashMap;
use std::io::{self, IsTerminal};

use chrono::{DateTime, Utc};
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::addressing::{self, Space};
use crate::agent_shell;
use crate::args::{AgentCommand, OutputMode, Page};
use crate::constants::{AGENT_GROUP, CODE, NAMESPACES, OUTCOME_WAITING, VALIDATION_FAILED};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, required_text};
use crate::output::{self, Field, Fields, Outcome};

use super::spaces::space_name;
use super::{
    Listing, api_path, display_field, display_time, display_value, format_age, list_page,
    list_page_with_total,
};

pub(super) async fn run(command: AgentCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        AgentCommand::AddRun { agent, space } => add_run(store, &agent, space.as_deref()).await,
        AgentCommand::Decline { agent, space } => decline(store, &agent, space.as_deref()).await,
        AgentCommand::Disconnect {
            agent,
            sponsor,
            yes,
        } => disconnect(store, "agents", &agent, sponsor, yes).await,
        AgentCommand::DisconnectSignIn { sign_in, yes } => {
            disconnect(store, "sign-ins", &sign_in, None, yes).await
        }
        AgentCommand::List(page) => {
            let session = addressing::resolve_sign_in(store, AGENT_GROUP).await?;
            list_page_with_total(
                &session,
                page,
                mode,
                Listing::builder()
                    .path(api_path(&[
                        NAMESPACES,
                        &session.sign_in.namespace,
                        "agents",
                    ])?)
                    .command(format!(
                        "agent list --namespace {}",
                        output::shell_word(&session.sign_in.slug)
                    ))
                    .columns(vec!["ID", "Name", "State", "Status"])
                    .fields(vec!["id", "name", "state", "status"])
                    .display_field(agent_field as fn(&Value, &str) -> String)
                    .build(),
            )
            .await
        }
        AgentCommand::Ok {
            agent,
            space,
            no_wait,
        } => ok(store, &agent, space.as_deref(), no_wait).await,
        AgentCommand::Remove {
            agent,
            sponsor,
            space,
            yes,
        } => remove(store, &agent, space.as_deref(), sponsor, yes).await,
        AgentCommand::SignIns {
            agent,
            sponsor,
            page,
        } => sign_ins(store, agent, sponsor, page).await,
        AgentCommand::Show { agent } => show(store, &agent).await,
    }
}

async fn show(store: &Store, agent: &str) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, AGENT_GROUP).await?;
    let body = Http::for_session(&session)?
        .authorized(
            &session,
            Method::GET,
            &api_path(&[NAMESPACES, &session.sign_in.namespace, "agents", agent])?,
            None,
        )
        .await?;
    Ok(agent_output(body))
}

async fn sign_ins(
    store: &Store,
    agent: Option<String>,
    sponsor: Option<String>,
    page: Page,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, AGENT_GROUP).await?;
    let namespace = session.sign_in.namespace.as_str();
    let slug = session.sign_in.slug.as_str();
    let mut command = format!("agent sign-ins --namespace {}", output::shell_word(slug));
    let mut segments = vec![NAMESPACES, namespace];
    let mut query = Vec::new();
    if let Some(agent) = &agent {
        segments.extend(["agents", agent]);
        command = format!(
            "agent sign-ins {} --namespace {}",
            output::shell_word(agent),
            output::shell_word(slug)
        );
    }
    segments.push("sign-ins");
    if let Some(sponsor) = sponsor {
        command.push_str(&format!(" --sponsor {}", output::shell_word(&sponsor)));
        query.push(("sponsor", sponsor));
    }
    list_page(
        &session,
        page,
        Listing::builder()
            .path(api_path(&segments)?)
            .command(command)
            .query(query)
            .columns(vec![
                "ID",
                "Tool",
                "Space",
                "State",
                "Last use",
                "Disconnects",
            ])
            .fields(vec![
                "id",
                "tool",
                "space",
                "state",
                "last_used_at",
                "disconnects_at",
            ])
            .display_field(sign_in_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

fn agent_field(item: &Value, field: &str) -> String {
    match field {
        "status" => status_words(item),
        _ => display_field(item, field),
    }
}

fn status_words(agent: &Value) -> String {
    match agent["status"].as_str().unwrap_or_default() {
        "blocked" => {
            let task = agent["status_task"]["key"].as_str().unwrap_or("a task");
            format!("Blocked by {task}")
        }
        "failed" => "Failed".to_owned(),
        "idle" => "Idle".to_owned(),
        "quiet" => quiet_words(agent),
        "waiting_on" => {
            let person = agent["waiting_on_name"].as_str().unwrap_or("someone");
            format!("Waiting on {person}")
        }
        "waiting_on_you" => "Waiting on you".to_owned(),
        "working" => "Working".to_owned(),
        other => other.to_owned(),
    }
}

// The answer carries no server time, so the age is by this machine's clock.
fn quiet_words(agent: &Value) -> String {
    let written = agent["last_write_at"]
        .as_str()
        .and_then(|text| DateTime::parse_from_rfc3339(text).ok());
    written.map_or_else(
        || "Quiet".to_owned(),
        |at| format!("Quiet for {}", format_age(Utc::now() - at.to_utc())),
    )
}

fn sign_in_field(item: &Value, field: &str) -> String {
    match field {
        "last_used_at" | "disconnects_at" => display_time(&item[field]),
        "space" => display_value(&item["space"]["name"]),
        "tool" => tool_label(item).to_owned(),
        _ => display_field(item, field),
    }
}

// A run's sign-in carries the tool it was added from, and is listed as what it is.
fn tool_label(sign_in: &Value) -> &str {
    if sign_in["kind"] == "unattended_run" {
        return "unattended run";
    }
    sign_in["tool"]["name"].as_str().unwrap_or_default()
}

pub(super) async fn post_ok(session: &Session, agent: &str, space: Option<&str>) -> Result<Value> {
    let path = api_path(&[
        NAMESPACES,
        &session.sign_in.namespace,
        "agents",
        agent,
        "ok",
    ])?;
    let input = match space {
        Some(space) => json!({"space": space}),
        None => json!({}),
    };
    Http::for_session(session)?
        .authorized(session, Method::POST, &path, Some(&input))
        .await
}

/// The sign-in a `--space` picks, and the space's name in it.
async fn space_target(store: &Store, space: Option<&str>) -> Result<(Session, Option<String>)> {
    Ok(match space {
        Some(space) => {
            let resolved = Space::resolve(store, space, AGENT_GROUP).await?;
            (resolved.session, Some(resolved.slug))
        }
        None => (addressing::resolve_sign_in(store, AGENT_GROUP).await?, None),
    })
}

async fn add_run(store: &Store, agent: &str, space: Option<&str>) -> Result<Outcome> {
    if let Some(signed_in) = &store.agent {
        return agent_shell::refuse_person_only(store, signed_in, "agent add-run", None).await;
    }
    let (session, space) = space_target(store, space).await?;
    let namespace = session.sign_in.namespace.as_str();
    let record = api_path(&[NAMESPACES, namespace, "agents", agent])?;
    let runs = api_path(&[NAMESPACES, namespace, "agents", agent, "runs"])?;
    let body = match post_run(&session, &runs, space.as_deref()).await {
        Err(refusal)
            if space.is_none() && io::stdin().is_terminal() && asks_for_space(&refusal) =>
        {
            let chosen = choose_space(&session, &record, refusal).await?;
            post_run(&session, &runs, Some(&chosen)).await?
        }
        result => result?,
    };
    run_output(body)
}

async fn post_run(session: &Session, path: &str, space: Option<&str>) -> Result<Value> {
    let input = space.map_or_else(|| json!({}), |space| json!({"space": space}));
    // The space is part of the retry key, so a rerun that asks again finds the run it added.
    Http::for_session(session)?
        .authorized_input(session, (Method::POST, path), Some(&input), space)
        .await
}

fn asks_for_space(refusal: &Failure) -> bool {
    let body = refusal.body();
    body[CODE] == VALIDATION_FAILED
        && body["errors"]
            .as_array()
            .is_some_and(|errors| errors.iter().any(|error| error["field"] == "space"))
}

/// The ID of the agent's space the person picks by number, name or slug.
async fn choose_space(session: &Session, record: &str, refusal: Failure) -> Result<String> {
    let agent = Http::for_session(session)?
        .authorized(session, Method::GET, record, None)
        .await?;
    let Some(spaces) = agent["spaces"].as_array().filter(|all| !all.is_empty()) else {
        return Err(refusal);
    };
    output::hint(&refusal.human())?;
    for (number, space) in (1..).zip(spaces) {
        let name = required_text(space, "name")?;
        output::hint(&format!("{number}: {name}"))?;
    }
    output::hint("For which space?")?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    let answer = answer.trim();
    let numbered = answer
        .parse::<usize>()
        .ok()
        .and_then(|number| spaces.get(number.checked_sub(1)?));
    let chosen = spaces
        .iter()
        .find(|space| space["name"] == answer || space["slug"] == answer)
        .or(numbered)
        .ok_or_else(|| Failure::Usage("Choose one of the listed spaces.".into()))?;
    Ok(required_text(chosen, "id")?.to_owned())
}

fn run_output(body: Value) -> Result<Outcome> {
    let sign_in = &body["sign_in"];
    let id = required_text(sign_in, "id")?.to_owned();
    let Some(code) = body["code"].as_str().map(str::to_owned) else {
        let text = format!(
            "The run was added, but its code showed only in the first answer. Run lorebay agent disconnect-sign-in {id}, then add another."
        );
        return Ok(Outcome::sentence(body, text));
    };
    // Only a Claude Code or Codex agent gets a run.
    let codex = sign_in["vendor"]["code"] == "codex"
        || sign_in["tool"]["name"]
            .as_str()
            .is_some_and(|name| name.to_ascii_lowercase().starts_with("codex"));
    let release = concat!("v", env!("CARGO_PKG_VERSION"));
    let (tool, install) = if codex {
        (
            "Codex",
            format!(
                "codex plugin marketplace add https://github.com/lorebayai/lorebay.git --ref {release} && codex plugin add lorebay@lorebay, then start codex once to trust its hooks."
            ),
        )
    } else {
        (
            "Claude Code",
            format!(
                "claude plugin install lorebay --marketplace https://github.com/lorebayai/lorebay.git#{release}"
            ),
        )
    };
    let fields = vec![
        Field::SingleLine("Code", code),
        Field::SingleLine("Sign-in", id),
        Field::SingleLine("Expires", display_time(&body["expires_at"])),
    ];
    Ok(Outcome::new(body, Fields::builder().values(fields).build())
        .with_human_footer(format!(
            "Use this code once, with the plugin's unattended-run command in {tool} on your computer."
        ))
        .with_human_footer(format!("No Lorebay plugin in {tool} yet? Run: {install}")))
}

async fn ok(store: &Store, agent: &str, space: Option<&str>, no_wait: bool) -> Result<Outcome> {
    let (session, slug) = space_target(store, space).await?;
    let body = post_ok(&session, agent, slug.as_deref()).await?;
    if body["outcome"].as_str() == Some(OUTCOME_WAITING) {
        return super::person_requests::hand_off_browser_approval(&session, body, no_wait).await;
    }
    Ok(Outcome::sentence(
        body,
        format!("{agent} is already admitted."),
    ))
}

async fn decline(store: &Store, agent: &str, space: Option<&str>) -> Result<Outcome> {
    let space = Space::required(store, space, AGENT_GROUP).await?;
    let path = api_path(&[
        NAMESPACES,
        &space.session.sign_in.namespace,
        "agents",
        agent,
        "decline",
    ])?;
    let body = Http::for_session(&space.session)?
        .decision(
            &space.session,
            &path,
            &json!({"space": space.reference()}),
            None,
        )
        .await?;
    if let Some(receipt) = Outcome::recovered_decision(&body) {
        return Ok(receipt);
    }
    Ok(changed_output(&space.session, body).await)
}

async fn disconnect(
    store: &Store,
    collection: &str,
    id: &str,
    sponsor: Option<String>,
    yes: bool,
) -> Result<Outcome> {
    let session = addressing::resolve_sign_in(store, AGENT_GROUP).await?;
    let path = api_path(&[
        NAMESPACES,
        &session.sign_in.namespace,
        collection,
        id,
        "disconnect",
    ])?;
    control(&session, (Method::POST, &path), None, sponsor, yes).await
}

async fn remove(
    store: &Store,
    agent: &str,
    space: Option<&str>,
    sponsor: Option<String>,
    yes: bool,
) -> Result<Outcome> {
    api_path(&[agent])?;
    let space = Space::required(store, space, AGENT_GROUP).await?;
    control(
        &space.session,
        (Method::DELETE, &space.path(&["agents", agent])?),
        Some(&space),
        sponsor,
        yes,
    )
    .await
}

async fn control(
    session: &Session,
    (method, path): (Method, &str),
    confirm_space: Option<&Space>,
    sponsor: Option<String>,
    yes: bool,
) -> Result<Outcome> {
    let http = Http::for_session(session)?;
    let mut request = json!({});
    if let Some(sponsor) = sponsor {
        request["sponsor"] = json!(sponsor);
    }
    if session.store.agent.is_some() {
        let body = http
            .authorized(session, method, path, Some(&request))
            .await?;
        return Ok(Outcome::completion_with_body(
            body,
            "Agent change complete.",
        ));
    }
    let mut confirm_path = path.to_owned();
    request["confirm"] = json!(false);
    if !yes {
        let preview = http
            .authorized(session, method.clone(), path, Some(&request))
            .await?;
        if let Some(space) = confirm_space {
            confirm_path = pinned_agent_path(space, &preview)?;
        }
        let names = space_names(session, &preview).await;
        if io::stdin().is_terminal() {
            output::hint_multiline(&control_description(&preview, &names))?;
        }
        output::confirm("Confirm", "agent control")?;
    }
    request["confirm"] = json!(true);
    let body = http
        .authorized(session, method, &confirm_path, Some(&request))
        .await?;
    Ok(changed_output(session, body).await)
}

fn pinned_agent_path(space: &Space, preview: &Value) -> Result<String> {
    let mut pinned = space.clone();
    pinned.id = Some(required_text(&preview["space"], "id")?.to_owned());
    if let Some(ns_id) = pinned.session.sign_in.namespace_id() {
        pinned.session.sign_in.namespace = ns_id.to_owned();
    }
    let agent = required_text(&preview["agent"], "id")?;
    pinned.path(&["agents", agent])
}

async fn changed_output(session: &Session, body: Value) -> Outcome {
    let text = control_description(&body, &space_names(session, &body).await);
    Outcome::new(
        body,
        Fields::builder()
            .values(vec![Field::Multiline("Changed", text)])
            .build(),
    )
}

/// The name of each space the effects list; one that can't be read keeps its ID.
async fn space_names(session: &Session, body: &Value) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let ids = body["effects"]
        .as_object()
        .into_iter()
        .flat_map(Map::values)
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|item| item["space_id"].as_str());
    for id in ids {
        if names.contains_key(id) {
            continue;
        }
        let space = Space::builder()
            .session(session.clone())
            .slug(id)
            .id(id.to_owned())
            .build();
        names.insert(id.to_owned(), space_name(&space).await);
    }
    names
}

/// Names are other people's text, so no value here may start a line.
fn control_description(body: &Value, space_names: &HashMap<String, String>) -> String {
    let agents = body["agents"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| body.get("agent").cloned().into_iter().collect());
    let names = agents
        .iter()
        .map(|agent| {
            format!(
                "{} ({})",
                output::safe(agent["name"].as_str().unwrap_or_default()),
                output::safe(agent["id"].as_str().unwrap_or_default())
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut description = format!("Agents: {names}");
    if let Some(outcome) = body["outcome"].as_str() {
        description.push_str(&format!("\nOutcome: {}", output::safe(outcome)));
    }
    if let Some(state) = body["agent"]["state"].as_str() {
        description.push_str(&format!("\nState: {}", output::safe(state)));
    }
    if let Some(effects) = body.get("effects").filter(|value| value.is_object()) {
        append_effects(&mut description, effects, space_names);
    }
    if let Some(connections) = body["connections"].as_array() {
        description.push_str(&format!(
            "\nConnections: {}",
            connections
                .iter()
                .filter_map(Value::as_str)
                .map(output::safe)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    description
}

fn agent_output(body: Value) -> Outcome {
    let mut fields = vec![
        Field::SingleLine("ID", body["id"].as_str().unwrap_or_default().into()),
        Field::SingleLine("Name", body["name"].as_str().unwrap_or_default().into()),
        Field::SingleLine("State", body["state"].as_str().unwrap_or_default().into()),
        Field::SingleLine("Status", status_words(&body)),
    ];
    if let Some(task) = body.get("status_task").filter(|value| value.is_object()) {
        let key = task["key"].as_str().unwrap_or_default();
        let space = task["space"]["name"].as_str().unwrap_or_default();
        fields.push(Field::SingleLine("Task", format!("{key} in {space}")));
    }
    if let Some(disconnected) = body.get("disconnected").filter(|value| value.is_object()) {
        let at = display_time(&disconnected["at"]);
        let actor = disconnected["actor"].as_str().unwrap_or("Lorebay");
        let reason = disconnected["reason"].as_str().unwrap_or_default();
        fields.push(Field::SingleLine(
            "Disconnected",
            format!("{at} by {actor}, {reason}"),
        ));
    }
    fields.push(Field::Multiline(
        "Connections",
        connection_lines(&body["sign_ins"]),
    ));
    Outcome::new(body, Fields::builder().values(fields).build())
}

fn connection_lines(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|connection| {
            let fields = [
                ("ID", connection["id"].as_str().unwrap_or_default()),
                ("Tool", tool_label(connection)),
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
            ];
            let mut lines = fields
                .iter()
                .map(|(label, value)| format!("{label}: {value}"))
                .collect::<Vec<_>>();
            for (label, field) in [
                ("Created", "created_at"),
                ("First use", "first_used_at"),
                ("Last use", "last_used_at"),
            ] {
                lines.push(format!("{label}: {}", display_time(&connection[field])));
            }
            let space = connection["space"]["name"].as_str();
            lines.extend(space.map(|name| format!("Space: {name}")));
            let disconnects_at = connection["disconnects_at"]
                .as_str()
                .map(|_| display_time(&connection["disconnects_at"]));
            lines.extend(disconnects_at.map(|at| format!("Disconnects: {at}")));
            // Nobody set it for an unattended run.
            let set_by = connection["posts_set_by"].as_str();
            let set_by = set_by.map_or_else(String::new, |by| format!(" (set by {by})"));
            lines.push(format!("Posting: {}{set_by}", connection["posts"]));
            if let Some(ending) = connection.get("ending").filter(|value| value.is_object()) {
                lines.push(format!(
                    "Ended: {} by {}, {}",
                    display_time(&ending["at"]),
                    ending["actor"],
                    ending["reason"]
                ));
            }
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn append_effects(
    description: &mut String,
    effects: &Value,
    space_names: &HashMap<String, String>,
) {
    for (label, count, keys) in [
        ("Goals released", "released_goals", "released_goal_keys"),
        ("Tasks canceled", "working_tasks", "canceled_task_keys"),
        (
            "Planned assignments returned",
            "planned_assignments",
            "returned_task_keys",
        ),
        ("Requests withdrawn", "requests", "withdrawn_request_keys"),
    ] {
        description.push_str(&format!("\n{label}: {}", effects[count]));
        for key in effects[keys].as_array().into_iter().flatten() {
            if let (Some(space), Some(work_key)) = (key["space_id"].as_str(), key["key"].as_str()) {
                let name = space_names.get(space).map_or(space, String::as_str);
                let title = output::safe(key["title"].as_str().unwrap_or_default());
                let (key, name) = (output::safe(work_key), output::safe(name));
                let separator = if title.is_empty() { "" } else { " " };
                description.push_str(&format!("\n  {key}{separator}{title} in {name}"));
            }
        }
    }
}
