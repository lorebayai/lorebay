use crate::constants::{
    DESTINATION, ITEMS, OUTCOME, OUTCOME_PARTLY_DONE, OUTCOME_WAITING, PARTLY_DONE_EXIT,
    REQUEST_ID, WAITING_EXIT, WAITING_ON,
};
use std::fmt::Debug;
use std::io::{self, IsTerminal, Write};
use std::sync::Arc;

use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::constants::{CLI_CANCELLED, DETAIL, NOTICE};

use crate::args::OutputMode;
use crate::credentials::{ReviewedProposal, Session};
use crate::device::Ending;
use crate::error::{Failure, Result};

pub(crate) trait Render: Debug {
    fn human(&self) -> String;
}

#[derive(Clone, Debug)]
pub(crate) enum AfterOutput {
    EndSignIns(Ending),
    RememberGoalProposal(Box<GoalProposalReviewDelivery>),
    RememberProposal(Box<ProposalReviewDelivery>),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ProposalReviewDelivery {
    session: Session,
    request: Uuid,
    proposal: ReviewedProposal,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalProposalReviewDelivery {
    session: Session,
    request: Uuid,
    version: i64,
}

impl AfterOutput {
    pub async fn run(self) -> Result<()> {
        match self {
            Self::EndSignIns(ending) => ending.run().await,
            Self::RememberGoalProposal(delivery) => {
                delivery
                    .session
                    .remember_goal_proposal(delivery.request, delivery.version)
                    .await
            }
            Self::RememberProposal(delivery) => {
                delivery
                    .session
                    .remember_proposal(delivery.request, delivery.proposal)
                    .await
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Field {
    Multiline(&'static str, String),
    SingleLine(&'static str, String),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Fields {
    pub values: Vec<Field>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Outcome {
    pub body: Value,
    shape: JsonShape,
    pub human: Arc<dyn Render>,
    #[builder(default = None)]
    pub next: Option<String>,
    #[builder(default = Vec::new())]
    pub grouped_next: Vec<(String, String)>,
    #[builder(default = None)]
    pub delivery: Option<(&'static str, Value)>,
    #[builder(default = None)]
    pub notice: Option<String>,
    #[builder(default = None)]
    pub ending: Option<AfterOutput>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Table {
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
    #[builder(default = Vec::new())]
    pub multiline_columns: Vec<usize>,
}

impl Render for Fields {
    fn human(&self) -> String {
        self.values
            .iter()
            .map(|field| match field {
                Field::Multiline(label, value) => format!("{label}: {}", multiline(value)),
                Field::SingleLine(label, value) => format!("{label}: {}", safe(value)),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Outcome {
    pub fn recovered_decision(body: &Value) -> Option<Self> {
        (body["state"] == "accepted" && body["key"].is_string())
            .then(|| Self::sentence(body.clone(), "Your decision was accepted.".to_owned()))
    }

    pub fn new(body: Value, human: impl Render + 'static) -> Self {
        Self {
            body,
            shape: JsonShape::Record,
            human: Arc::new(human),
            next: None,
            grouped_next: Vec::new(),
            delivery: None,
            notice: None,
            ending: None,
        }
    }

    pub fn list(items: Vec<Value>, human: impl Render + 'static) -> Self {
        let mut outcome = Self::new(Value::Array(items), human);
        outcome.shape = JsonShape::List;
        outcome
    }

    pub fn streamed() -> Self {
        Self::streamed_with_code(0)
    }

    pub fn streamed_with_code(code: u8) -> Self {
        let mut outcome = Self::plain(String::new());
        outcome.shape = JsonShape::Streamed(code);
        outcome
    }

    pub fn with_human_footer(mut self, line: String) -> Self {
        self.human = shared(
            Stack::builder()
                .parts(vec![
                    self.human,
                    shared(Sentence::builder().text(line).build()),
                ])
                .separator("\n")
                .build(),
        );
        self
    }

    pub fn with_human_header(mut self, line: String) -> Self {
        self.human = shared(
            Stack::builder()
                .parts(vec![
                    shared(Sentence::builder().text(line).build()),
                    self.human,
                ])
                .separator("\n")
                .build(),
        );
        self
    }

    /// A record whose human form is its own lines.
    pub fn text(body: Value, text: String) -> Self {
        Self::new(body, PlainText(text))
    }

    pub fn plain(text: String) -> Self {
        let mut outcome = Self::new(json!(text), PlainText(text));
        outcome.shape = JsonShape::Plain;
        outcome
    }

    pub fn followed_by(self, then: Self) -> Self {
        let human = Stack::builder()
            .parts(vec![self.human, then.human])
            .separator("\n\n")
            .build();
        let mut outcome = Self::list(vec![self.body, then.body], human);
        outcome.notice = match (self.notice, then.notice) {
            (Some(first), Some(second)) => Some(compose_notice_text(Some(&first), &second)),
            (first, second) => first.or(second),
        };
        outcome.ending = self.ending.or(then.ending);
        outcome
    }

    pub fn with_notice(mut self, notice: &str) -> Self {
        if notice.is_empty() {
            return self;
        }
        match self.shape {
            JsonShape::List => {
                self.notice = Some(compose_notice_text(self.notice.as_deref(), notice));
            }
            _ => {
                if let Some(record) = self.body.as_object_mut() {
                    let existing = record.get(NOTICE).and_then(Value::as_str);
                    record.insert(
                        NOTICE.to_owned(),
                        json!(compose_notice_text(existing, notice)),
                    );
                } else {
                    self.notice = Some(compose_notice_text(self.notice.as_deref(), notice));
                }
            }
        }
        self
    }

    pub fn sentence(body: Value, text: impl Into<String>) -> Self {
        Self::new(body, Sentence::builder().text(text).build())
    }

    pub fn completion_with_body(body: Value, message: &'static str) -> Self {
        Self::new(body, Completion::builder().message(message).build())
    }

    pub fn completion(message: &'static str) -> Self {
        Self::new(
            json!({(DETAIL): message}),
            Completion::builder().message(message).build(),
        )
    }
}

impl Render for Table {
    fn human(&self) -> String {
        let mut lines = vec![self.columns.join(COLUMN_SEPARATOR)];
        lines.extend(self.rows.iter().map(|row| {
            row.iter()
                .enumerate()
                .map(|(index, cell)| {
                    if self.multiline_columns.contains(&index) {
                        multiline(cell)
                    } else {
                        safe(cell)
                    }
                })
                .collect::<Vec<_>>()
                .join(COLUMN_SEPARATOR)
        }));
        lines.join("\n")
    }
}

pub(crate) fn success(mode: OutputMode, outcome: Outcome) -> Result<u8> {
    if let JsonShape::Streamed(code) = outcome.shape {
        return Ok(code);
    }
    let mut stdout = io::stdout().lock();
    if matches!(outcome.shape, JsonShape::Plain) {
        writeln!(stdout, "{}", outcome.human.human())?;
        return Ok(0);
    }
    if let Some(code) = write_receipt(&mut stdout, mode, &outcome)? {
        if matches!(mode, OutputMode::Human) {
            write_delivery_text(&mut stdout, &outcome)?;
            write_notice_text(&mut stdout, &outcome)?;
        }
        return Ok(code);
    }
    match mode {
        OutputMode::Human => {
            writeln!(stdout, "{}", outcome.human.human())?;
            write_delivery_text(&mut stdout, &outcome)?;
            write_notice_text(&mut stdout, &outcome)?;
            write_removed_hints(&outcome.body)?;
            if let Some(next) = outcome.next {
                hint(&format!("Next page: {next}"))?;
            }
            for (group, next) in outcome.grouped_next {
                hint(&format!("Next page ({group}): {next}"))?;
            }
        }
        OutputMode::Json => {
            if matches!(outcome.shape, JsonShape::List) {
                if let Some(items) = outcome.body.as_array() {
                    for item in items {
                        writeln!(stdout, "{item}")?;
                    }
                }
                if let Some(notice) = outcome.notice {
                    writeln!(stdout, "{}", json!({ (NOTICE): notice }))?;
                }
                if let Some((key, value)) = outcome.delivery {
                    writeln!(stdout, "{}", json!({ key: value }))?;
                }
            } else {
                writeln!(stdout, "{}", outcome.body)?;
            }
            for next in outcome
                .next
                .into_iter()
                .chain(outcome.grouped_next.into_iter().map(|(_, next)| next))
            {
                writeln!(stdout, "{}", json!({"next": format!("{next} --json")}))?;
            }
        }
    }
    stdout.flush()?;
    Ok(0)
}

pub(crate) fn failure(mode: OutputMode, error: &Failure) -> Result<()> {
    let text = match mode {
        OutputMode::Human => match error {
            Failure::Usage(_) => multiline(&error.human()).trim_end_matches('\n').to_owned(),
            _ => safe(&error.human()),
        },
        OutputMode::Json => error.body().to_string(),
    };
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{text}")?;
    stderr.flush()?;
    Ok(())
}

pub(crate) fn help(text: &str) -> Result<()> {
    write!(io::stdout().lock(), "{text}")?;
    Ok(())
}

pub(crate) fn hint(text: &str) -> Result<()> {
    writeln!(io::stderr().lock(), "{}", safe(text))?;
    Ok(())
}

pub(crate) fn hint_multiline(text: &str) -> Result<()> {
    writeln!(io::stderr().lock(), "{}", multiline(text))?;
    Ok(())
}

fn find_delivery(body: &Value) -> Option<(&'static str, &Value)> {
    ["session_start", "space_context"]
        .into_iter()
        .find_map(|key| {
            body.get(key)
                .filter(|value| value.is_object())
                .map(|value| (key, value))
        })
}

pub(crate) fn extract_delivery(body: &Value) -> Option<(&'static str, Value)> {
    find_delivery(body).map(|(key, value)| (key, value.clone()))
}

pub(crate) fn extract_notice(body: &Value) -> Option<String> {
    body.get(NOTICE)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

pub(crate) fn format_removed_item(item: &Value) -> Option<String> {
    let field = item.get("field")?.as_str()?;
    let kind = item.get("kind")?.as_str()?;
    let count = item.get("count")?.as_u64()?;
    let line = item.get("line")?.as_u64()?;
    if field == "summary" {
        return Some(match (kind, count) {
            ("hidden", 1) => "1 hidden character removed from the summary.".to_owned(),
            ("hidden", count) => format!("{count} hidden characters removed from the summary."),
            ("secret", 1) => "1 secret removed from the summary. Rotate it.".to_owned(),
            ("secret", count) => format!("{count} secrets removed from the summary. Rotate them."),
            _ => return None,
        });
    }
    Some(match (kind, count) {
        ("hidden", 1) => format!("1 hidden character removed on line {line}."),
        ("hidden", count) => format!("{count} hidden characters removed on line {line}."),
        ("secret", 1) => {
            format!("1 secret removed from Personal context on line {line}. Rotate it.")
        }
        ("secret", count) => {
            format!("{count} secrets removed from Personal context on line {line}. Rotate them.")
        }
        _ => return None,
    })
}

pub(crate) fn confirm(action: &str, target: &str) -> Result<()> {
    let mut answer = String::new();
    if io::stdin().is_terminal() {
        hint(&format!("{action} {target}? [y/N]"))?;
        io::stdin().read_line(&mut answer)?;
    }
    if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(Failure::local(
            CLI_CANCELLED,
            "This needs confirming. Run it again with --yes.",
        ))
    }
}

pub(crate) fn csv(text: &str) -> String {
    escape(text, &['\r', '\n', '\t'])
}

pub(crate) fn safe(text: &str) -> String {
    escape(text, &[])
}

pub(crate) fn shell_word(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[derive(Clone, Debug)]
enum JsonShape {
    List,
    Plain,
    Record,
    Streamed(u8),
}

#[derive(Clone, Debug)]
pub(crate) struct PlainText(pub String);

impl Render for PlainText {
    fn human(&self) -> String {
        multiline(&self.0)
    }
}

const COLUMN_SEPARATOR: &str = "\t";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Completion {
    message: &'static str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Sentence {
    text: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Stack {
    parts: Vec<Arc<dyn Render>>,
    separator: &'static str,
}

impl Render for Sentence {
    fn human(&self) -> String {
        safe(&self.text)
    }
}

impl Render for Stack {
    fn human(&self) -> String {
        self.parts
            .iter()
            .map(|part| part.human())
            .collect::<Vec<_>>()
            .join(self.separator)
    }
}

impl Render for Completion {
    fn human(&self) -> String {
        self.message.to_owned()
    }
}

fn shared(human: impl Render + 'static) -> Arc<dyn Render> {
    Arc::new(human)
}

fn escape(text: &str, keep: &[char]) -> String {
    text.chars()
        .flat_map(|c| {
            if is_terminal_control(c) && !keep.contains(&c) {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

pub(crate) fn notice_say(body: &Value) -> Option<&str> {
    body.get("id")
        .is_none()
        .then(|| body["say"].as_str())
        .flatten()
}

pub(crate) fn multiline(text: &str) -> String {
    escape(text, &['\n', '\t'])
}

fn is_terminal_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}')
}

fn write_receipt(
    stdout: &mut impl Write,
    mode: OutputMode,
    outcome: &Outcome,
) -> Result<Option<u8>> {
    let body = &outcome.body;
    let (code, receipt) = match body.get(OUTCOME).and_then(Value::as_str) {
        Some(OUTCOME_WAITING) => (WAITING_EXIT, waiting_receipt(body)),
        Some(OUTCOME_PARTLY_DONE) => (PARTLY_DONE_EXIT, partly_done_receipt(body)),
        _ => return Ok(None),
    };
    match mode {
        OutputMode::Human => {
            let receipt = if receipt.is_empty() {
                outcome.human.human()
            } else {
                receipt
            };
            writeln!(stdout, "{receipt}")?;
        }
        OutputMode::Json => writeln!(stdout, "{body}")?,
    }
    Ok(Some(code))
}

fn waiting_receipt(body: &Value) -> String {
    if notice_say(body).is_some() {
        return receipt_value(&body["say"]);
    }
    [
        (WAITING_ON, "Waiting on"),
        (DESTINATION, "Destination"),
        (REQUEST_ID, "Request ID"),
        (DETAIL, "Detail"),
    ]
    .into_iter()
    .filter_map(|(field, label)| {
        body.get(field)
            .filter(|value| !value.is_null())
            .map(|value| format!("{label}: {}", receipt_value(value)))
    })
    .collect::<Vec<_>>()
    .join("\n")
}

fn partly_done_receipt(body: &Value) -> String {
    body.get(ITEMS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| {
            let outcome = item
                .get(OUTCOME)
                .and_then(Value::as_str)
                .unwrap_or_default();
            let result = if outcome == "refused" {
                item.get(DETAIL).filter(|value| !value.is_null())
            } else {
                item.get("result")
                    .filter(|value| !value.is_null())
                    .or_else(|| item.get("id").filter(|value| !value.is_null()))
            };
            format!(
                "{}: {}",
                safe(outcome),
                receipt_value(result.unwrap_or(item))
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn receipt_value(value: &Value) -> String {
    safe(
        &value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned),
    )
}

pub(crate) fn write_removed_hints(body: &Value) -> Result<()> {
    let removed = body
        .get("removed_text")
        .and_then(Value::as_array)
        .or_else(|| body.get("removed").and_then(Value::as_array))
        .or_else(|| {
            body.pointer("/requests/0/removed")
                .and_then(Value::as_array)
        });
    if let Some(removed) = removed {
        for item in removed {
            if let Some(line) = item.as_str() {
                hint(line)?;
            } else if let Some(line) = format_removed_item(item) {
                hint(&line)?;
            }
        }
    }
    Ok(())
}

fn write_delivery_text(stdout: &mut impl Write, outcome: &Outcome) -> Result<()> {
    let delivery = outcome
        .delivery
        .as_ref()
        .map(|(_, value)| value)
        .or_else(|| find_delivery(&outcome.body).map(|(_, value)| value))
        .or_else(|| {
            outcome
                .body
                .as_array()
                .and_then(|items| items.iter().find_map(find_delivery))
                .map(|(_, value)| value)
        });
    if let Some(text) = delivery
        .and_then(|value| value.get("text"))
        .and_then(Value::as_str)
    {
        writeln!(stdout, "\n{}", multiline(text))?;
    }
    Ok(())
}

fn compose_notice_text(existing: Option<&str>, added: &str) -> String {
    match existing.filter(|text| !text.is_empty()) {
        Some(earlier) if earlier == added || earlier.contains(added) => earlier.to_owned(),
        Some(earlier) => format!("{earlier} {added}"),
        None => added.to_owned(),
    }
}

fn push_unique_notice<'a>(notices: &mut Vec<&'a str>, text: &'a str) {
    if !text.is_empty() && !notices.contains(&text) {
        notices.push(text);
    }
}

fn collect_outcome_notices(outcome: &Outcome) -> Vec<&str> {
    let mut notices = Vec::new();
    if let Some(notice) = outcome.notice.as_deref() {
        push_unique_notice(&mut notices, notice);
    }
    if let Some(notice) = outcome.body.get(NOTICE).and_then(Value::as_str) {
        push_unique_notice(&mut notices, notice);
    }
    if let Some(items) = outcome.body.as_array() {
        for item in items {
            if let Some(notice) = item.get(NOTICE).and_then(Value::as_str) {
                push_unique_notice(&mut notices, notice);
            }
        }
    }
    notices
}

fn write_notice_text(stdout: &mut impl Write, outcome: &Outcome) -> Result<()> {
    for notice in collect_outcome_notices(outcome) {
        writeln!(stdout, "{}", multiline(notice))?;
    }
    Ok(())
}
