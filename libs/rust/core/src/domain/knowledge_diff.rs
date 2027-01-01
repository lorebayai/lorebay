use lorebay_messages::{Value, message};
use serde::Serialize;
use serde_json::Value as Json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::knowledge::display_name_or_derived;
use super::knowledge_files::{ReviewFiles, file_ids};
use super::knowledge_input::derive_knowledge_title;
use super::knowledge_proposals::KnowledgeProposalEntryFile;
use super::knowledge_rebase::{matching_lines, myers_trace};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version,
};
use crate::{DiffSettings, SpaceLimits, messages};

/// The entry in force that a proposal changes or removes.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposalBefore {
    pub name: String,
    pub path: String,
    pub summary: String,
    pub rule: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ProposalDifference {
    pub rows: Vec<String>,
    pub text_changed: bool,
    pub removes_rule: bool,
    pub attached: Vec<KnowledgeProposalEntryFile>,
    pub removed: Vec<KnowledgeProposalEntryFile>,
}

enum DiffOp<'a> {
    Delete(&'a [&'a str]),
    Equal(&'a [&'a str]),
    Insert(&'a [&'a str]),
}

impl<'a> DiffOp<'a> {
    fn tokens(&self) -> &'a [&'a str] {
        match self {
            Self::Delete(tokens) | Self::Equal(tokens) | Self::Insert(tokens) => tokens,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DifferenceDraft<'a> {
    rows: Vec<String>,
    body_diff: Option<(&'a str, &'a str, bool)>,
    removes_rule: bool,
}

pub(super) fn proposal_difference(
    child: &proposal::Model,
    entry: &entry::Model,
    (versions, limits, files): (&[version::Model], SpaceLimits, &ReviewFiles),
) -> ProposalDifference {
    if child.erased_at.is_some() {
        return ProposalDifference {
            rows: Vec::new(),
            text_changed: false,
            removes_rule: false,
            attached: Vec::new(),
            removed: Vec::new(),
        };
    }
    let DifferenceDraft {
        mut rows,
        body_diff,
        removes_rule,
    } = match child.action.as_str() {
        "create" => create_difference(child, entry),
        "delete" => delete_difference(child, entry, versions),
        _ => change_difference(child, entry, versions),
    };
    let attached = listed_files(child.attached_file_ids.as_ref(), files);
    let removed = listed_files(child.removed_file_ids.as_ref(), files);
    rows.extend(file_rows(&attached, &removed));
    if let Some((old, new, rule_change)) = body_diff {
        rows.push(diff_body(old, new, rule_change, limits));
    }
    ProposalDifference {
        rows,
        text_changed: body_diff.is_some(),
        removes_rule,
        attached,
        removed,
    }
}

fn listed_files(ids: Option<&Json>, files: &ReviewFiles) -> Vec<KnowledgeProposalEntryFile> {
    file_ids(ids)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| files.get(&id).map(|file| file.file.clone()))
        .collect()
}

fn file_rows(
    attached: &[KnowledgeProposalEntryFile],
    removed: &[KnowledgeProposalEntryFile],
) -> Vec<String> {
    let attaches = attached.iter().map(|file| {
        let file = Value::Text(file_link(file));
        message!(messages, "knowledge-difference-attaches-file", file = file).english()
    });
    let removes = removed.iter().map(|file| {
        let file = Value::Text(file_link(file));
        message!(messages, "knowledge-difference-removes-file", file = file).english()
    });
    attaches.chain(removes).collect()
}

fn file_link(file: &KnowledgeProposalEntryFile) -> String {
    let name = escape_marks(&file.name);
    match &file.short_link {
        Some(link) => format!("[{}]({link})", name.replace('[', "\\[").replace(']', "\\]")),
        None => name,
    }
}

/// Nothing for a new entry or an unavailable baseline.
pub(super) fn proposal_before(
    child: &proposal::Model,
    entry: &entry::Model,
    versions: &[version::Model],
) -> Option<KnowledgeProposalBefore> {
    if child.action == "create" {
        return None;
    }
    let old = change_baseline(child, entry, versions)?;
    let summary = if is_restoring_deleted(child, entry, versions) {
        String::new()
    } else {
        old.summary.to_owned()
    };
    Some(KnowledgeProposalBefore {
        name: display_name_or_derived(old.path, old.display_name, old.derived_display_name),
        path: old.path.to_owned(),
        summary,
        rule: old.rule,
    })
}

