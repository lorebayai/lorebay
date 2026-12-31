use reqwest::Method;
use serde_json::Value;
use url::form_urlencoded;

use crate::addressing::{Space, resolve_sign_in};
use crate::constants::{SEARCH_BY_KEY_SURFACE, SEARCH_BY_NAME_SURFACE, SEARCH_GROUP};
use crate::credentials::Store;
use crate::error::Result;
use crate::http::{Http, invalid_response};
use crate::output::{self, Outcome, Render};

use super::{api_path, display_value, unsupported};

#[derive(Debug)]
pub(super) struct Lines(pub(super) Vec<String>);

// Lines are escaped one by one, so a server string can't add a line.
impl Render for Lines {
    fn human(&self) -> String {
        let lines = self.0.iter().map(|line| output::safe(line));
        lines.collect::<Vec<_>>().join("\n")
    }
}

pub(super) async fn run(store: &Store, words: &[String], space: Option<&str>) -> Result<Outcome> {
    let (session, slug) = match space.or_else(|| store.agent_space()) {
        Some(space) => {
            let space = Space::resolve(store, space, SEARCH_GROUP).await?;
            (space.session, Some(space.slug))
        }
        None => (resolve_sign_in(store, SEARCH_GROUP).await?, None),
    };
    if !session.sign_in.lists(SEARCH_BY_KEY_SURFACE)
        && !session.sign_in.lists(SEARCH_BY_NAME_SURFACE)
    {
        return Err(unsupported(&[SEARCH_GROUP.to_owned()]));
    }
    let namespace = &session.sign_in.namespace;
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("q", &words.join(" "));
    if let Some(slug) = &slug {
        query.append_pair("space", slug);
    }
    let path = format!(
        "{}?{}",
        api_path(&["namespaces", namespace, SEARCH_GROUP])?,
        query.finish()
    );
    let body = Http::for_session(&session)?
        .authorized(&session, Method::GET, &path, None)
        .await?;
    let groups = body["groups"].as_array().ok_or_else(invalid_response)?;
    let lines = if groups.is_empty() {
        vec![format!("No matches in {}.", session.sign_in.slug)]
    } else {
        groups.iter().flat_map(group).collect()
    };
    let delivery = output::extract_delivery(&body);
    let mut outcome = Outcome::new(body, Lines(lines));
    outcome.delivery = delivery;
    Ok(outcome)
}

fn group(group: &Value) -> Vec<String> {
    let (heading, more) = match group["kind"].as_str() {
        Some("space") => ("Spaces", "More spaces match."),
        Some("goal") => ("Goals", "More goals match."),
        Some("task") => ("Tasks", "More tasks match."),
        Some("knowledge") => ("Knowledge", "More Knowledge entries match."),
        Some("file") => ("Files", "More files match."),
        Some("request") => ("Requests", "More requests match."),
        _ => ("Other", "More match."),
    };
    let mut lines = vec![heading.to_owned()];
    lines.extend(group["items"].as_array().into_iter().flatten().map(hit));
    if group["more"].as_bool() == Some(true) {
        lines.push(format!("  {more}"));
    }
    lines
}

fn hit(hit: &Value) -> String {
    let columns = if hit["kind"] == "space" {
        [
            &hit["name"],
            &hit["space"]["slug"],
            &hit["short_link"],
            &Value::Null,
        ]
    } else {
        let label = if hit["key"].is_null() {
            &hit["path"]
        } else {
            &hit["key"]
        };
        [
            label,
            &hit["name"],
            &hit["space"]["slug"],
            &hit["short_link"],
        ]
    };
    let mut line = columns
        .into_iter()
        .map(display_value)
        .filter(|column| !column.is_empty())
        .collect::<Vec<_>>()
        .join("  ");
    if hit["space_archived"].as_bool() == Some(true) {
        line.push_str("  (archived)");
    }
    format!("  {line}")
}
