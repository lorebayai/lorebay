use lorebay_core::{
    CallTarget, Caller, LibraryState, PersonalContextWriter, RemovedTextItem, WriteOperation,
    encode_personal_context_json_string, get_personal_context_with_selectors,
    personal_context_disclosure, propose_personal_context, set_personal_context,
};
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Value, json};

use super::value;
use crate::arguments::Arguments;
use crate::error::ToolError;
use crate::idempotency::{Written, recorded_private, write_once};

pub(super) async fn get(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let space_id = arguments.space_id()?;
    let selectors = arguments.personal_context_selectors();
    let mut result =
        get_personal_context_with_selectors(state, caller, &space_id, &selectors).await?;
    result.disclosure = personal_context_disclosure(state.person_locale(caller).await?);
    let body = result.text.as_deref().map_or_else(
        || "No Personal context in this space.".to_owned(),
        encode_personal_context_json_string,
    );
    let rendered = format!(
        "Space: {}\nRevision: {}\n{}\n{}",
        result.space_name, result.revision, body, result.disclosure
    );
    Ok(private_result(rendered, value(result)?))
}

pub(super) async fn set(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let space_id = arguments.space_id()?;
    let input = arguments.set_personal_context_input()?;
    let call = arguments.write_call(
        caller,
        WriteOperation::SetPersonalContext,
        CallTarget::Space(&space_id),
    );
    let written = write_once(state, call, async |write| {
        let result = set_personal_context(write, caller, &space_id, input).await?;
        let outcome = recorded_private(result.erasure_entry_id);
        Ok::<_, ToolError>((result, outcome))
    })
    .await?;
    let Written::First(result) = written else {
        return Ok(replay_receipt());
    };
    let verb = if result.changed { "saved" } else { "unchanged" };
    let say = append_warnings(
        format!("Personal context {verb} in {}.", result.space_name),
        &result.removed,
    );
    let rendered = format!(
        "Saved\n{} · revision {}\n\nSay\n{say}",
        result.space_name, result.revision
    );
    Ok(private_result(rendered, value(result)?))
}

pub(super) async fn propose(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let space_id = arguments.space_id()?;
    let input = arguments.propose_personal_context_input()?;
    let locale = state.person_locale(caller).await?;
    let call = arguments.write_call(
        caller,
        WriteOperation::ProposePersonalContext,
        CallTarget::Space(&space_id),
    );
    let written = write_once(state, call, async |write| {
        let result = propose_personal_context(write, caller, &space_id, input).await?;
        Ok::<_, ToolError>((result, recorded_private(None)))
    })
    .await?;
    let Written::First(mut result) = written else {
        return Ok(replay_receipt());
    };
    result.disclosure = personal_context_disclosure(locale);
    let agent_name = match &result.proposal.writer {
        PersonalContextWriter::Agent { name, .. } | PersonalContextWriter::Person { name, .. } => {
            name.as_str()
        }
    };
    let say = append_warnings(
        format!(
            "{agent_name} suggests this Personal context in {}. Nothing has been saved.",
            result.space_name
        ),
        &result.removed,
    );
    let current = encode_personal_context_json_string(result.current_text.as_deref().unwrap_or(""));
    let proposed = encode_personal_context_json_string(&result.proposal.text);
    let rendered = format!(
        "Saved\n{} · revision {}\n\nSay\n{say}\n\nCurrent: {current}\nProposed: {proposed}\n\n{}",
        result.space_name, result.revision, result.disclosure
    );
    Ok(private_result(rendered, value(result)?))
}

fn private_result(rendered: String, structured: Value) -> CallToolResult {
    let mut result = CallToolResult::success(vec![ContentBlock::text(rendered)]);
    result.structured_content = Some(structured);
    result
}

fn replay_receipt() -> CallToolResult {
    private_result(
        "Already recorded. Read Personal context again.".to_owned(),
        json!({"outcome": "done", "replayed": true}),
    )
}

fn append_warnings(mut base: String, removed: &[RemovedTextItem]) -> String {
    for item in removed {
        base.push(' ');
        base.push_str(&item.warning());
    }
    base
}