fn create_difference<'a>(
    child: &'a proposal::Model,
    entry: &'a entry::Model,
) -> DifferenceDraft<'a> {
    let new_path = child.new_path.as_deref().unwrap_or(&entry.path);
    let new_rule = child
        .new_rule
        .unwrap_or(child.status == "pending" && entry.rule);
    let summary = child.new_summary.as_deref().unwrap_or_default();
    let body = child.new_content.as_deref().unwrap_or_default();
    let mut rows = vec![format!("Creates {}", escape_marks(new_path))];
    if child.new_display_name.is_some() && !child.clear_display_name {
        let name = display_name_or_derived(new_path, child.new_display_name.as_deref(), None);
        rows.push(format!("Name: {}", escape_marks(&name)));
    }
    if new_rule {
        rows.push("Becomes a Rule".to_owned());
    }
    if !summary.is_empty() {
        rows.push(format!("Summary: {}", escape_marks(summary)));
    }
    let body_diff = (!body.is_empty()).then_some(("", body, new_rule));
    DifferenceDraft {
        rows,
        body_diff,
        removes_rule: false,
    }
}

fn delete_difference<'a>(
    child: &'a proposal::Model,
    entry: &'a entry::Model,
    versions: &'a [version::Model],
) -> DifferenceDraft<'a> {
    let pending = child.status == "pending";
    let (path, rule, body) = match change_baseline(child, entry, versions) {
        Some(old) => (old.path, old.rule, Some(old.body)),
        None => {
            let exact = (!pending)
                .then_some(child.base_version)
                .flatten()
                .and_then(|target| {
                    versions.iter().find(|version| {
                        version.knowledge_id == child.knowledge_id && version.version == target
                    })
                });
            let rule = if pending {
                entry.rule
            } else {
                exact.map_or(entry.rule, |version| version.rule)
            };
            (baseline_path(pending, child, entry), rule, None)
        }
    };
    let mut rows = vec![format!("Removes {}", escape_marks(path))];
    if rule {
        rows.push("Takes off Rule".to_owned());
    }
    let body_diff = body
        .filter(|text| !text.is_empty())
        .map(|text| (text, "", rule));
    DifferenceDraft {
        rows,
        body_diff,
        removes_rule: rule,
    }
}

struct ChangeBaseline<'a> {
    path: &'a str,
    display_name: Option<&'a str>,
    derived_display_name: Option<&'a str>,
    rule: bool,
    summary: &'a str,
    body: &'a str,
}

fn baseline_path<'a>(
    pending: bool,
    child: &'a proposal::Model,
    entry: &'a entry::Model,
) -> &'a str {
    if pending {
        &entry.path
    } else {
        child.base_path.as_deref().unwrap_or(&entry.path)
    }
}

fn change_baseline<'a>(
    child: &'a proposal::Model,
    entry: &'a entry::Model,
    versions: &'a [version::Model],
) -> Option<ChangeBaseline<'a>> {
    let pending = child.status == "pending";
    let baseline = find_content_version(
        versions,
        child.knowledge_id,
        if pending {
            entry.latest_version.or(child.base_version)
        } else {
            child.base_version
        },
    )?;
    Some(ChangeBaseline {
        path: baseline_path(pending, child, entry),
        display_name: if pending {
            entry.display_name.as_deref()
        } else {
            child.base_display_name.as_deref()
        },
        derived_display_name: if pending {
            entry.derived_display_name.as_deref()
        } else {
            None
        },
        rule: if pending { entry.rule } else { baseline.rule },
        summary: baseline.summary.as_deref().unwrap_or_default(),
        body: baseline.content.as_deref().unwrap_or_default(),
    })
}

fn is_restoring_deleted(
    child: &proposal::Model,
    entry: &entry::Model,
    versions: &[version::Model],
) -> bool {
    if child.action != "change" {
        return false;
    }
    if child.status == "pending" {
        return entry.deleted_at.is_some();
    }
    let Some(base_version) = child.base_version else {
        return false;
    };
    versions
        .iter()
        .find(|version| {
            version.knowledge_id == child.knowledge_id && version.version == base_version
        })
        .is_some_and(|version| version.kind == "deletion")
}

fn change_rows(
    old: &ChangeBaseline<'_>,
    (new_path, new_name, new_summary, new_rule): (&str, &str, &str, bool),
    restoring: bool,
) -> (Vec<String>, bool) {
    let mut rows = Vec::new();
    if restoring {
        rows.push(format!("Restores {}", escape_marks(old.path)));
    }
    let old_name = display_name_or_derived(old.path, old.display_name, old.derived_display_name);
    if new_path != old.path {
        rows.push(format!(
            "Moves {} to {}",
            escape_marks(old.path),
            escape_marks(new_path)
        ));
    }
    if new_name != old_name {
        rows.push(format!(
            "Name: {} → {}",
            escape_marks(&old_name),
            escape_marks(new_name)
        ));
    }
    let removes_rule = old.rule && !new_rule;
    if !old.rule && new_rule {
        rows.push("Becomes a Rule".to_owned());
    } else if removes_rule {
        rows.push("Takes off Rule".to_owned());
    }
    if new_summary != old.summary || (restoring && !new_summary.is_empty()) {
        if new_summary.is_empty() {
            rows.push("Removes summary".to_owned());
        } else {
            rows.push(format!("Summary: {}", escape_marks(new_summary)));
        }
    }
    (rows, removes_rule)
}

