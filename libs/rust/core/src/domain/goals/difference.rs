use std::collections::HashMap;

use lorebay_messages::{Value, message};
use sea_orm::DatabaseTransaction;

use super::GoalError;
use super::change::{Draft, check_meaning_changed, text_words};
use crate::entity::{space_goal_term_check, space_goal_terms};
use crate::messages;

pub(super) fn reworded(base: &Draft, draft: &Draft) -> bool {
    draft.checks.iter().any(|check| {
        base.checks
            .iter()
            .any(|old| old.check_id == check.check_id && check_meaning_changed(old, check))
    })
}

pub(in crate::domain) async fn named_lines(
    tx: &DatabaseTransaction,
    tenant: &str,
    base: &Draft,
    draft: &Draft,
) -> Result<Vec<String>, GoalError> {
    let mut ids = Vec::new();
    for value in [base, draft] {
        ids.extend(
            value
                .terms
                .gates
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|gate| gate["person_id"].as_str().map(str::to_owned)),
        );
        ids.extend(
            value
                .checks
                .iter()
                .filter_map(|check| check.decider_person_id.map(|id| id.to_string())),
        );
    }
    let names = crate::people_names(tx, tenant, &ids).await?;
    lines(base, draft, &names)
}

fn lines(
    base: &Draft,
    draft: &Draft,
    names: &HashMap<String, String>,
) -> Result<Vec<String>, GoalError> {
    let mut lines = terms_lines(&base.terms, &draft.terms);
    for check in &draft.checks {
        let key = check_key(draft, check);
        if let Some(old) = base
            .checks
            .iter()
            .find(|old| old.check_id == check.check_id)
        {
            check_lines(&mut lines, &key, (old, check), names)?;
        } else {
            added_check_lines(&mut lines, &key, check, names)?;
        }
    }
    for old in base
        .checks
        .iter()
        .filter(|old| !draft.checks.iter().any(|c| c.check_id == old.check_id))
    {
        lines.push(add_remove(
            &check_key(base, old),
            &attributed_words(Some(&old.wording)),
            false,
        ));
    }
    gates_lines(&mut lines, &base.terms.gates, &draft.terms.gates, names)?;
    Ok(lines)
}

#[derive(PartialEq, Eq)]
enum Part<'a> {
    Inferred(&'a str),
    Quoted(&'a str, Option<&'a str>),
}

#[derive(Clone, Copy)]
enum PartStyle {
    Plain,
    WithAuthor,
}

#[derive(Clone, Copy)]
enum Tag {
    Easier,
    Harder,
    Neutral,
    Reworded,
}

fn terms_lines(a: &space_goal_terms::Model, b: &space_goal_terms::Model) -> Vec<String> {
    let mut lines = Vec::new();
    changed(
        &mut lines,
        &label("title"),
        (&a.title, &b.title),
        Tag::Neutral,
    );
    for (field, before, after) in [
        (label("outcome"), Some(&a.outcome), Some(&b.outcome)),
        (
            label("constraints"),
            a.constraints.as_ref(),
            b.constraints.as_ref(),
        ),
        (
            label("budget_words"),
            a.budget_words.as_ref(),
            b.budget_words.as_ref(),
        ),
    ] {
        changed_attributed(&mut lines, &field, (before, after), Tag::Neutral);
    }
    schedule_lines(&mut lines, a, b);
    changed(
        &mut lines,
        &label("budget"),
        (&budget(a), &budget(b)),
        budget_tag(a, b),
    );
    lines
}

fn schedule_lines(
    lines: &mut Vec<String>,
    a: &space_goal_terms::Model,
    b: &space_goal_terms::Model,
) {
    changed(
        lines,
        &label("deadline"),
        (
            a.deadline.as_deref().unwrap_or_default(),
            b.deadline.as_deref().unwrap_or_default(),
        ),
        deadline_tag(a.deadline.as_deref(), b.deadline.as_deref()),
    );
    let cadence = |value: &str| {
        ["daily", "weekly", "two_weeks", "monthly"]
            .iter()
            .position(|v| *v == value)
    };
    changed(
        lines,
        &label("cadence"),
        (&a.cadence, &b.cadence),
        if cadence(&b.cadence) > cadence(&a.cadence) {
            Tag::Easier
        } else {
            Tag::Harder
        },
    );
    changed(
        lines,
        &label("period"),
        (
            a.period.as_deref().unwrap_or_default(),
            b.period.as_deref().unwrap_or_default(),
        ),
        Tag::Neutral,
    );
}

