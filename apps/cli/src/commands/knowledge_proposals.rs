use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::{Space, is_knowledge_key};
use crate::args::ProposalListOptions;
use crate::constants::{CLI_USAGE, KNOWLEDGE_GROUP};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response};
use crate::output::{self, Outcome, Render};

use super::records::{self, RecordKind};
use super::{AgentReader, Listing, next_page, read_page};

/// Finds a proposal's space and ID from its ID, or from its request's key, address or short link,
/// followed by `/K-<n>` when the request holds several proposals. A request also gives the
/// proposed entry's key.
pub(super) async fn named(
    store: &Store,
    supplied: Option<&str>,
    proposal: &str,
) -> Result<(Space, String, Option<String>)> {
    let id = proposal.rsplit_once('#').map_or(proposal, |(_, id)| id);
    if Uuid::parse_str(id).is_ok() {
        let (space, id) = Space::item(store, supplied, proposal, KNOWLEDGE_GROUP)?;
        return Ok((space, id, None));
    }
    let (request, entry) = match proposal.rsplit_once('/') {
        Some((request, key)) if key.starts_with("K-") && is_knowledge_key(key) => {
            (request, Some(key))
        }
        _ => (proposal, None),
    };
    let request = records::named(store, supplied, request, RecordKind::Request).await?;
    let (space, key) = Space::item(
        store,
        request.space.as_deref(),
        &request.item,
        KNOWLEDGE_GROUP,
    )?;
    let body = Http::new()?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&["requests", &key])?,
            None,
        )
        .await?;
    let proposal = one_of(&body, entry)?;
    let id = proposal["id"].as_str().ok_or_else(invalid_response)?;
    let key = proposal["target"]["key"].as_str().map(str::to_owned);
    Ok((space, id.to_owned(), key))
}

fn one_of<'a>(request: &'a Value, entry: Option<&str>) -> Result<&'a Value> {
    let proposals = request["proposals"]
        .as_array()
        .ok_or_else(invalid_response)?;
    let mut matching = proposals
        .iter()
        .filter(|proposal| entry.is_none_or(|key| proposal["target"]["key"] == key));
    match (matching.next(), matching.next()) {
        (Some(only), None) => Ok(only),
        (Some(_), Some(_)) => Err(Failure::local(
            CLI_USAGE,
            "The request holds several changes; add the entry's key, such as R-15/K-3.",
        )),
        (None, _) => Err(Failure::local(
            CLI_USAGE,
            "The request holds no such Knowledge proposal.",
        )),
    }
}

pub(super) async fn list(store: &Store, options: ProposalListOptions) -> Result<Outcome> {
    let space = Space::required(store, options.space.as_deref(), KNOWLEDGE_GROUP)?;
    let mut command = format!("knowledge proposals --space {}", space.argument());
    let mut query = Vec::new();
    if let Some(by) = options.by {
        let value = by.as_str().to_owned();
        command.push_str(&format!(" --by {value}"));
        query.push(("by", value));
    }
    if let Some(batch) = options.batch {
        command.push_str(&format!(" --batch {}", output::shell_word(&batch)));
        query.push(("batch", batch));
    }
    if let Some(folder) = options.folder {
        command.push_str(&format!(" --folder {}", output::shell_word(&folder)));
        query.push(("folder", folder));
    }
    let listing = Listing::builder()
        .path(space.path(&[KNOWLEDGE_GROUP, "proposals"])?)
        .command(command)
        .query(query)
        .columns(Vec::new())
        .fields(Vec::new())
        .build();
    let body = read_page(&space.session, &options.page, &listing).await?;
    let reader = AgentReader::from_session(&space.session);
    build_outcome(&listing, reader, body)
}

