use reqwest::Method;
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::{Position, Url};

use crate::args::Page;
use crate::constants::{CLI_CONNECTION, CLI_USAGE};
use crate::credentials::Session;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Outcome, Table};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Paging {
    Grouped,
    Single,
}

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
    #[builder(default = Paging::Single)]
    pub paging: Paging,
    #[builder(default = Vec::new())]
    pub multiline_columns: Vec<usize>,
    #[builder(default = false)]
    pub counted: bool,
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

pub(crate) async fn list_page(session: &Session, page: Page, listing: Listing) -> Result<Outcome> {
    let body = read_page(session, &page, &listing).await?;
    page_outcome(&listing, &body)
}

pub(crate) async fn read_page(session: &Session, page: &Page, listing: &Listing) -> Result<Value> {
    let mut url = Url::parse(API_ROOT)
        .and_then(|url| url.join(&listing.path))
        .map_err(|_| Failure::local(CLI_USAGE, "Could not construct the list path."))?;
    for (name, value) in &listing.query {
        url.query_pairs_mut().append_pair(name, value);
    }
    if let Some(cursor) = &page.after {
        url.query_pairs_mut().append_pair("cursor", cursor);
    }
    Http::new()?
        .authorized(session, Method::GET, &url[Position::BeforePath..], None)
        .await
}

pub(crate) fn page_outcome(listing: &Listing, body: &Value) -> Result<Outcome> {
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
            .columns(listing.columns.clone())
            .rows(rows)
            .multiline_columns(listing.multiline_columns.clone())
            .build(),
    );
    outcome.next = next;
    if listing.counted {
        let count = body["count"].as_u64().ok_or_else(|| {
            Failure::local(CLI_CONNECTION, "The server returned an invalid list.")
        })?;
        outcome.count = Some(count);
        outcome = outcome.with_human_footer(format!("Checkpoints: {count}"));
    }
    if matches!(listing.paging, Paging::Grouped) {
        let grouped_next = group_pages(body, &listing.command);
        match grouped_next.as_slice() {
            [(_, command)] => outcome.next = Some(command.clone()),
            _ => outcome.grouped_next = grouped_next,
        }
    }
    Ok(outcome)
}

pub(crate) fn display_field(item: &Value, field: &str) -> String {
    display_value(&item[field])
}

pub(crate) fn display_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

const API_ROOT: &str = "http://localhost/v1/";

fn next_page(command: &str, cursor: &str) -> String {
    format!("lorebay {command} --after {}", output::shell_word(cursor))
}

fn group_pages(body: &Value, command: &str) -> Vec<(String, String)> {
    body["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let name = group["group"].as_str()?;
            let cursor = group["next_cursor"]
                .as_str()
                .filter(|cursor| !cursor.is_empty())?;
            Some((name.to_owned(), next_page(command, cursor)))
        })
        .collect()
}