fn deadline_tag(before: Option<&str>, after: Option<&str>) -> Tag {
    match (before, after) {
        (None, Some(_)) => Tag::Harder,
        (Some(_), None) => Tag::Easier,
        (Some(a), Some(b)) if b > a => Tag::Easier,
        (Some(a), Some(b)) if b < a => Tag::Harder,
        _ => Tag::Neutral,
    }
}

fn budget_tag(a: &space_goal_terms::Model, b: &space_goal_terms::Model) -> Tag {
    match (
        a.budget_amount.zip(a.budget_unit.as_deref()),
        b.budget_amount.zip(b.budget_unit.as_deref()),
    ) {
        (None, Some(_)) => Tag::Harder,
        (Some(_), None) => Tag::Easier,
        (Some((before, before_unit)), Some((after, after_unit))) => {
            if before_unit != after_unit {
                Tag::Neutral
            } else if after > before {
                Tag::Easier
            } else {
                Tag::Harder
            }
        }
        (None, None) => Tag::Neutral,
    }
}

fn added_check_lines(
    lines: &mut Vec<String>,
    key: &str,
    check: &space_goal_term_check::Model,
    names: &HashMap<String, String>,
) -> Result<(), GoalError> {
    lines.push(add_remove(
        key,
        &attributed_words(Some(&check.wording)),
        true,
    ));
    changed_attributed(
        lines,
        &format!("{key} {}", label("evidence")),
        (None, check.evidence_needed.as_ref()),
        Tag::Neutral,
    );
    if check.kind != "pass_fail" {
        changed(
            lines,
            &format!("{key} {}", label("kind")),
            ("", &check.kind),
            Tag::Neutral,
        );
    }
    if let Some(decider) = check.decider_person_id {
        changed(
            lines,
            &format!("{key} {}", label("decider")),
            (
                "",
                names.get(&decider.to_string()).ok_or(GoalError::NotFound)?,
            ),
            Tag::Neutral,
        );
    }
    if check.kind == "target" {
        changed(
            lines,
            &format!("{key} {}", label("target")),
            ("", &target(check)),
            Tag::Neutral,
        );
    }
    Ok(())
}

fn check_lines(
    lines: &mut Vec<String>,
    key: &str,
    (a, b): (&space_goal_term_check::Model, &space_goal_term_check::Model),
    names: &HashMap<String, String>,
) -> Result<(), GoalError> {
    changed_attributed(
        lines,
        key,
        (Some(&a.wording), Some(&b.wording)),
        Tag::Reworded,
    );
    changed_attributed(
        lines,
        &format!("{key} {}", label("evidence")),
        (a.evidence_needed.as_ref(), b.evidence_needed.as_ref()),
        Tag::Neutral,
    );
    for (field, before, after) in [
        ("kind", a.kind.clone(), b.kind.clone()),
        ("target", target(a), target(b)),
    ] {
        changed(
            lines,
            &format!("{key} {}", label(field)),
            (&before, &after),
            Tag::Reworded,
        );
    }
    if a.decider_person_id != b.decider_person_id {
        let name = |id: Option<uuid::Uuid>| -> Result<&str, GoalError> {
            id.map(|id| {
                names
                    .get(&id.to_string())
                    .map(String::as_str)
                    .ok_or(GoalError::NotFound)
            })
            .transpose()
            .map(Option::unwrap_or_default)
        };
        lines.push(difference_line(
            &format!("{key} {}", label("decider")),
            name(a.decider_person_id)?,
            name(b.decider_person_id)?,
            Tag::Reworded,
        ));
    }
    Ok(())
}

fn gates_lines(
    lines: &mut Vec<String>,
    before: &serde_json::Value,
    after: &serde_json::Value,
    names: &HashMap<String, String>,
) -> Result<(), GoalError> {
    for (index, gate) in after.as_array().into_iter().flatten().enumerate() {
        let Some(old) = before
            .as_array()
            .and_then(|gates| gates.iter().find(|old| old["id"] == gate["id"]))
        else {
            continue;
        };
        let key = format!("{} {}", label("gate"), index + 1);
        changed_attributed(
            lines,
            &key,
            (old.get("wording"), gate.get("wording")),
            Tag::Neutral,
        );
        if old["person_id"] != gate["person_id"] {
            let name = |gate: &serde_json::Value| {
                gate["person_id"]
                    .as_str()
                    .and_then(|id| names.get(id))
                    .ok_or(GoalError::NotFound)
            };
            lines.push(difference_line(
                &format!("{key} {}", label("decider")),
                name(old)?,
                name(gate)?,
                Tag::Neutral,
            ));
        }
    }
    for (from, to, adding) in [(before, after, true), (after, before, false)] {
        for gate in to.as_array().into_iter().flatten().filter(|g| {
            from.as_array()
                .is_none_or(|old| !old.iter().any(|o| o["id"] == g["id"]))
        }) {
            lines.push(add_remove(
                &label("gate"),
                &attributed_words(gate.get("wording")),
                adding,
            ));
            if adding && let Some(person) = gate["person_id"].as_str() {
                changed(
                    lines,
                    &format!("{} {}", label("gate"), label("decider")),
                    ("", names.get(person).ok_or(GoalError::NotFound)?),
                    Tag::Neutral,
                );
            }
        }
    }
    Ok(())
}