fn build_outcome(listing: &Listing, reader: AgentReader, body: Value) -> Result<Outcome> {
    let groups = body["items"]
        .as_array()
        .ok_or_else(invalid_response)?
        .clone();
    let mut json_items = groups.clone();
    let mut summary = json!({
        "waits": body["waits"],
        "other_people": body["other_people"],
        "hidden_rules": body["hidden_rules"],
    });
    for field in ["other_people_line", "hidden_rules_line"] {
        if let Some(line) = body.get(field).filter(|value| !value.is_null()) {
            summary[field] = line.clone();
        }
    }
    json_items.push(summary);
    let next = body["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(|cursor| next_page(&listing.command, cursor));
    let mut outcome = Outcome::list(
        json_items,
        ProposalReviewRender {
            reader,
            body,
            groups,
        },
    );
    outcome.next = next;
    Ok(outcome)
}

#[derive(Clone, Debug)]
struct ProposalReviewRender {
    reader: AgentReader,
    body: Value,
    groups: Vec<Value>,
}

impl Render for ProposalReviewRender {
    fn human(&self) -> String {
        let mut sections = Vec::new();
        if let Some(line) = self.body["waits"]["line"].as_str() {
            sections.push(output::safe(line));
        }
        for group in &self.groups {
            sections.push(render_group(&self.reader, group));
        }
        let mut footer = Vec::new();
        if let Some(line) = self.body["other_people_line"].as_str() {
            footer.push(output::safe(line));
        }
        if let Some(line) = self.body["hidden_rules_line"].as_str() {
            footer.push(output::safe(line));
        }
        if self.groups.is_empty() && footer.is_empty() {
            footer.push("No open proposals.".to_owned());
        }
        sections.extend(footer);
        sections.join("\n")
    }
}

fn render_group(reader: &AgentReader, group: &Value) -> String {
    let mut lines = Vec::new();
    let title = output::safe(group["title"].as_str().unwrap_or_default());
    let mut heading = if let Some(key) = group["request"]["key"].as_str() {
        format!("{title} [{}]", output::safe(key))
    } else if let Some(folder) = group["folder"].as_str().filter(|path| !path.is_empty()) {
        format!("{title} ({})", output::safe(folder))
    } else {
        title
    };
    if let Some(viewed) = group["viewed_count"].as_str() {
        heading.push_str(&format!(" · {}", output::safe(viewed)));
    }
    lines.push(heading);
    if let Some(reason) = group["own_party_reason"].as_str() {
        lines.push(format!("  {}", output::safe(reason)));
    }
    if let Some(hidden) = group["hidden_rules_line"].as_str() {
        lines.push(format!("  {}", output::safe(hidden)));
    }
    if let Some(proposals) = group["proposals"].as_array() {
        for proposal in proposals {
            lines.push(render_proposal(reader, proposal));
        }
    }
    lines.join("\n")
}

fn render_proposal(reader: &AgentReader, proposal: &Value) -> String {
    let mut lines = Vec::new();
    let key = output::safe(proposal["entry"]["key"].as_str().unwrap_or_default());
    let title = output::safe(proposal["title"].as_str().unwrap_or_default());
    let path = output::safe(proposal["entry"]["path"].as_str().unwrap_or_default());
    lines.push(format!("  {key} · {title} ({path})"));
    lines.push(format!(
        "    Proposed by: {}",
        format_proposer(reader, &proposal["proposed_by"])
    ));
    if let Some(rationale) = proposal["rationale"].as_str() {
        lines.push(format!("    Rationale: {}", output::safe(rationale)));
    }
    if proposal["out_of_date"].as_bool() == Some(true) {
        let written_for = proposal["written_for"]
            .as_i64()
            .map_or_else(String::new, |v| format!(" (written for version {v})"));
        lines.push(format!("    Out of date{written_for}"));
    }
    if let Some(placement) = proposal["placement"].as_str() {
        lines.push(format!("    Placement: {}", output::safe(placement)));
    }
    if let Some(effects) = proposal["effects"].as_array() {
        for effect in effects.iter().filter_map(Value::as_str) {
            lines.push(format!("    Effect: {}", output::safe(effect)));
        }
    }
    render_change(&mut lines, &proposal["change"]);
    if let Some(hash) = proposal["change"]["hash"].as_str() {
        lines.push(format!("    Hash: {}", output::safe(hash)));
    }
    lines.join("\n")
}

fn format_proposer(reader: &AgentReader, proposer: &Value) -> String {
    let vendor = proposer["vendor"]["name"]
        .as_str()
        .map(|vendor| format!(" ({})", output::safe(vendor)))
        .unwrap_or_default();
    let for_id = proposer["for"]["id"].as_str();
    let for_name = proposer["for"]["name"].as_str().unwrap_or_default();
    let at = output::safe(proposer["at"].as_str().unwrap_or_default());
    if proposer["kind"].as_str() == Some("lorebay") {
        return format!("Lorebay{vendor} for {} at {at}", output::safe(for_name));
    }
    let raw = proposer["name"].as_str().unwrap_or_default();
    let agent = output::safe(&reader.name(raw, for_id, Some(for_name)));
    format!("{agent}{vendor} at {at}")
}

fn render_change(lines: &mut Vec<String>, change: &Value) {
    let difference = &change["difference"];
    if let Some(rows) = difference.as_array() {
        for row in rows.iter().filter_map(Value::as_str) {
            lines.push(format!("    {}", output::multiline(row)));
        }
    } else if let Some(too_large) = difference.get("too_large") {
        lines.push(format!(
            "    Difference too large ({} > {} chars)",
            too_large["size"], too_large["budget"]
        ));
    }
    if let Some(too_large) = change["entry"]["body"].get("too_large") {
        lines.push(format!(
            "    Body too large ({} > {} chars)",
            too_large["size"], too_large["budget"]
        ));
    }
}
