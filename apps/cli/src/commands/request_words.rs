use std::iter::once;

use chrono::{DateTime, Local};
use serde_json::Value;

use crate::output::{self, Field};

use super::goals::attributed_text;
use super::tasks::multiline_indent;
use super::{display_time, display_value, is_agent_clocks, person_name};

/// What a request asks, in its asker's words; a Knowledge request says it in its proposals.
pub(super) fn words_fields(request: &Value) -> Vec<Field> {
    let words = &request["words"];
    let mut fields = if let Some(erased_at) = words["erased_at"].as_str() {
        let date = DateTime::parse_from_rfc3339(erased_at).map_or_else(
            |_| output::safe(erased_at),
            |at| at.with_timezone(&Local).format("%b %-d").to_string(),
        );
        vec![Field::SingleLine("Knowledge", format!("Erased · {date}"))]
    } else if words["question"].is_string() {
        question_fields(words)
    } else if words["action"].is_string() {
        approval_fields(words)
    } else if words["headline"].is_string() {
        vec![result_field(request, words)]
    } else if words["checks"].is_array() {
        check_fields(words)
    } else if let Some(goal) = words["proposals"]
        .as_array()
        .and_then(|p| p.first())
        .and_then(|p| p.get("goal"))
        .filter(|goal| goal.is_object())
    {
        vec![Field::Multiline(
            "Proposed goal",
            format!("\n{}", super::goals::goal_lines(goal).join("\n")),
        )]
    } else {
        return Vec::new();
    };
    fields.insert(0, asker_field(request));
    fields
}

/// What a proposal changes in its entry, as the server words it.
pub(super) fn change_field(words: &Value, proposal: &Value) -> Option<Field> {
    if proposal["action"] == "create" {
        return None;
    }
    let lines = words["proposals"]
        .as_array()?
        .iter()
        .find(|item| item["id"] == proposal["id"])?["difference"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .map(readable_change)
        .collect::<String>();
    (!lines.is_empty()).then_some(Field::Multiline("Change", lines))
}

fn readable_change(line: &str) -> String {
    let (mut before, mut after) = (String::new(), String::new());
    let mut end: Option<&str> = None;
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        let escaped = rest.strip_prefix('\\').and_then(|text| {
            ["\\", "{+", "+}", "[-", "-]"]
                .into_iter()
                .find(|token| text.starts_with(token))
        });
        let text = if let Some(token) = escaped {
            rest = &rest[1 + token.len()..];
            token
        } else if let Some(close) = end.filter(|close| rest.starts_with(*close)) {
            rest = &rest[close.len()..];
            end = None;
            continue;
        } else if end.is_none() && (rest.starts_with("{+") || rest.starts_with("[-")) {
            end = Some(if ch == '{' { "+}" } else { "-]" });
            rest = &rest[2..];
            continue;
        } else {
            let (text, tail) = rest.split_at(ch.len_utf8());
            rest = tail;
            text
        };
        if end != Some("+}") {
            before.push_str(text);
        }
        if end != Some("-]") {
            after.push_str(text);
        }
    }
    if before == after {
        return format!("\n  {}", multiline_indent(&after));
    }
    before
        .split('\n')
        .map(|line| format!("\n  - {line}"))
        .chain(after.split('\n').map(|line| format!("\n  + {line}")))
        .collect()
}

/// What a confirmation rests on: each check, then its evidence.
fn check_fields(words: &Value) -> Vec<Field> {
    let checks = words["checks"].as_array().into_iter().flatten();
    checks
        .flat_map(|check| {
            let line = format!(
                "{} · {} · {}",
                display_value(&check["key"]),
                attributed_text(&check["wording"]),
                display_value(&check["source"])
            );
            let evidence = check["evidence"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|line| Field::SingleLine("Evidence", display_value(line)));
            once(Field::SingleLine("Check", line)).chain(evidence)
        })
        .collect()
}

fn asker_field(request: &Value) -> Field {
    if request["asker"]["kind"] != "agent" {
        let left = request["asker"]["former"] == true;
        return Field::SingleLine("Asked by", person_name(&request["requested_by"], left));
    }
    let agent = request["asker"]["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .unwrap_or("an agent");
    Field::SingleLine("Asked by", agent.to_owned())
}

fn question_fields(words: &Value) -> Vec<Field> {
    let mut fields: Vec<_> = text_field("Question", &words["question"])
        .into_iter()
        .collect();
    fields.extend(
        words["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|option| {
                let recommended = if option["recommended"] == true {
                    " (recommended)"
                } else {
                    ""
                };
                let line = format!(
                    "{}{recommended} · {}",
                    display_value(&option["label"]),
                    display_value(&option["id"])
                );
                Field::SingleLine("Option", line)
            }),
    );
    fields.extend(text_field("Why", &words["why"]));
    fields.extend(text_field("Meanwhile", &words["meanwhile"]));
    let fallback = &words["if_no_answer"];
    if let Some(text) = fallback["text"].as_str() {
        let by = if is_agent_clocks() {
            display_time(&fallback["by"])
        } else {
            display_value(&fallback["by"])
        };
        let line = format!("{} · by {}", multiline_indent(text), output::safe(&by));
        fields.push(Field::Multiline("If no answer", line));
    }
    fields
}

fn approval_fields(words: &Value) -> Vec<Field> {
    let label = if words["server_worded"] == true {
        "Asks to"
    } else {
        "Asks to do, in its own words"
    };
    let mut fields: Vec<_> = text_field(label, &words["action"]).into_iter().collect();
    let values = words["values"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|value| {
            format!(
                "\n  {}: {}",
                output::safe(&display_value(&value["name"])),
                display_value(&value["value"]).replace('\n', "\n    ")
            )
        })
        .collect::<String>();
    if !values.is_empty() {
        fields.push(Field::Multiline("Values", values));
    }
    fields.extend(text_field("Meanwhile", &words["meanwhile"]));
    fields
}

fn result_field(request: &Value, words: &Value) -> Field {
    let task = request["target"]["key"]
        .as_str()
        .or_else(|| request["from_task_key"].as_str())
        .map_or_else(String::new, |key| format!(" of {}", output::safe(key)));
    let line = format!(
        "version {}{task}: {}",
        output::safe(&display_value(&words["version"])),
        multiline_indent(&display_value(&words["headline"]))
    );
    Field::Multiline("Result to review", line)
}

/// A row of the asker's text, indented so that no line of it reads as another row.
fn text_field(label: &'static str, text: &Value) -> Option<Field> {
    text.as_str()
        .map(|text| Field::Multiline(label, multiline_indent(text)))
}