fn check_key(draft: &Draft, check: &space_goal_term_check::Model) -> String {
    draft
        .identities
        .iter()
        .find(|id| id.id == check.check_id)
        .map_or_else(
            || check.check_id.to_string(),
            |id| format!("C-{}", id.number),
        )
}

fn budget(terms: &space_goal_terms::Model) -> String {
    format!(
        "{} {}",
        terms
            .budget_amount
            .map(|amount| amount.to_string())
            .unwrap_or_default(),
        terms.budget_unit.as_deref().unwrap_or_default()
    )
    .trim()
    .into()
}

fn target(check: &space_goal_term_check::Model) -> String {
    if check.kind != "target" {
        return String::new();
    }
    format!(
        "{}: {} → {} {} ({})",
        check.target_name.as_deref().unwrap_or_default(),
        check
            .target_baseline
            .map(|n| n.to_string())
            .unwrap_or_default(),
        check
            .target_value
            .map(|n| n.to_string())
            .unwrap_or_default(),
        check.target_unit.as_deref().unwrap_or_default(),
        check.target_direction.as_deref().unwrap_or_default()
    )
}

fn words(value: Option<&serde_json::Value>) -> String {
    value.and_then(|v| text_words(v).ok()).unwrap_or_default()
}

fn parts(value: Option<&serde_json::Value>) -> Vec<Part<'_>> {
    value
        .and_then(|v| v["parts"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|part| {
            if let Some(quoted) = part["quoted"].as_str() {
                Some(Part::Quoted(quoted, part["by"].as_str()))
            } else {
                part["inferred"].as_str().map(Part::Inferred)
            }
        })
        .collect()
}

fn attributed_words(value: Option<&serde_json::Value>) -> String {
    format_parts(&parts(value), PartStyle::Plain)
}

fn format_parts(parts: &[Part<'_>], style: PartStyle) -> String {
    parts
        .iter()
        .map(|part| match part {
            Part::Inferred(text) => message!(
                messages,
                "goal-change-part-inferred",
                text = Value::Text(escape_markers(text))
            )
            .english(),
            Part::Quoted(text, by) => {
                let text = escape_markers(text);
                match style {
                    PartStyle::Plain => text,
                    PartStyle::WithAuthor => match by {
                        Some(id) => message!(
                            messages,
                            "goal-change-part-quoted-by",
                            text = Value::Text(text),
                            by = Value::Text((*id).to_owned())
                        )
                        .english(),
                        None => message!(
                            messages,
                            "goal-change-part-quoted",
                            text = Value::Text(text)
                        )
                        .english(),
                    },
                }
            }
        })
        .collect()
}

fn escape_markers(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

fn quote_authors_differ(before: &[Part<'_>], after: &[Part<'_>]) -> bool {
    let before_authors = quote_authors(before);
    let after_authors = quote_authors(after);
    !before_authors.is_empty() && !after_authors.is_empty() && before_authors != after_authors
}

fn quote_authors<'a>(parts: &[Part<'a>]) -> Vec<Option<&'a str>> {
    parts
        .iter()
        .filter_map(|part| match part {
            Part::Quoted(_, by) => Some(*by),
            Part::Inferred(_) => None,
        })
        .collect()
}

fn changed_attributed(
    lines: &mut Vec<String>,
    field: &str,
    (before, after): (Option<&serde_json::Value>, Option<&serde_json::Value>),
    tag: Tag,
) {
    let before_parts = parts(before);
    let after_parts = parts(after);
    if before_parts == after_parts {
        return;
    }
    let plain_before = format_parts(&before_parts, PartStyle::Plain);
    let plain_after = format_parts(&after_parts, PartStyle::Plain);
    let style = if plain_before == plain_after || quote_authors_differ(&before_parts, &after_parts)
    {
        PartStyle::WithAuthor
    } else {
        PartStyle::Plain
    };
    let rendered_before = format_parts(&before_parts, style);
    let rendered_after = format_parts(&after_parts, style);
    let effective_tag = if words(before) == words(after) {
        Tag::Neutral
    } else {
        tag
    };
    lines.push(difference_line(
        field,
        &rendered_before,
        &rendered_after,
        effective_tag,
    ));
}

