use std::fmt::Debug;
use std::io::{self, IsTerminal, Write};
use std::sync::Arc;

use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use crate::constants::{CLI_CANCELLED, DETAIL, NOTICE};

use crate::args::OutputMode;
use crate::error::{Failure, Result};

pub(crate) trait Render: Debug {
    fn human(&self) -> String;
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
    pub fn new(body: Value, human: impl Render + 'static) -> Self {
        Self {
            body,
            shape: JsonShape::Record,
            human: Arc::new(human),
            next: None,
            grouped_next: Vec::new(),
        }
    }

    pub fn list(items: Vec<Value>, human: impl Render + 'static) -> Self {
        let mut outcome = Self::new(Value::Array(items), human);
        outcome.shape = JsonShape::List;
        outcome
    }

    pub fn streamed() -> Self {
        let mut outcome = Self::plain(String::new());
        outcome.shape = JsonShape::Streamed;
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
        Self::list(vec![self.body, then.body], human)
    }

    pub fn with_notice(mut self, notice: &str) -> Self {
        let record = match &mut self.body {
            Value::Array(items) => items.last_mut(),
            body => Some(body),
        };
        if let Some(Value::Object(record)) = record {
            let text = match record.get(NOTICE).and_then(Value::as_str) {
                Some(earlier) => format!("{earlier} {notice}"),
                None => notice.to_owned(),
            };
            record.insert(NOTICE.to_owned(), json!(text));
        }
        let sentence: Arc<dyn Render> = Arc::new(Sentence::builder().text(notice).build());
        let human = Stack::builder()
            .parts(vec![self.human, sentence])
            .separator("\n")
            .build();
        Self {
            body: self.body,
            shape: self.shape,
            human: shared(human),
            next: self.next,
            grouped_next: self.grouped_next,
        }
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

pub(crate) fn success(mode: OutputMode, outcome: Outcome) -> Result<()> {
    if matches!(outcome.shape, JsonShape::Streamed) {
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    if matches!(outcome.shape, JsonShape::Plain) {
        writeln!(stdout, "{}", outcome.human.human())?;
        return Ok(());
    }
    match mode {
        OutputMode::Human => {
            writeln!(stdout, "{}", outcome.human.human())?;
            if let Some(removed) = outcome.body.get("removed").and_then(Value::as_array) {
                for line in removed.iter().filter_map(Value::as_str) {
                    hint(line)?;
                }
            }
            if let Some(next) = outcome.next {
                hint(&format!("Next page: {next}"))?;
            }
        }
        OutputMode::Json => {
            if matches!(outcome.shape, JsonShape::List) {
                if let Some(items) = outcome.body.as_array() {
                    for item in items {
                        writeln!(stdout, "{item}")?;
                    }
                }
            } else {
                writeln!(stdout, "{}", outcome.body)?;
            }
            if let Some(next) = outcome.next {
                writeln!(stdout, "{}", json!({"next": format!("{next} --json")}))?;
            }
        }
    }
    let mode_arg = match mode {
        OutputMode::Human => "",
        OutputMode::Json => " --json",
    };
    for (group, next) in outcome.grouped_next {
        hint(&format!("Next page ({group}): {next}{mode_arg}"))?;
    }
    Ok(())
}

pub(crate) fn failure(mode: OutputMode, error: &Failure) {
    let text = match mode {
        OutputMode::Human => match error {
            Failure::Usage(_) => multiline(&error.human()).trim_end_matches('\n').to_owned(),
            _ => safe(&error.human()),
        },
        OutputMode::Json => error.body().to_string(),
    };
    let _ = writeln!(io::stderr().lock(), "{text}");
}

pub(crate) fn help(text: &str) -> Result<()> {
    write!(io::stdout().lock(), "{text}")?;
    Ok(())
}

pub(crate) fn hint(text: &str) -> Result<()> {
    writeln!(io::stderr().lock(), "{}", safe(text))?;
    Ok(())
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
    Streamed,
}

#[derive(Clone, Debug)]
struct PlainText(String);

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

fn multiline(text: &str) -> String {
    escape(text, &['\n', '\t'])
}

fn is_terminal_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}')
}