fn change_difference<'a>(
    child: &'a proposal::Model,
    entry: &'a entry::Model,
    versions: &'a [version::Model],
) -> DifferenceDraft<'a> {
    let Some(old) = change_baseline(child, entry, versions) else {
        return DifferenceDraft {
            rows: Vec::new(),
            body_diff: None,
            removes_rule: false,
        };
    };
    let restoring = is_restoring_deleted(child, entry, versions);
    let new_path = child.new_path.as_deref().unwrap_or(old.path);
    let new_display_name = if child.clear_display_name {
        None
    } else {
        child.new_display_name.as_deref().or(old.display_name)
    };
    let new_summary = child.new_summary.as_deref().unwrap_or(old.summary);
    let new_body = child.new_content.as_deref().unwrap_or(old.body);
    let new_name = new_display_name.map(str::to_owned).unwrap_or_else(|| {
        if child.status == "pending" {
            derive_knowledge_title(new_path, Some(new_body))
        } else {
            display_name_or_derived(new_path, None, None)
        }
    });
    let new_rule = child.new_rule.unwrap_or(old.rule);
    let rule_change = old.rule || new_rule;
    let (rows, removes_rule) = change_rows(
        &old,
        (new_path, &new_name, new_summary, new_rule),
        restoring,
    );
    let body_diff = if restoring {
        (!new_body.is_empty()).then_some(("", new_body, rule_change))
    } else {
        (new_body != old.body).then_some((old.body, new_body, rule_change))
    };
    DifferenceDraft {
        rows,
        body_diff,
        removes_rule,
    }
}

pub(super) fn find_content_version(
    versions: &[version::Model],
    knowledge_id: Uuid,
    max_version: Option<i64>,
) -> Option<&version::Model> {
    let max_version = max_version?;
    let requested = versions
        .iter()
        .find(|version| version.knowledge_id == knowledge_id && version.version == max_version)?;
    if requested.erased_at.is_some() {
        return None;
    }
    versions
        .iter()
        .filter(|version| {
            version.knowledge_id == knowledge_id
                && version.version <= max_version
                && version.kind == "content"
                && version.erased_at.is_none()
        })
        .max_by_key(|version| version.version)
}

fn diff_body(old: &str, new: &str, rule_change: bool, limits: SpaceLimits) -> String {
    let old_tokens = tokenize(old);
    let new_tokens = tokenize(new);
    let ops = diff_ops(&old_tokens, &new_tokens, limits.merge_words);
    let changed_words: usize = ops
        .iter()
        .filter(|op| !matches!(op, DiffOp::Equal(_)))
        .map(|op| count_words(op.tokens()))
        .sum();
    let fold = !rule_change && changed_words <= limits.diff.whole_from;
    let mut out = String::new();
    for (index, op) in ops.iter().enumerate() {
        match op {
            DiffOp::Delete(tokens) => {
                let text = tokens.concat();
                out.push_str("[-");
                push_escaped(&mut out, &text);
                out.push_str("-]");
            }
            DiffOp::Insert(tokens) => {
                let text = tokens.concat();
                out.push_str("{+");
                push_escaped(&mut out, &text);
                out.push_str("+}");
            }
            DiffOp::Equal(tokens) => {
                let place = (fold, index == 0, index + 1 == ops.len());
                format_equal(&mut out, tokens, place, limits.diff);
            }
        }
    }
    out
}

fn format_equal(
    out: &mut String,
    tokens: &[&str],
    (fold, leading, trailing): (bool, bool, bool),
    DiffSettings {
        context, fold_from, ..
    }: DiffSettings,
) {
    if !fold || (leading && trailing) {
        push_escaped(out, &tokens.concat());
        return;
    }
    let words = count_words(tokens);
    if leading && words >= context + fold_from {
        let split = nth_word_from_end(tokens, context);
        let folded = words - context;
        out.push_str(&format!("({folded} words unchanged) "));
        push_escaped(out, &tokens[split..].concat());
    } else if trailing && words >= context + fold_from {
        let split = nth_word_end(tokens, context);
        let folded = words - context;
        push_escaped(out, &tokens[..split].concat());
        out.push_str(&format!(" ({folded} words unchanged)"));
    } else if !leading && !trailing && words >= 2 * context + fold_from {
        let head_end = nth_word_end(tokens, context);
        let tail_start = nth_word_from_end(tokens, context);
        let folded = words - 2 * context;
        push_escaped(out, &tokens[..head_end].concat());
        out.push_str(&format!(" ({folded} words unchanged) "));
        push_escaped(out, &tokens[tail_start..].concat());
    } else {
        push_escaped(out, &tokens.concat());
    }
}