fn changed(lines: &mut Vec<String>, field: &str, (before, after): (&str, &str), tag: Tag) {
    if before != after {
        lines.push(difference_line(field, before, after, tag));
    }
}

fn difference_line(field: &str, before: &str, after: &str, tag: Tag) -> String {
    message!(
        messages,
        "goal-change-difference",
        field = Value::Text(field.into()),
        before = Value::Text(before.into()),
        after = Value::Text(after.into()),
        tag = Value::Text(tag_words(tag))
    )
    .english()
}

fn tag_words(tag: Tag) -> String {
    let tag = match tag {
        Tag::Easier => message!(messages, "goal-change-easier"),
        Tag::Harder => message!(messages, "goal-change-harder"),
        Tag::Reworded => message!(messages, "goal-change-reworded"),
        Tag::Neutral => return String::new(),
    };
    format!(" · {}", tag.english())
}

fn add_remove(field: &str, words: &str, adding: bool) -> String {
    let (verb, tag) = if adding {
        (message!(messages, "goal-change-add"), Tag::Harder)
    } else {
        (message!(messages, "goal-change-remove"), Tag::Easier)
    };
    message!(
        messages,
        "goal-change-add-remove",
        verb = Value::Message(verb),
        field = Value::Text(field.into()),
        words = Value::Text(words.into()),
        tag = Value::Text(tag_words(tag))
    )
    .english()
}

