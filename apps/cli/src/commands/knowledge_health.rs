use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::Page;
use crate::constants::{CLI_USAGE, KNOWLEDGE_GROUP};
use crate::credentials::{Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Outcome};
use crate::writes::WriteKey;

use super::knowledge::entry_named;
use super::records;

pub(super) async fn health(
    store: &Store,
    supplied: Option<&str>,
    (flag, folder): (Option<String>, Option<String>),
    (limit, cursor, page): (Option<u64>, Option<String>, Page),
) -> Result<Outcome> {
    if let (Some(c), Some(a)) = (cursor.as_deref(), page.after.as_deref())
        && c != a
    {
        return Err(Failure::local(
            CLI_USAGE,
            "Pass only one of --cursor and --after.",
        ));
    }
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP).await?;
    let chosen_cursor = cursor.or(page.after);
    let query = health_query(
        flag.as_deref(),
        folder.as_deref(),
        limit,
        chosen_cursor.as_deref(),
    );
    let path = space.path(&[KNOWLEDGE_GROUP, "health"])?;
    let url = if query.is_empty() {
        path
    } else {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in &query {
            ser.append_pair(key, value);
        }
        format!("{path}?{}", ser.finish())
    };
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &url, None)
        .await?;
    let next = body["next_cursor"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(|value| next_health_command(&space, flag.as_deref(), folder.as_deref(), limit, value));
    let mut outcome = render_health(body);
    outcome.next = next;
    Ok(outcome)
}

pub(super) async fn reads(store: &Store, supplied: Option<&str>) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP).await?;
    let url = space.path(&[KNOWLEDGE_GROUP, "health", "reads"])?;
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &url, None)
        .await?;
    Ok(render_reads(body))
}

fn health_query(
    flag: Option<&str>,
    folder: Option<&str>,
    limit: Option<u64>,
    cursor: Option<&str>,
) -> Vec<(String, String)> {
    let mut query = Vec::new();
    if let Some(flag) = flag {
        query.push(("flag".to_owned(), flag.to_owned()));
    }
    if let Some(folder) = folder {
        query.push(("folder".to_owned(), folder.to_owned()));
    }
    if let Some(limit) = limit {
        query.push(("limit".to_owned(), limit.to_string()));
    }
    if let Some(cursor) = cursor {
        query.push(("cursor".to_owned(), cursor.to_owned()));
    }
    query
}

fn next_health_command(
    space: &Space,
    flag: Option<&str>,
    folder: Option<&str>,
    limit: Option<u64>,
    cursor: &str,
) -> String {
    let mut parts = vec![
        "lorebay".to_owned(),
        "knowledge".to_owned(),
        "health".to_owned(),
        "--space".to_owned(),
        space.argument(),
    ];
    if let Some(flag) = flag {
        parts.push("--flag".to_owned());
        parts.push(output::shell_word(flag));
    }
    if let Some(folder) = folder {
        parts.push("--folder".to_owned());
        parts.push(output::shell_word(folder));
    }
    if let Some(limit) = limit {
        parts.push("--limit".to_owned());
        parts.push(limit.to_string());
    }
    parts.push("--cursor".to_owned());
    parts.push(output::shell_word(cursor));
    parts.join(" ")
}

fn format_counts_line(counts: &Value) -> String {
    let mut parts = vec![
        format!("change waiting {}", counts["change_waiting"]),
        format!("broken links {}", counts["broken_link"]),
        format!("review overdue {}", counts["review_date_passed"]),
    ];
    if let Some(changed) = counts["changed_since_marked_up_to_date"].as_u64() {
        parts.push(format!("changed since marked {changed}"));
    }
    if let Some(orphaned) = counts["orphaned"].as_u64() {
        parts.push(format!("orphaned {orphaned}"));
    }
    if let Some(unused) = counts["unused"].as_u64() {
        parts.push(format!("unused {unused}"));
    }
    parts.join(" · ")
}

