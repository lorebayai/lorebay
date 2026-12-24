use serde_json::Value;

use crate::output::{self, Field};

use super::display_value;
use super::tasks::multiline_indent;

/// What a request asks, in its asker's words; a Knowledge request says it in its proposals.
pub(super) fn words_fields(request: &Value) -> Vec<Field> {
    let words = &request["words"];
    let mut fields = if words["question"].is_string() {
        question_fields(words)
    } else if words["action"].is_string() {
        approval_fields(words)
    } else if words["headline"].is_string() {
        vec![result_field(request, words)]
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
        .map(|line| format!("\n  {}", multiline_indent(line)))
        .collect::<String>();
    (!lines.is_empty()).then_some(Field::Multiline("Change", lines))
}

fn asker_field(request: &Value) -> Field {
    let person = display_value(&request["requested_by"]);
    let agent = request["asker"]["name"]
        .as_str()
        .filter(|name| request["asker"]["kind"] == "agent" && !name.is_empty());
    let asker = agent.map_or_else(|| person.clone(), |agent| format!("{agent} for {person}"));
    Field::SingleLine("Asked by", asker)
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
        let line = format!(
            "{} · by {}",
            multiline_indent(text),
            display_value(&fallback["by"])
        );
        fields.push(Field::Multiline("If no answer", line));
    }
    fields
}

fn approval_fields(words: &Value) -> Vec<Field> {
    let mut fields: Vec<_> = text_field("Asks to do, in its own words", &words["action"])
        .into_iter()
        .collect();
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
        .map_or_else(String::new, |key| format!(" of {key}"));
    let line = format!(
        "version {}{task}: {}",
        display_value(&words["version"]),
        multiline_indent(&display_value(&words["headline"]))
    );
    Field::Multiline("Result to review", line)
}

/// A row of the asker's text, indented so that no line of it reads as another row.
fn text_field(label: &'static str, text: &Value) -> Option<Field> {
    text.as_str()
        .map(|text| Field::Multiline(label, multiline_indent(text)))
}