fn label(field: &str) -> String {
    match field {
        "title" => message!(messages, "goal-change-field-title"),
        "outcome" => message!(messages, "goal-change-field-outcome"),
        "constraints" => message!(messages, "goal-change-field-constraints"),
        "deadline" => message!(messages, "goal-change-field-deadline"),
        "cadence" => message!(messages, "goal-change-field-cadence"),
        "period" => message!(messages, "goal-change-field-period"),
        "budget" => message!(messages, "goal-change-field-budget"),
        "budget_words" => message!(messages, "goal-change-field-budget-words"),
        "evidence" => message!(messages, "goal-change-field-evidence"),
        "kind" => message!(messages, "goal-change-field-kind"),
        "decider" => message!(messages, "goal-change-field-decider"),
        "target" => message!(messages, "goal-change-field-target"),
        _ => message!(messages, "goal-change-field-gate"),
    }
    .english()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use chrono::DateTime;
    use serde_json::json;
    use uuid::Uuid;

    use super::{check_lines, space_goal_term_check, space_goal_terms, terms_lines};

    fn terms(deadline: Option<&str>, budget: Option<(f64, &str)>) -> space_goal_terms::Model {
        let now = DateTime::UNIX_EPOCH.fixed_offset();
        space_goal_terms::Model {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            goal_id: Uuid::nil(),
            version: 1,
            title: "Launch".into(),
            outcome: json!({"parts":[]}),
            constraints: None,
            deadline: deadline.map(str::to_owned),
            period: None,
            cadence: "weekly".into(),
            budget_amount: budget.map(|(amount, _)| amount),
            budget_unit: budget.map(|(_, unit)| unit.to_owned()),
            budget_words: None,
            gates: json!([]),
            reopened_from_achieved: false,
            made_by_person_id: Uuid::nil(),
            decision_id: None,
            edited: false,
            takes_back_decision_id: None,
            made_channel: "cli".into(),
            made_at: now,
            created_at: now,
        }
    }

    #[test]
    fn tags_deadline_and_budget_add_clear_and_unit_changes() {
        let cases = [
            ((None, None), (Some("2099-12-31"), None), "makes it harder"),
            ((Some("2099-12-31"), None), (None, None), "makes it easier"),
            (
                (Some("2099-12-31"), None),
                (Some("2099-12-31"), Some((400.0, "USD"))),
                "makes it harder",
            ),
            (
                (Some("2099-12-31"), Some((400.0, "USD"))),
                (Some("2099-12-31"), None),
                "makes it easier",
            ),
        ];
        for ((d1, b1), (d2, b2), expected) in cases {
            let lines = terms_lines(&terms(d1, b1), &terms(d2, b2));
            assert!(lines.iter().any(|l| l.contains(expected)), "{lines:?}");
        }
        let cross_unit = terms_lines(
            &terms(None, Some((400.0, "USD"))),
            &terms(None, Some((400.0, "EUR"))),
        );
        assert_eq!(cross_unit, vec!["Budget: 400 USD → 400 EUR"]);
    }

    #[test]
    fn formats_outcome_attribution_in_difference_lines() {
        let cases = [
            (
                json!({"parts":[{"quoted":"Ship a release"}]}),
                json!({"parts":[{"inferred":"Ship a release"}]}),
                "Outcome: Ship a release → [inferred: Ship a release]",
            ),
            (
                json!({"parts":[{"quoted":"Ship a release"}]}),
                json!({"parts":[{"quoted":"Ship"},{"inferred":" soon"}]}),
                "Outcome: Ship a release → Ship[inferred:  soon]",
            ),
            (
                json!({"parts":[{"quoted":"Launch","by":"alice"}]}),
                json!({"parts":[{"quoted":"[inferred: Launch]","by":"alice"}]}),
                r"Outcome: Launch → \[inferred: Launch\]",
            ),
            (
                json!({"parts":[{"quoted":"[inferred: Launch]","by":"alice"}]}),
                json!({"parts":[{"inferred":"Launch"}]}),
                r"Outcome: \[inferred: Launch\] → [inferred: Launch]",
            ),
            (
                json!({"parts":[{"quoted":"Launch","by":"alice"}]}),
                json!({"parts":[{"quoted":"Launch","by":"bob"}]}),
                "Outcome: Launch [quoted by alice] → Launch [quoted by bob]",
            ),
            (
                json!({"parts":[{"quoted":"Launch now","by":"alice"}]}),
                json!({"parts":[{"quoted":"Launch ","by":"bob"},{"quoted":"now","by":"bob"}]}),
                "Outcome: Launch now [quoted by alice] → Launch  [quoted by bob]now [quoted by bob]",
            ),
            (
                json!({"parts":[{"quoted":"Ship the release","by":"alice"},{"inferred":" for the team"}]}),
                json!({"parts":[{"quoted":"Ship the release","by":"bob"},{"inferred":" for"},{"inferred":" the team"}]}),
                "Outcome: Ship the release [quoted by alice][inferred:  for the team] → Ship the release [quoted by bob][inferred:  for][inferred:  the team]",
            ),
        ];
        for (before_outcome, after_outcome, expected) in cases {
            let mut before = terms(None, None);
            before.outcome = before_outcome;
            let mut after = terms(None, None);
            after.outcome = after_outcome;
            assert_eq!(terms_lines(&before, &after), vec![expected]);
        }
    }

    #[test]
    fn check_lines_tag_meaning_changes_as_reworded() {
        let before = space_goal_term_check::Model {
            goal_id: Uuid::nil(),
            version: 1,
            check_id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            position: 0,
            wording: json!({"parts":[{"quoted":"Ready"}]}),
            wording_version: 1,
            evidence_needed: None,
            kind: "pass_fail".into(),
            target_name: None,
            target_unit: None,
            target_direction: None,
            target_baseline: None,
            target_value: None,
            decider_person_id: None,
        };
        let names = HashMap::from([
            (Uuid::from_u128(1).to_string(), "Dana".into()),
            (Uuid::from_u128(2).to_string(), "Dana".into()),
        ]);
        let reworded = " · reworded · review it as making it easier";
        let cases = [
            ("attribution", "C-1: Ready → [inferred: Ready]"),
            ("wording", reworded),
            ("kind", reworded),
            ("decider", reworded),
            ("target", reworded),
            ("evidence", "C-1 evidence:  → Release notes"),
            (
                "same_name",
                "Dana → Dana · reworded · review it as making it easier",
            ),
        ];
        for (field, expected) in cases {
            let mut before = before.clone();
            let mut after = before.clone();
            match field {
                "attribution" => after.wording = json!({"parts":[{"inferred":"Ready"}]}),
                "wording" => after.wording = json!({"parts":[{"quoted":"Ready to ship"}]}),
                "kind" => after.kind = "judgment".into(),
                "decider" => after.decider_person_id = Some(Uuid::from_u128(1)),
                "target" => {
                    before.kind = "target".into();
                    after.kind = "target".into();
                    after.target_value = Some(100.0);
                }
                "evidence" => {
                    after.evidence_needed = Some(json!({"parts":[{"quoted":"Release notes"}]}))
                }
                "same_name" => {
                    before.decider_person_id = Some(Uuid::from_u128(1));
                    after.decider_person_id = Some(Uuid::from_u128(2));
                }
                _ => panic!("unknown case"),
            }
            let mut lines = Vec::new();
            check_lines(&mut lines, "C-1", (&before, &after), &names).unwrap();
            assert!(lines[0].ends_with(expected), "{lines:?}");
        }
    }
}