fn render_reads(body: Value) -> Outcome {
    let mut lines = vec![output::safe(&format!(
        "Agent reads over {} days, {} to {}",
        body["days"],
        body["first_day"].as_str().unwrap_or_default(),
        body["last_day"].as_str().unwrap_or_default(),
    ))];
    if let Some(entries) = body["entries"]
        .as_array()
        .filter(|entries| !entries.is_empty())
    {
        lines.push("KEY  PATH  READS  DAYS".to_owned());
        for entry in entries {
            let key = entry["key"].as_str().unwrap_or_default();
            let path = entry["path"].as_str().unwrap_or_default();
            let daily = entry["daily"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let reads: u64 = daily.iter().filter_map(|day| day["reads"].as_u64()).sum();
            let days = daily
                .iter()
                .map(|day| {
                    format!(
                        "{} {}",
                        day["day"].as_str().unwrap_or_default(),
                        day["reads"]
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ");
            lines.push(output::safe(&format!("{key}  {path}  {reads}  {days}")));
        }
    } else {
        lines.push("No agent reads.".to_owned());
    }
    Outcome::text(body, lines.join("\n"))
}

fn render_health(body: Value) -> Outcome {
    let counts = &body["counts"];
    let mut lines = vec![format!(
        "{} entries · {} flagged · {}",
        body["entries"],
        body["flagged"],
        format_counts_line(counts),
    )];
    if let Some(line) = body["waits"]["line"].as_str().filter(|s| !s.is_empty()) {
        lines.push(output::safe(&format!("Waits: {line}")));
    }
    if let Some(folders) = body["folders"].as_array()
        && !folders.is_empty()
    {
        lines.push("Folders:".to_owned());
        for folder in folders {
            let path = folder["path"].as_str().unwrap_or_default();
            let entries = folder["entries"].as_u64().unwrap_or(0);
            let fcounts = format_counts_line(&folder["counts"]);
            lines.push(output::safe(&format!("  {path} ({entries}) · {fcounts}")));
        }
    }
    if let Some(items) = body["items"].as_array()
        && !items.is_empty()
    {
        lines.push("KEY  PATH  READS  TASKS  FLAGS".to_owned());
        for item in items {
            let key = item["key"].as_str().unwrap_or_default();
            let path = item["path"].as_str().unwrap_or_default();
            let reads = item["agent_reads"]["reads"].as_u64().unwrap_or(0);
            let tasks = item["agent_reads"]["tasks"].as_u64().unwrap_or(0);
            let flags = item["flags"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|flag| flag["label"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            lines.push(output::safe(&format!(
                "{key}  {path}  {reads}  {tasks}  {flags}"
            )));
        }
    }
    Outcome::text(body, lines.join("\n"))
}

pub(super) async fn up_to_date(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    (version, quote): (Option<i64>, Option<String>),
) -> Result<Outcome> {
    let (space, entry, link_revision) =
        entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let chosen_version = records::merge_version(link_revision, version)?;
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin(store, &space.session.sign_in, None).await?;
    let result = async {
        let target = resolve_write_target(
            &http,
            store,
            (&space, &entry),
            (&write, "up-to-date"),
            chosen_version,
        )
        .await?;
        let mut body = json!({"version": target.version.ok_or_else(invalid_response)?});
        if let Some(quote) = quote {
            body["quote"] = json!(quote);
        }
        let path = target.path.as_deref().ok_or_else(invalid_response)?;
        http.authorized_write(&space.session, (Method::POST, path), &body, &write)
            .await
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    let body = result?;
    let count = body["entries"].as_array().map_or(0, Vec::len);
    let refused = body["refused"].as_array().map_or(0, Vec::len);
    let noun = if count == 1 { "entry" } else { "entries" };
    let line = if refused == 0 {
        format!("Marked {count} {noun} up to date.")
    } else {
        format!("Marked {count} {noun} up to date; {refused} refused.")
    };
    Ok(Outcome::text(body, line))
}

pub(super) async fn review_date(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    on: Option<String>,
) -> Result<Outcome> {
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let write = WriteKey::begin(store, &space.session.sign_in, None).await?;
    let result = async {
        let target = resolve_write_target(
            &http,
            store,
            (&space, &entry),
            (&write, "review-date"),
            None,
        )
        .await?;
        let path = target.path.as_deref().ok_or_else(invalid_response)?;
        let body = json!({"on": on});
        http.authorized_write(&space.session, (Method::POST, path), &body, &write)
            .await
    }
    .await;
    write
        .finish(store, result.as_ref().err().map_or(0, Failure::exit_code))
        .await?;
    let body = result?;
    let line = match body["review_date"].as_str() {
        Some(date) => format!("Review date set to {date}."),
        None => "Review date cleared.".to_owned(),
    };
    Ok(Outcome::text(body, line))
}

pub(super) async fn space_by_ids(http: &Http, space: &Space, space_id: &str) -> Result<Space> {
    let mut by_id = space.clone();
    by_id.id = Some(space_id.to_owned());
    if let Some(ns_id) = space.session.sign_in.namespace_id() {
        by_id.session.sign_in.namespace = ns_id.to_owned();
        return Ok(by_id);
    }
    if Uuid::parse_str(&space.session.sign_in.namespace).is_ok() {
        return Ok(by_id);
    }
    let body = http
        .authorized(&space.session, Method::GET, &by_id.path(&[])?, None)
        .await?;
    let ns_id = body["namespace"]["id"]
        .as_str()
        .ok_or_else(invalid_response)?;
    by_id.session.sign_in.namespace = ns_id.to_owned();
    Ok(by_id)
}

async fn resolve_write_target(
    http: &Http,
    store: &Store,
    (space, entry): (&Space, &str),
    (write, suffix): (&WriteKey, &str),
    version: Option<i64>,
) -> Result<WriteTarget> {
    if let Some(target) = write.target(store).await? {
        return Ok(target);
    }
    let current = http
        .authorized(
            &space.session,
            Method::GET,
            &space.knowledge_path(entry, None)?,
            None,
        )
        .await?;
    if current["state"] == "proposed" && current["version"].is_null() {
        return Err(Failure::not_found());
    }
    let id = current["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(invalid_response)?;
    let chosen_version = match version {
        Some(version) => version,
        None => current["version"]
            .as_i64()
            .filter(|version| *version > 0)
            .ok_or_else(invalid_response)?,
    };
    let space_id = current["space"]["id"]
        .as_str()
        .ok_or_else(invalid_response)?;
    let path = space_by_ids(http, space, space_id)
        .await?
        .knowledge_path(&id.to_string(), Some(suffix))?;
    write
        .bind_target(
            store,
            WriteTarget::builder()
                .id(id)
                .version(Some(chosen_version))
                .path(Some(path))
                .build(),
        )
        .await
}
