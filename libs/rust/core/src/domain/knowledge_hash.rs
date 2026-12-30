use lorebay_types::sha256_hex;
use serde_json::{Value, json};

use super::PersonRequestError;
use super::knowledge::display_name_or_derived;
use super::knowledge_input::derive_knowledge_title;
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version,
};

pub(super) fn resolved_proposal_title(
    proposal: &proposal::Model,
    entry: &entry::Model,
    base: Option<&version::Model>,
) -> String {
    let base_path = proposal.base_path.as_deref().unwrap_or(&entry.path);
    if proposal.action == "delete" {
        let derived = (proposal.base_path.as_deref() == Some(&entry.path))
            .then_some(entry.derived_display_name.as_deref())
            .flatten();
        return display_name_or_derived(base_path, proposal.base_display_name.as_deref(), derived);
    }
    let path = proposal.new_path.as_deref().unwrap_or(base_path);
    let body = proposal
        .new_content
        .as_deref()
        .or_else(|| base.and_then(|v| v.content.as_deref()))
        .unwrap_or_default();
    proposal_author_name(proposal)
        .map(str::to_owned)
        .unwrap_or_else(|| derive_knowledge_title(path, Some(body)))
}

pub(super) fn proposal_author_name(proposal: &proposal::Model) -> Option<&str> {
    if proposal.clear_display_name {
        return None;
    }
    let base_name = (proposal.action != "create")
        .then_some(proposal.base_display_name.as_deref())
        .flatten();
    proposal.new_display_name.as_deref().or(base_name)
}

pub(super) fn proposal_hash(
    proposal: &proposal::Model,
    entry: &entry::Model,
    base: Option<&version::Model>,
) -> Result<String, PersonRequestError> {
    let title = resolved_proposal_title(proposal, entry, base);
    let name_explicit = proposal_author_name(proposal).is_some();
    let path = proposal.base_path.as_deref().unwrap_or(&entry.path);
    let mut value = if proposal.action == "delete" {
        json!({"action":"delete", "base_version":proposal.base_version,
            "name":title, "path":path, "rule":entry.rule})
    } else {
        let path = proposal.new_path.as_deref().unwrap_or(path);
        let summary = proposal
            .new_summary
            .as_deref()
            .or_else(|| base.and_then(|v| v.summary.as_deref()))
            .ok_or_else(|| anyhow::anyhow!("Proposal has no summary"))?;
        let body = proposal
            .new_content
            .as_deref()
            .or_else(|| base.and_then(|v| v.content.as_deref()))
            .ok_or_else(|| anyhow::anyhow!("Proposal has no content"))?;
        let mut value = json!({"body":body,"name":title,"name_explicit":name_explicit,"path":path,"rule":proposal.new_rule.unwrap_or(entry.rule),"summary":summary});
        if proposal.edited
            && let Some(object) = value.as_object_mut()
        {
            object.insert("edited".to_owned(), Value::Bool(true));
            if proposal.action == "change" {
                object.insert("base_version".to_owned(), json!(proposal.base_version));
            }
        }
        value
    };
    // A revision must change the approval hash even when the text repeats; an unrevised create or
    // delete keeps the hash an earlier release gave it.
    if (proposal.action == "change" || proposal.revision > 1)
        && let Some(object) = value.as_object_mut()
    {
        object.insert("revision".to_owned(), json!(proposal.revision));
    }
    if let Some(object) = value.as_object_mut() {
        for (field, ids) in [
            (
                "base_files",
                base.and_then(|version| version.file_ids.as_ref()),
            ),
            ("attached_files", proposal.attached_file_ids.as_ref()),
            ("removed_files", proposal.removed_file_ids.as_ref()),
        ] {
            if let Some(ids) = ids.filter(|ids| ids.as_array().is_some_and(|ids| !ids.is_empty())) {
                object.insert(field.to_owned(), ids.clone());
            }
        }
    }
    Ok(sha256_hex(
        &canonical_json(&value).map_err(anyhow::Error::from)?,
    ))
}

pub(super) fn canonical_json(value: &Value) -> Result<String, serde_json::Error> {
    match value {
        Value::Array(items) => Ok(format!(
            "[{}]",
            items
                .iter()
                .map(canonical_json)
                .collect::<Result<Vec<_>, _>>()?
                .join(",")
        )),
        Value::Object(object) => {
            let mut keys: Vec<_> = object.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let members = keys
                .into_iter()
                .map(|key| {
                    Ok(format!(
                        "{}:{}",
                        serde_json::to_string(key)?,
                        canonical_json(&object[key])?
                    ))
                })
                .collect::<Result<Vec<_>, serde_json::Error>>()?;
            Ok(format!("{{{}}}", members.join(",")))
        }
        _ => serde_json::to_string(value),
    }
}
