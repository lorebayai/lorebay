use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::knowledge_hash::proposal_author_name;
use super::person_request_revise::apply_text_changes;
use super::stored::stored_id;
use super::{KnowledgeChanges, PersonRequestError};
use crate::Caller;
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version,
};

/// Whether a read overlays the caller's own unapproved edit of a Rule change.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum HeldEdits {
    #[default]
    Hidden,
    Shown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct HeldEdit {
    pub(super) revision: i64,
    pub(super) base_version: Option<i64>,
    pub(super) new_path: Option<String>,
    pub(super) clear_display_name: bool,
    pub(super) new_display_name: Option<String>,
    pub(super) new_summary: Option<String>,
    pub(super) new_content: Option<String>,
}

/// Returns the caller's overlaid copy only when every ownership and freshness guard holds.
pub(super) fn seen<'a>(
    row: &'a proposal::Model,
    caller: Option<&Caller>,
    entry: Option<&entry::Model>,
) -> Cow<'a, proposal::Model> {
    let Some(caller) = caller.filter(|caller| !caller.is_agent()) else {
        return Cow::Borrowed(row);
    };
    if row.status != "pending" {
        return Cow::Borrowed(row);
    }
    if row.held_edit_by.is_none() || row.held_edit_by != stored_id(&caller.person_id) {
        return Cow::Borrowed(row);
    }
    let Some(raw) = row.held_edit.as_ref() else {
        return Cow::Borrowed(row);
    };
    let Ok(held) = serde_json::from_value::<HeldEdit>(raw.clone()) else {
        return Cow::Borrowed(row);
    };
    if held.revision != row.revision || held.base_version != row.base_version {
        return Cow::Borrowed(row);
    }
    if let Some(entry) = entry
        && row.action != "create"
        && (entry.latest_version != row.base_version
            || Some(&entry.path) != row.base_path.as_ref()
            || entry.display_name != row.base_display_name)
    {
        return Cow::Borrowed(row);
    }
    let mut overlaid = row.clone();
    overlaid.new_path = held.new_path;
    overlaid.clear_display_name = held.clear_display_name;
    overlaid.new_display_name = held.new_display_name;
    overlaid.new_summary = held.new_summary;
    overlaid.new_content = held.new_content;
    overlaid.edited = true;
    Cow::Owned(overlaid)
}

/// Applies text-only edit fields without changing `base_version` or `new_rule`.
pub(super) fn lay_over(mut row: proposal::Model, changes: &KnowledgeChanges) -> proposal::Model {
    apply_text_changes(&mut row, changes);
    row
}

pub(super) fn encode(row: &proposal::Model) -> Result<Value, PersonRequestError> {
    let held = HeldEdit {
        revision: row.revision,
        base_version: row.base_version,
        new_path: row.new_path.clone(),
        clear_display_name: row.clear_display_name,
        new_display_name: row.new_display_name.clone(),
        new_summary: row.new_summary.clone(),
        new_content: row.new_content.clone(),
    };
    Ok(serde_json::to_value(held).map_err(anyhow::Error::from)?)
}

pub(super) fn held_has_content(row: &proposal::Model, caller: &Caller) -> bool {
    if caller.is_agent()
        || row.status != "pending"
        || row.held_edit_by.is_none()
        || row.held_edit_by != stored_id(&caller.person_id)
    {
        return false;
    }
    let Some(raw) = row.held_edit.as_ref() else {
        return false;
    };
    let Ok(held) = serde_json::from_value::<HeldEdit>(raw.clone()) else {
        return false;
    };
    held.revision == row.revision
        && held.base_version == row.base_version
        && held.new_content.is_some()
}

/// Compares the effective persisted fields, distinguishing an explicit name from a derived one.
pub(super) fn effective_fields_equal(
    left: &proposal::Model,
    right: &proposal::Model,
    base: Option<&version::Model>,
) -> bool {
    let base_summary = base.and_then(|v| v.summary.as_deref());
    let base_content = base.and_then(|v| v.content.as_deref());
    let left_path = left.new_path.as_deref().or(left.base_path.as_deref());
    let right_path = right.new_path.as_deref().or(right.base_path.as_deref());
    let left_summary = left.new_summary.as_deref().or(base_summary);
    let right_summary = right.new_summary.as_deref().or(base_summary);
    let left_content = left.new_content.as_deref().or(base_content);
    let right_content = right.new_content.as_deref().or(base_content);
    left_path == right_path
        && proposal_author_name(left) == proposal_author_name(right)
        && left_summary == right_summary
        && left_content == right_content
}

pub(super) fn is_held_by(row: &proposal::Model, person: Uuid) -> bool {
    row.held_edit_by == Some(person)
}
