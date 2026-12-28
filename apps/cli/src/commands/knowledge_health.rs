use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::Page;
use crate::constants::KNOWLEDGE_GROUP;
use crate::credentials::{Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Outcome};
use crate::writes::WriteKey;

use super::knowledge::entry_named;

pub(super) async fn health(
    store: &Store,
    supplied: Option<&str>,
    (flag, folder): (Option<String>, Option<String>),
    page: Page,
) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP).await?;
    let mut query = Vec::new();
    if let Some(flag) = flag {
        query.push(("flag".to_owned(), flag));
    }
    if let Some(folder) = folder {
        query.push(("folder".to_owned(), folder));
    }
    if let Some(after) = page.after {
        query.push(("cursor".to_owned(), after));
    }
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
    let body = Http::new()?
        .authorized(&space.session, Method::GET, &url, None)
        .await?;
    Ok(render_health(body))
}

fn render_health(body: Value) -> Outcome {
    let counts = &body["counts"];
    let mut lines = vec![format!(
        "{} entries · {} flagged · change waiting {} · broken links {} · review overdue {}",
        body["entries"],
        body["flagged"],
        counts["change_waiting"],
        counts["broken_link"],
        counts["review_date_passed"],
    )];
    if let Some(changed) = counts["changed_since_marked_up_to_date"].as_u64() {
        lines.push(format!(
            "changed since marked {changed} · orphaned {} · unused {}",
            counts["orphaned"].as_u64().unwrap_or(0),
            counts["unused"].as_u64().unwrap_or(0),
        ));
    }
    if let Some(items) = body["items"].as_array() {
        for item in items {
            let key = item["key"].as_str().unwrap_or_default();
            let path = item["path"].as_str().unwrap_or_default();
            let reads = item["agent_reads"]["reads"].as_u64().unwrap_or(0);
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
                "{key}  {path}  ({reads} agent reads)  {flags}"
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
    let (space, entry, _) = entry_named(store, supplied, entry, KNOWLEDGE_GROUP).await?;
    let http = Http::new()?;
    let write = WriteKey::begin(store, &space.session.sign_in, None).await?;
    let result = async {
        let target = resolve_write_target(&http, store, (&space, &entry), &write, version).await?;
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
    let line = if refused == 0 {
        format!("Marked {count} entry up to date.")
    } else {
        format!("Marked {count} entry up to date; {refused} refused.")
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
    let http = Http::new()?;
    let write = WriteKey::begin(store, &space.session.sign_in, None).await?;
    let result = async {
        let target = resolve_write_target(&http, store, (&space, &entry), &write, None).await?;
        let path = target
            .path
            .as_deref()
            .ok_or_else(invalid_response)?
            .replace("/up-to-date", "/review-date");
        let body = json!({"on": on});
        http.authorized_write(&space.session, (Method::POST, &path), &body, &write)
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

async fn resolve_write_target(
    http: &Http,
    store: &Store,
    (space, entry): (&Space, &str),
    write: &WriteKey,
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
    let mut space_by_id = space.clone();
    space_by_id.id = current["space"]["id"].as_str().map(str::to_owned);
    let path = space_by_id.knowledge_path(&id.to_string(), Some("up-to-date"))?;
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