fn tokenize(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut current_ws: Option<bool> = None;
    for (idx, ch) in text.char_indices() {
        let ws = ch.is_whitespace();
        if let Some(prev) = current_ws
            && prev != ws
        {
            tokens.push(&text[start..idx]);
            start = idx;
        }
        current_ws = Some(ws);
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

fn diff_ops<'a>(old: &'a [&'a str], new: &'a [&'a str], most_edits: usize) -> Vec<DiffOp<'a>> {
    let prefix = old
        .iter()
        .zip(new.iter())
        .take_while(|(left, right)| left == right)
        .count();
    let old_rem = &old[prefix..];
    let new_rem = &new[prefix..];
    let suffix = old_rem
        .iter()
        .rev()
        .zip(new_rem.iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let old_mid = &old_rem[..old_rem.len() - suffix];
    let new_mid = &new_rem[..new_rem.len() - suffix];

    let mut ops = Vec::new();
    if prefix > 0 {
        ops.push(DiffOp::Equal(&old[..prefix]));
    }
    if old_mid.is_empty() || new_mid.is_empty() {
        push_change(&mut ops, old_mid, new_mid);
    } else if let Some(trace) = myers_trace(old_mid, new_mid, most_edits) {
        let matches = matching_lines(old_mid.len(), new_mid.len(), &trace);
        push_mid_matches(&mut ops, old_mid, new_mid, &matches);
    } else {
        push_change(&mut ops, old_mid, new_mid);
    }
    if suffix > 0 {
        ops.push(DiffOp::Equal(&old[old.len() - suffix..]));
    }
    ops
}

fn push_mid_matches<'a>(
    ops: &mut Vec<DiffOp<'a>>,
    old: &'a [&'a str],
    new: &'a [&'a str],
    matches: &[(usize, usize)],
) {
    let mut old_pos = 0;
    let mut new_pos = 0;
    let mut eq_start = None;
    for &(x, y) in matches {
        if x > old_pos || y > new_pos {
            if let Some(start) = eq_start.take() {
                ops.push(DiffOp::Equal(&old[start..old_pos]));
            }
            push_change(ops, &old[old_pos..x], &new[new_pos..y]);
        }
        eq_start.get_or_insert(x);
        old_pos = x + 1;
        new_pos = y + 1;
    }
    if let Some(start) = eq_start {
        ops.push(DiffOp::Equal(&old[start..old_pos]));
    }
    push_change(ops, &old[old_pos..], &new[new_pos..]);
}

fn push_change<'a>(ops: &mut Vec<DiffOp<'a>>, deleted: &'a [&'a str], inserted: &'a [&'a str]) {
    if !deleted.is_empty() {
        ops.push(DiffOp::Delete(deleted));
    }
    if !inserted.is_empty() {
        ops.push(DiffOp::Insert(inserted));
    }
}

fn is_word_token(token: &str) -> bool {
    token.chars().next().is_some_and(|ch| !ch.is_whitespace())
}

fn count_words(tokens: &[&str]) -> usize {
    tokens.iter().filter(|token| is_word_token(token)).count()
}

fn nth_word_end(tokens: &[&str], count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let mut seen = 0;
    for (idx, token) in tokens.iter().enumerate() {
        if is_word_token(token) {
            seen += 1;
            if seen == count {
                return idx + 1;
            }
        }
    }
    tokens.len()
}

fn nth_word_from_end(tokens: &[&str], count: usize) -> usize {
    if count == 0 {
        return tokens.len();
    }
    let mut seen = 0;
    for (idx, token) in tokens.iter().enumerate().rev() {
        if is_word_token(token) {
            seen += 1;
            if seen == count {
                return idx;
            }
        }
    }
    0
}

fn escape_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_escaped(&mut out, text);
    out
}

fn push_escaped(out: &mut String, text: &str) {
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix('\\') {
            out.push_str("\\\\");
            rest = tail;
        } else if let Some(prefix) = ["{+", "+}", "[-", "-]"]
            .into_iter()
            .find(|mark| rest.starts_with(mark))
        {
            out.push('\\');
            out.push_str(prefix);
            rest = &rest[prefix.len()..];
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
}
