use lorebay_messages::{Value, message};

use super::change::{Draft, text_words};
use crate::entity::{space_goal_term_check, space_goal_terms};
use crate::messages;

#[derive(PartialEq, Eq)]
enum Part<'a> {
    Inferred(&'a str),
    Quoted(&'a str, Option<&'a str>),
}

#[derive(Clone, Copy)]
enum PartStyle {
    Explicit,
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

pub(super) fn reworded(base: &Draft, draft: &Draft) -> bool {
    draft.checks.iter().any(|check| {
        base.checks.iter().any(|old| {
            old.check_id == check.check_id
                && words(Some(&old.wording)) != words(Some(&check.wording))
        })
    })
}

pub(super) fn lines(base: &Draft, draft: &Draft) -> Vec<String> {
    let mut lines = terms_lines(&base.terms, &draft.terms);
    for check in &draft.checks {
        let key = check_key(draft, check);
        if let Some(old) = base
            .checks
            .iter()
            .find(|old| old.check_id == check.check_id)
        {
            check_lines(&mut lines, &key, (old, check));
        } else {
            lines.push(add_remove(
                &key,
                &attributed_words(Some(&check.wording)),
                true,
            ));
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
    gates_lines(&mut lines, &base.terms.gates, &draft.terms.gates);
    lines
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
    changed(
        &mut lines,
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
        &mut lines,
        &label("cadence"),
        (&a.cadence, &b.cadence),
        if cadence(&b.cadence) > cadence(&a.cadence) {
            Tag::Easier
        } else {
            Tag::Harder
        },
    );
    changed(
        &mut lines,
        &label("budget"),
        (&budget(a), &budget(b)),
        budget_tag(a, b),
    );
    lines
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

fn check_lines(
    lines: &mut Vec<String>,
    key: &str,
    (a, b): (&space_goal_term_check::Model, &space_goal_term_check::Model),
) {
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
        (
            "decider",
            a.decider_person_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            b.decider_person_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
        ),
        ("target", target(a), target(b)),
    ] {
        changed(
            lines,
            &format!("{key} {}", label(field)),
            (&before, &after),
            Tag::Neutral,
        );
    }
}

fn gates_lines(lines: &mut Vec<String>, before: &serde_json::Value, after: &serde_json::Value) {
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
        }
    }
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
            Part::Inferred(text) => format!("[inferred: {text}]"),
            Part::Quoted(text, by) => match style {
                PartStyle::Explicit => format!("[quoted: {text}]"),
                PartStyle::Plain => (*text).to_owned(),
                PartStyle::WithAuthor => match by {
                    Some(id) => format!("{text} [quoted by {id}]"),
                    None => format!("{text} [quoted]"),
                },
            },
        })
        .collect()
}

fn same_kind_and_text(before: &[Part<'_>], after: &[Part<'_>]) -> bool {
    before.len() == after.len()
        && before.iter().zip(after).all(|(a, b)| match (a, b) {
            (Part::Inferred(x), Part::Inferred(y)) => x == y,
            (Part::Quoted(x, _), Part::Quoted(y, _)) => x == y,
            _ => false,
        })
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
    let (rendered_before, rendered_after) = if plain_before == plain_after {
        let style = if same_kind_and_text(&before_parts, &after_parts) {
            PartStyle::WithAuthor
        } else {
            PartStyle::Explicit
        };
        (
            format_parts(&before_parts, style),
            format_parts(&after_parts, style),
        )
    } else {
        (plain_before, plain_after)
    };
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
    fn preserves_inferred_attribution_in_difference_lines() {
        let mut quoted = terms(None, None);
        quoted.outcome = json!({"parts":[{"quoted":"Ship a release"}]});
        let mut inferred = terms(None, None);
        inferred.outcome = json!({"parts":[{"inferred":"Ship a release"}]});
        assert_eq!(
            terms_lines(&quoted, &inferred),
            vec!["Outcome: Ship a release → [inferred: Ship a release]"]
        );
        inferred.outcome = json!({"parts":[{"quoted":"Ship"},{"inferred":" soon"}]});
        assert_eq!(
            terms_lines(&quoted, &inferred),
            vec!["Outcome: Ship a release → Ship[inferred:  soon]"]
        );
    }

    #[test]
    fn distinguishes_literal_markers_and_quoted_authors() {
        let mut literal = terms(None, None);
        literal.outcome = json!({"parts":[{"quoted":"[inferred: Launch]","by":"alice"}]});
        let mut inferred = terms(None, None);
        inferred.outcome = json!({"parts":[{"inferred":"Launch"}]});
        assert_eq!(
            terms_lines(&literal, &inferred),
            vec!["Outcome: [quoted: [inferred: Launch]] → [inferred: Launch]"]
        );

        let mut alice = terms(None, None);
        alice.outcome = json!({"parts":[{"quoted":"Launch","by":"alice"}]});
        let mut bob = terms(None, None);
        bob.outcome = json!({"parts":[{"quoted":"Launch","by":"bob"}]});
        assert_eq!(
            terms_lines(&alice, &bob),
            vec!["Outcome: Launch [quoted by alice] → Launch [quoted by bob]"]
        );
    }

    #[test]
    fn check_attribution_only_edit_does_not_warn_as_reworded() {
        let make = |wording| space_goal_term_check::Model {
            goal_id: Uuid::nil(),
            version: 1,
            check_id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            position: 0,
            wording,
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
        let mut lines = Vec::new();
        check_lines(
            &mut lines,
            "C-1",
            (
                &make(json!({"parts":[{"quoted":"Ready"}]})),
                &make(json!({"parts":[{"inferred":"Ready"}]})),
            ),
        );
        assert_eq!(lines, vec!["C-1: Ready → [inferred: Ready]"]);

        lines.clear();
        check_lines(
            &mut lines,
            "C-1",
            (
                &make(json!({"parts":[{"quoted":"Ready"}]})),
                &make(json!({"parts":[{"quoted":"Ready to ship"}]})),
            ),
        );
        assert_eq!(
            lines,
            vec!["C-1: Ready → Ready to ship · reworded · review it as making it easier"]
        );
    }
}
