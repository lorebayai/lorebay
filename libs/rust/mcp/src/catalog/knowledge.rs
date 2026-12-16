use lorebay_core::{
    KEYWORD_MAX_CHARACTERS, KNOWLEDGE_CONTENT_MAX_CHARACTERS, KNOWLEDGE_NAME_MAX_CHARACTERS,
    KNOWLEDGE_SUMMARY_MAX_CHARACTERS, PROPOSAL_RATIONALE_MAX_CHARACTERS, PersonRequestStatus,
};
use rmcp::model::{MetaObject, Tool};
use serde_json::{Value, json};

use super::{ToolName, paged, space_id, tool};
use crate::request_card::URI;

pub(super) fn ask_question() -> (ToolName, Tool) {
    with_request_card(tool(
        ToolName::AskQuestion,
        "Ask a person a Question, with optional choices and a written-answer option. Pass their person ID as to. On your held task, task_id and wait=true keep it Waiting until its holding Questions and Approvals resolve. Without wait the task keeps its state.",
        json!({
            "space_id":space_id(), "to":{"type":"string"}, "question":{"type":"string"},
            "options":{"type":"array","items":{"type":"object","properties":{"label":{"type":"string"},"recommended":{"type":"boolean"}},"required":["label"],"additionalProperties":false}},
            "why":{"type":"string"}, "meanwhile":{"type":"string"},
            "if_no_answer":{"type":"object","properties":{"text":{"type":"string"},"by":{"type":"string"}},"required":["text","by"],"additionalProperties":false},
            "task_id":{"type":"string"}, "wait":{"type":"boolean","default":false}
        }),
        &["space_id", "to", "question"],
        false,
    ))
}

pub(super) fn ask_approval() -> (ToolName, Tool) {
    with_request_card(tool(
        ToolName::AskApproval,
        "Ask a person for approval before an action, with the exact values it acts on. Pass their person ID as to. On your held task, task_id keeps it Waiting until its holding Questions and Approvals resolve.",
        json!({
            "space_id":space_id(), "to":{"type":"string"}, "action":{"type":"string"},
            "values":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"value":{"type":"string"}},"required":["name","value"],"additionalProperties":false}},
            "meanwhile":{"type":"string"}, "task_id":{"type":"string"}
        }),
        &["space_id", "to", "action"],
        false,
    ))
}

pub(super) fn list_knowledge() -> (ToolName, Tool) {
    tool(
        ToolName::ListKnowledge,
        "List one level of a space's Knowledge with entry names, IDs, keys and summaries and next-level prefixes. With no prefix, list the top level; pass a returned prefix to go down one level. A keyword searches names, summaries and content across the space; prefix and keyword cannot combine. Repeat the same filters with cursor to read the next page.",
        paged(json!({
            "space_id":space_id(),
            "prefix":{"type":"string", "minLength":1, "maxLength":KNOWLEDGE_NAME_MAX_CHARACTERS + 1},
            "keyword":keyword()
        })),
        &["space_id"],
        true,
    )
}

pub(super) fn get_knowledge() -> (ToolName, Tool) {
    tool(
        ToolName::GetKnowledge,
        "Read the latest version of one Knowledge entry, including its content and summary. Provide entry_id, or space_id with path. Deleted entries are not found.",
        json!({"entry_id":entry_id(), "space_id":space_id(), "path":path()}),
        &[],
        true,
    )
}

pub(super) fn propose_knowledge() -> (ToolName, Tool) {
    with_request_card(tool(
        ToolName::ProposeKnowledge,
        "Request a Knowledge change using task_id, not a space ID or task key. action create requires path, summary and content. action change requires exactly one of target_path or target_entry_id and at least one replacement path, name, summary, content or rule. action delete requires exactly one target and no replacement fields. Content is nonempty Markdown, at most 50,000 characters. Only your party's tasks accept submissions, including finished tasks. Knowledge proposals never hold a task Waiting. Only the holder submits from a held task. Returns the pending request and task title; Knowledge changes only after a person approves it.",
        json!({
            "task_id":{"type":"string"},
            "action":{"type":"string", "enum":["change", "create", "delete"]},
            "version":{"type":"integer", "minimum":1, "maximum":i64::MAX, "description":"Entry version read, required for change or delete; refused if it is no longer in force."},
            "rationale":{"type":"string", "minLength":1, "maxLength":PROPOSAL_RATIONALE_MAX_CHARACTERS, "description":"One-line reason for the proposal."},
            "target_path":path(), "target_entry_id":entry_id(), "name":display_name(), "path":path(),
            "summary":{"type":"string", "minLength":1, "maxLength":KNOWLEDGE_SUMMARY_MAX_CHARACTERS},
            "content":{"type":"string", "minLength":1, "maxLength":KNOWLEDGE_CONTENT_MAX_CHARACTERS,
                "description":"Nonempty Markdown, at most 50,000 characters."},
            "rule":{"type":"boolean", "description":"Whether the entry is a Rule; accepted only with action change."}
        }),
        &["task_id", "action", "rationale"],
        false,
    ))
}

