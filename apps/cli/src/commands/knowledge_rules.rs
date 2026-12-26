use serde_json::{Value, json};

use crate::addressing::Space;
use crate::args::Page;
use crate::constants::KNOWLEDGE_GROUP;
use crate::credentials::Store;
use crate::error::Result;
use crate::http::invalid_response;
use crate::output::Outcome;

use super::{Listing, display_field, page_outcome, read_page, shown_of_total};

pub(super) async fn list(store: &Store, supplied: Option<&str>, page: Page) -> Result<Outcome> {
    let space = Space::required(store, supplied, KNOWLEDGE_GROUP).await?;
    let listing = Listing::builder()
        .path(space.path(&[KNOWLEDGE_GROUP, "rules"])?)
        .command(format!("knowledge rules --space {}", space.argument()))
        .columns(vec!["Path", "Name", "Key", "Share", "Short link"])
        .fields(vec!["path", "name", "key", "share", "short_link"])
        .display_field(rule_field as fn(&Value, &str) -> String)
        .build();
    let body = read_page(&space.session, &page, &listing).await?;
    let usage = &body["usage"];
    let total = usage["count"].as_u64().ok_or_else(invalid_response)?;
    usage["share"].as_u64().ok_or_else(invalid_response)?;
    let line = usage["line"].as_str().ok_or_else(invalid_response)?;
    let notice = body["notice"].as_str().ok_or_else(invalid_response)?;
    let shown = body["items"].as_array().ok_or_else(invalid_response)?.len();
    let mut outcome = page_outcome(&listing, &body)?
        .with_human_header(notice.to_owned())
        .with_human_header(line.to_owned());
    if outcome.next.is_some() {
        outcome = outcome.with_human_footer(shown_of_total(None, shown, total));
    }
    outcome
        .body
        .as_array_mut()
        .ok_or_else(invalid_response)?
        .push(json!({"usage": usage, "notice": notice}));
    Ok(outcome)
}

fn rule_field(item: &Value, field: &str) -> String {
    if field == "share" {
        format!("{}%", display_field(item, field))
    } else {
        display_field(item, field)
    }
}
