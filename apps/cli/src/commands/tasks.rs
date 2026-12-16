use reqwest::Method;
use serde_json::{Value, json};
use std::io::{IsTerminal, stdin};

use crate::addressing::Space;
use crate::args::{Page, TaskCommand, TaskFilters};
use crate::constants::{CLI_CONNECTION, TASK_GROUP};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Field, Fields, Outcome, Render, Table};

use super::pages::Paging;
use super::{Listing, display_field, display_value, list_page};

pub(super) async fn run(command: TaskCommand, store: &Store) -> Result<Outcome> {
    match command {
        TaskCommand::Cancel {
            space,
            task_id,
            reason,
            yes,
        } => {
            let (space, task) = Space::task(store, space.as_deref(), &task_id)?;
            cancel(&space, &task, &reason, yes).await
        }
        TaskCommand::List {
            space,
            page,
            filters,
        } => {
            let space = Space::resolve(store, &space, TASK_GROUP)?;
            list(&space, page, filters).await
        }
        TaskCommand::Outline { space, task, page } => {
            let (space, task) = Space::task(store, space.as_deref(), &task)?;
            outline(&space, &task, page).await
        }
        TaskCommand::Show { space, task } => {
            let (space, task) = Space::task(store, space.as_deref(), &task)?;
            read(&space, &task).await
        }
    }
}

pub(super) async fn read(space: &Space, task: &str) -> Result<Outcome> {
    let body = Http::new()?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[TASKS, task])?,
            None,
        )
        .await?;
    Ok(task_output(body))
}

const OWN: &str = "own";
const OUTLINE: &str = "outline";
const TASKS: &str = "tasks";

async fn cancel(space: &Space, task_id: &str, reason: &str, yes: bool) -> Result<Outcome> {
    let http = Http::new()?;
    let path = space.path(&[TASKS, task_id, "cancel"])?;
    if !yes {
        let preview = match http
            .authorized(
                &space.session,
                Method::POST,
                &path,
                Some(&json!({"reason":reason,"confirm":false})),
            )
            .await
        {
            Err(error)
                if error.body()["code"] == "validation.failed"
                    && error.body()["preview"]
                        .as_array()
                        .is_some_and(|items| items.first().is_some_and(Value::is_string)) =>
            {
                error.body()
            }
            Err(error) => return Err(error),
            Ok(_) => {
                return Err(Failure::local(
                    CLI_CONNECTION,
                    "The server did not return a confirmation preview.",
                ));
            }
        };
        if stdin().is_terminal() {
            output::hint(preview["preview"][0].as_str().unwrap_or_default())?;
        }
        output::confirm("Cancel task", task_id)?;
    }
    let body = http
        .authorized(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"reason":reason,"confirm":true})),
        )
        .await?;
    Ok(task_output(body))
}

