use reqwest::Method;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::{Position, Url};

use crate::args::Page;
use crate::constants::{CLI_CONNECTION, CLI_USAGE};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Outcome, Table};
use crate::time;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Listing {
    pub path: String,
    pub command: String,
    pub columns: Vec<&'static str>,
    pub fields: Vec<&'static str>,
    #[builder(default = display_field)]
    pub display_field: fn(&Value, &str) -> String,
    #[builder(default = Vec::new())]
    pub query: Vec<(&'static str, String)>,
    #[builder(default = Vec::new())]
    pub multiline_columns: Vec<usize>,
}

pub(crate) fn api_path(segments: &[&str]) -> Result<String> {
    if segments
        .iter()
        .any(|segment| matches!(*segment, "" | "." | ".."))
    {
        return Err(Failure::local(
            CLI_USAGE,
            "Path arguments must not be empty, '.' or '..'.",
        ));
    }
    let mut url = Url::parse(API_ROOT)
        .map_err(|_| Failure::local(CLI_USAGE, "Could not construct the API path."))?;
    url.path_segments_mut()
        .map_err(|_| Failure::local(CLI_USAGE, "Invalid API path."))?
        .pop_if_empty()
        .extend(segments);
    Ok(url.path().to_owned())
}

pub(crate) async fn list_page(store: &Store, page: Page, listing: Listing) -> Result<Outcome> {
    let mut url = Url::parse(API_ROOT)
        .and_then(|url| url.join(&listing.path))
        .map_err(|_| Failure::local(CLI_USAGE, "Could not construct the list path."))?;
    for (name, value) in &listing.query {
        url.query_pairs_mut().append_pair(name, value);
    }
    if let Some(cursor) = &page.after {
        url.query_pairs_mut().append_pair("cursor", cursor);
    }
    let body = Http::new()?
        .authorized(store, Method::GET, &url[Position::BeforePath..], None)
        .await?;
    let items = body["items"]
        .as_array()
        .ok_or_else(|| Failure::local(CLI_CONNECTION, "The server returned an invalid list."))?;
    let rows: Vec<_> = items
        .iter()
        .map(|item| {
            listing
                .fields
                .iter()
                .map(|field| (listing.display_field)(item, field))
                .collect::<Vec<_>>()
        })
        .collect();
    let next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| next_page(&listing.command, cursor));
    let mut outcome = Outcome::list(
        items.clone(),
        Table::builder()
            .columns(listing.columns)
            .rows(rows)
            .multiline_columns(listing.multiline_columns)
            .build(),
    );
    outcome.next = next;
    Ok(outcome)
}

pub(crate) fn display_field(item: &Value, field: &str) -> String {
    if field.ends_with("_at") || field == "time" {
        time::display(&item[field])
    } else {
        display_value(&item[field])
    }
}

pub(crate) fn display_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

const API_ROOT: &str = "http://localhost/v1/";

pub(crate) fn next_page(command: &str, cursor: &str) -> String {
    format!(
        "lorebay {command} --after {} --json",
        output::shell_word(cursor)
    )
}