pub(super) fn list_person_requests() -> (ToolName, Tool) {
    with_request_card(tool(
        ToolName::ListPersonRequests,
        "List a space's requests, newest first, with action, status, revision, outdated mark, submitting and last revising agents, requester, target and proposed name and summary. Filter by status and keyword; a keyword matches the proposed name, proposed summary or target name. Repeat the same filters with cursor to read the next page.",
        paged(json!({
            "space_id":space_id(), "keyword":keyword(),
            "status":{"type":"string", "enum":[PersonRequestStatus::Pending.as_str(),
                PersonRequestStatus::Resolved.as_str()]}
        })),
        &["space_id"],
        true,
    ))
}

pub(super) fn get_person_request() -> (ToolName, Tool) {
    with_request_card(tool(
        ToolName::GetPersonRequest,
        "Read one request by request_id, including its assignee, assignment history and each proposal target, content, status, revision, hash, decisions and actors.",
        json!({"request_id":request_id()}),
        &["request_id"],
        true,
    ))
}

pub(super) fn revise_person_request() -> (ToolName, Tool) {
    with_request_card(tool(
        ToolName::RevisePersonRequest,
        "Revise one pending child you proposed with propose_knowledge by request_id and proposal_id. Replace any provided path, name, summary, content or rule (change proposals only); omit replacement fields to refresh its target version and name. A delete request takes no replacement fields. Keeps the key, raises the revision and records your agent name. Returns was_outdated for the request before this revision and outdated for the request after it. No earlier revision is kept. A stale proposal answers knowledge.proposal_stale.",
        json!({"request_id":request_id(), "proposal_id": {"type":"string","format":"uuid","description":"The child proposal ID returned by propose_knowledge or get_request, whose proposal includes its current hash."}, "name":display_name(), "path":path(),
            "summary":{"type":"string", "minLength":1, "maxLength":KNOWLEDGE_SUMMARY_MAX_CHARACTERS},
            "content":{"type":"string", "minLength":1, "maxLength":KNOWLEDGE_CONTENT_MAX_CHARACTERS},
            "rule":{"type":"boolean", "description":"Whether the entry is a Rule; accepted only when revising a change proposal."}}),
        &["request_id", "proposal_id"],
        false,
    ))
}

pub(super) fn withdraw_request() -> (ToolName, Tool) {
    tool(
        ToolName::WithdrawRequest,
        "Withdraw your own request by request_id, or only its open proposal by proposal_id. Other proposals stay unchanged. Returns outcome done and the resulting request; repeating whole withdrawal changes nothing.",
        json!({"request_id":{"type":"string","format":"uuid"}, "proposal_id":{"type":"string","format":"uuid"}}),
        &["request_id"],
        false,
    )
}

fn with_request_card((name, tool): (ToolName, Tool)) -> (ToolName, Tool) {
    let mut meta = MetaObject::new();
    meta.insert("ui".to_owned(), json!({"resourceUri": URI}));
    (name, tool.with_meta(meta))
}

fn path() -> Value {
    json!({"type":"string", "minLength":1, "maxLength":KNOWLEDGE_NAME_MAX_CHARACTERS,
        "description":"Entry name with nonempty slash-separated levels; no dot levels, control characters or surrounding whitespace."})
}

fn entry_id() -> Value {
    json!({"type":"string", "description":"Entry ID from list_knowledge."})
}

fn request_id() -> Value {
    json!({"type":"string", "description":"Request ID from list_requests."})
}

fn keyword() -> Value {
    json!({"type":"string", "minLength":1, "maxLength":KEYWORD_MAX_CHARACTERS})
}

fn display_name() -> Value {
    json!({"type":["string", "null"], "minLength":1, "maxLength":KNOWLEDGE_NAME_MAX_CHARACTERS,
        "description":"Display name override. Null clears the override."})
}