async fn list(space: &Space, page: Page, filters: TaskFilters) -> Result<Outcome> {
    let query = filter_query(filters);
    let mut command = format!("task list --space {}", space.argument());
    for (name, value) in &query {
        if matches!(*name, OWN | "claimable") {
            command.push_str(&format!(" --{name}"));
        } else {
            command.push_str(&format!(" --{name} {}", output::shell_word(value)));
        }
    }
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[TASKS])?)
            .command(command)
            .query(query)
            .paging(Paging::Grouped)
            .columns(vec![
                "Group",
                "Key",
                "Title",
                "State",
                "Person",
                "Agent name",
                "Holder",
                "Claim",
                "Flags",
                "Reason",
                "Parent",
                "Planner",
                "Planner agent",
                "Last activity at",
            ])
            .fields(vec![
                "group",
                "key",
                "title",
                "state",
                "person",
                "agent_name",
                "holder",
                "claim",
                "flags",
                "state_reason",
                "parent",
                "planner",
                "planner_agent_name",
                "last_activity_at",
            ])
            .display_field(task_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

fn task_field(item: &Value, field: &str) -> String {
    if field == "flags" {
        item["flags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|flag| flag["words"].as_str())
            .collect::<Vec<_>>()
            .join(" · ")
    } else if field == "claim" {
        let claim = &item["claim"];
        if claim.is_null() {
            String::new()
        } else {
            display_value(&claim["lapses_at"])
        }
    } else if field == "state"
        && item["state"] == "canceled"
        && item["state_changed_agent_id"].is_null()
    {
        item["state_changed_by"].as_str().map_or_else(
            || "canceled".into(),
            |person| format!("canceled by {person}"),
        )
    } else if field == "parent" {
        display_value(&item["parent"]["key"])
    } else {
        display_field(item, field)
    }
}

async fn outline(space: &Space, task: &str, page: Page) -> Result<Outcome> {
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[TASKS, task, OUTLINE])?)
            .command(format!(
                "task outline {} --space {}",
                output::shell_word(task),
                space.argument()
            ))
            .columns(vec![
                "Chapter",
                "At",
                "Agent name",
                "Headline",
                "Steps",
                "Body",
            ])
            .fields(vec!["chapter", "at", "agent", "headline", "steps", "body"])
            .multiline_columns(vec![5])
            .display_field(outline_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

fn outline_field(item: &Value, field: &str) -> String {
    match field {
        "agent" => display_value(&item["agent"]["name"]),
        "steps" if item["steps"].is_null() => String::new(),
        "steps" => format!("{} of {}", item["steps"]["done"], item["steps"]["of"]),
        _ => display_field(item, field),
    }
}

fn filter_query(filters: TaskFilters) -> Vec<(&'static str, String)> {
    let mut query = Vec::new();
    for (name, value) in [
        ("person", filters.person),
        ("agent", filters.agent),
        (
            "state",
            filters.state.map(|state| state.as_str().to_owned()),
        ),
        ("keyword", filters.keyword),
    ] {
        if let Some(value) = value {
            query.push((name, value));
        }
    }
    if filters.claimable {
        query.push(("claimable", "true".to_owned()));
    }
    if filters.own {
        query.push((OWN, "true".to_owned()));
    }
    query
}

fn task_output(body: Value) -> Outcome {
    let fields = Fields::builder()
        .values(
            [
                ("Key", "key"),
                ("Task ID", "task_id"),
                ("Parent", "parent"),
                ("Title", "title"),
                ("State", "state"),
                ("Waiting on", "waiting_requests"),
                ("Person", "person"),
                ("Agent name", "agent_name"),
                ("Holder", "holder"),
                ("Claim", "claim"),
                ("Flags", "flags"),
                ("Reason", "state_reason"),
                ("State changed by", "state_changed_by"),
                ("State changed agent", "state_changed_agent_name"),
                ("State changed at", "state_changed_at"),
                ("Planner", "planner"),
                ("Planner agent", "planner_agent_name"),
                ("Created at", "created_at"),
                ("Started at", "started_at"),
                ("Ended at", "ended_at"),
                ("Last activity at", "last_activity_at"),
                ("Result", "result"),
                ("Result version", "result_version"),
                ("Files", "files"),
            ]
            .into_iter()
            .filter(|(_, field)| match *field {
                "waiting_requests" => body[*field]
                    .as_array()
                    .is_some_and(|requests| !requests.is_empty()),
                "state_reason" => body["state"] != "waiting",
                _ => true,
            })
            .map(|(label, field)| {
                let value = task_field(&body, field);
                if field == "waiting_requests" {
                    let waiting = task_waiting_requests(&body[field]);
                    Field::SingleLine(label, waiting)
                } else if field == "files" {
                    Field::Multiline(label, task_files(&body[field]))
                } else if matches!(field, "title" | "result") {
                    Field::Multiline(label, value.replace('\n', "\n  "))
                } else {
                    Field::SingleLine(label, value)
                }
            })
            .collect::<Vec<_>>(),
        )
        .build();
    Outcome::new(body, fields)
}

fn task_files(files: &Value) -> String {
    let rows: Vec<_> = files
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| {
            let link = &file["link"];
            let (name, size) = if link.is_object() {
                let name = link["title"]
                    .as_str()
                    .or_else(|| link["address"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                (name, "link".to_owned())
            } else {
                (
                    display_value(&file["file_name"]),
                    format!("{} bytes", display_value(&file["size"])),
                )
            };
            vec![
                display_value(&file["key"]),
                name,
                size,
                display_value(&file["summary"]),
                display_value(&file["agent_name"]),
                display_field(file, "created_at"),
                display_field(file, "completed_at"),
            ]
        })
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    let table = Table::builder()
        .columns(vec![
            "Key",
            "Name",
            "Size",
            "Summary",
            "Agent name",
            "Created at",
            "Completed at",
        ])
        .rows(rows)
        .build()
        .human();
    format!("\n  {}", table.replace('\n', "\n  "))
}

fn task_waiting_requests(requests: &Value) -> String {
    requests
        .as_array()
        .into_iter()
        .flatten()
        .map(|request| {
            format!(
                "{} ({})",
                display_field(request, "key"),
                display_field(&request["waits_on"], "name")
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
