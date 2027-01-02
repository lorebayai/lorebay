use std::collections::BTreeMap;

use lorebay_core::{
    Caller, FormAnswer, FormOffer, FormOutcome, LibraryState, PersonRequest, RequestAsker,
    RequestWords, WriteOperation, answer_request_in_form, form_request_id, opened_result,
    read_form_offer, relay_copy_say, sealed_open,
};
use lorebay_messages::{Locale, Value as MessageValue, message};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ElicitResult, ElicitationAction,
    InputRequest, InputRequiredResult, ProtocolVersion, RequestMetaObject,
};
use serde::Deserialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::error::ToolError;
use crate::messages;
use crate::tools::knowledge::repeat_ask;

const INPUT_KEY: &str = "answer";
const OPEN_KEY: &str = "open";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Shows {
    Cards,
    Elicit { form: bool, url: bool },
    Text,
}

impl Shows {
    pub(super) fn for_call(meta: &RequestMetaObject) -> Self {
        let Some(capabilities) = meta.client_capabilities() else {
            return Self::Text;
        };
        if capabilities
            .extensions
            .as_ref()
            .is_some_and(|extensions| extensions.contains_key("io.modelcontextprotocol/ui"))
        {
            Self::Cards
        } else if meta
            .protocol_version()
            .is_some_and(|version| version.as_str() >= ProtocolVersion::V_2026_07_28.as_str())
            && let Some(elicitation) = capabilities.elicitation
        {
            let form = elicitation.form.is_some();
            let url = elicitation.url.is_some();
            if form || url {
                Self::Elicit { form, url }
            } else {
                Self::Text
            }
        } else {
            Self::Text
        }
    }
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
struct SubmittedAnswer {
    answer: String,
    text: Option<String>,
    note: Option<String>,
}

pub(super) async fn offer(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    (mut result, raised_id): (CallToolResult, Option<Uuid>),
    shows: Shows,
) -> Result<CallToolResponse, ToolError> {
    let Shows::Elicit {
        form: can_form,
        url: can_url,
    } = shows
    else {
        return Ok(result.into());
    };
    if result.is_error == Some(true) {
        return Ok(result.into());
    }
    let Some(id) = raised_id else {
        return Ok(result.into());
    };
    match read_form_offer(state, caller, tool, &id.to_string()).await? {
        offer @ FormOffer::Form { .. } if can_form => {
            let notice = result
                .structured_content
                .as_ref()
                .and_then(|body| body.get("removed"))
                .and_then(Value::as_array)
                .map(|removed| {
                    removed
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n")
                });
            form(offer, notice, state.person_locale(caller).await?)
        }
        FormOffer::Removed(line) if can_form => {
            crate::attach_field(&mut result, "say", json!(line));
            Ok(result.into())
        }
        FormOffer::Open { url, key } if can_url => {
            open_round(state, caller, tool, (&url, key.as_deref(), id), result).await
        }
        _ => Ok(result.into()),
    }
}

pub(super) async fn retry(
    state: &LibraryState,
    caller: &Caller,
    request: &CallToolRequestParams,
    shows: Shows,
) -> Result<CallToolResponse, ToolError> {
    let tool = request.name.as_ref();
    let handle = request.request_state.as_deref().ok_or_else(invalid_retry)?;
    if let Ok(body) = opened_result(state, caller, tool, handle) {
        return Ok(CallToolResult::structured(body).into());
    }
    let id = form_request_id(state, caller, tool, handle)?;
    if tool != "ask_question" {
        return Err(invalid_retry());
    }
    let responses = request
        .input_responses
        .as_ref()
        .filter(|responses| responses.len() == 1)
        .ok_or_else(invalid_retry)?;
    let response: ElicitResult = serde_json::from_value(
        responses
            .get(INPUT_KEY)
            .cloned()
            .ok_or_else(invalid_retry)?,
    )
    .map_err(|_| invalid_retry())?;
    if response.action != ElicitationAction::Accept {
        return repeat_ask(state, caller, id).await.map(Into::into);
    }
    let answer: SubmittedAnswer =
        serde_json::from_value(response.content.ok_or_else(invalid_retry)?)
            .map_err(|_| invalid_retry())?;
    if answer.answer == "write"
        && answer
            .text
            .as_deref()
            .is_none_or(|text| text.trim().is_empty())
    {
        let offer = read_form_offer(state, caller, tool, &id.to_string()).await?;
        if matches!(offer, FormOffer::Form { .. }) {
            let locale = state.person_locale(caller).await?;
            return form(
                offer,
                message!(messages, "mcp-form-needs-text").render(&locale),
                locale,
            );
        }
    }
    let written = answer.answer == "write";
    let input = FormAnswer {
        option: (!written).then_some(answer.answer),
        text: written.then(|| answer.text.unwrap_or_default()),
        note: answer.note,
        version: None,
    };
    lorebay_http::record_write_operation(lorebay_core::WriteOperation::AnswerRequest.as_str());
    lorebay_http::record_write_target(Some(id));
    let outcome = state
        .run_write(async |write| answer_request_in_form(write, caller, tool, handle, input).await)
        .await?;
    complete(state, caller, id, outcome, shows).await
}

async fn complete(
    state: &LibraryState,
    caller: &Caller,
    id: Uuid,
    outcome: FormOutcome,
    shows: Shows,
) -> Result<CallToolResponse, ToolError> {
    let mut removed = Vec::new();
    let can_url = matches!(shows, Shows::Elicit { url: true, .. });
    let mut refused_page = None;
    let say = match outcome {
        FormOutcome::Recorded(recorded) => {
            removed = recorded.removed;
            relay_copy_say(
                state,
                caller,
                WriteOperation::AnswerRequest,
                &id.to_string(),
            )
            .await
            .map_err(ToolError::from)?
            .map(Value::String)
        }
        FormOutcome::Outcome(sentence)
        | FormOutcome::ReadOnly(sentence)
        | FormOutcome::Removed(sentence) => Some(json!(sentence)),
        FormOutcome::Refused { sentence, page } => {
            if can_url && let Some(page) = page {
                refused_page = Some(page);
                Some(json!(sentence))
            } else {
                Some(json!(
                    page.filter(|page| !sentence.contains(page))
                        .map_or(sentence.clone(), |page| format!(
                            "{sentence} Open in Lorebay: {page}"
                        ))
                ))
            }
        }
    };
    let mut result = repeat_ask(state, caller, id).await?;
    if let Some(mut body) = result.structured_content.take() {
        if let Some(say) = say {
            body["say"] = say;
        } else if let Some(body) = body.as_object_mut() {
            body.remove("say");
        }
        if !removed.is_empty() {
            body["removed"] = json!(removed);
        }
        result = CallToolResult::structured(body);
    }
    if let Some(page) = refused_page {
        return open_round(state, caller, "ask_question", (&page, None, id), result).await;
    }
    Ok(result.into())
}

async fn open_round(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    (url, key, id): (&str, Option<&str>, Uuid),
    result: CallToolResult,
) -> Result<CallToolResponse, ToolError> {
    let Some(body) = result.structured_content.as_ref() else {
        return Ok(result.into());
    };
    let request_state = sealed_open(state, caller, tool, body)?;
    let locale = state.person_locale(caller).await?;
    let prompt = match key {
        Some(key) => message!(
            messages,
            "mcp-open-request",
            key = MessageValue::Text(key.to_owned())
        )
        .render(&locale),
        None => message!(messages, "mcp-open-request-unnamed").render(&locale),
    }
    .unwrap_or_default();
    let input: InputRequest = serde_json::from_value(json!({
        "method": "elicitation/create",
        "params": {
            "mode": "url",
            "message": prompt,
            "url": url,
            "elicitationId": id.to_string(),
        }
    }))
    .map_err(|_| ToolError::internal())?;
    Ok(InputRequiredResult::new(
        Some(BTreeMap::from([(OPEN_KEY.into(), input)])),
        Some(request_state),
    )
    .into())
}

fn invalid_retry() -> ToolError {
    ToolError::validation_field(
        "inputResponses",
        "invalid",
        "The form's input response is invalid.",
    )
}

fn form(
    offer: FormOffer,
    notice: Option<String>,
    locale: Locale,
) -> Result<CallToolResponse, ToolError> {
    let FormOffer::Form {
        request,
        options,
        note_limit,
        request_state,
    } = offer
    else {
        return Err(ToolError::internal());
    };
    let mut prompt = form_prompt(&request, locale)?;
    if let Some(notice) = notice {
        prompt.push_str(&format!("\n\n{notice}"));
    }
    let mut choices: Vec<_> = options
        .iter()
        .map(|option| json!({"const": option.id, "title": option.label}))
        .collect();
    choices.push(json!({"const":"write", "title":message!(messages,"mcp-form-write").render(&locale).unwrap_or_default()}));
    let properties = json!({
        "answer": {"type":"string", "title":message!(messages,"mcp-form-answer").render(&locale).unwrap_or_default(), "oneOf":choices},
        "text": {"type":"string", "title":message!(messages,"mcp-form-text").render(&locale).unwrap_or_default(), "maxLength":note_limit},
        "note": {"type":"string", "title":message!(messages,"mcp-form-note").render(&locale).unwrap_or_default(), "maxLength":note_limit}
    });
    let input: InputRequest = serde_json::from_value(json!({"method":"elicitation/create", "params":{
        "mode":"form", "message":prompt, "requestedSchema":{"type":"object", "required":["answer"], "properties":properties}
    }})).map_err(|_| ToolError::internal())?;
    Ok(InputRequiredResult::new(
        Some(BTreeMap::from([(INPUT_KEY.into(), input)])),
        Some(request_state),
    )
    .into())
}

fn form_prompt(request: &PersonRequest, locale: Locale) -> Result<String, ToolError> {
    let Some(RequestWords::Question(words)) = &request.details.words else {
        return Err(ToolError::internal());
    };
    let asker = match &request.details.asker {
        RequestAsker::Agent { name, .. } | RequestAsker::Person { name, .. } => name,
    };
    let context = form_context(request);
    let mut prompt = message!(
        messages,
        "mcp-question-form",
        asker = MessageValue::Text(asker.clone()),
        context = MessageValue::Text(context),
        question = MessageValue::Text(words.question.clone())
    )
    .render(&locale)
    .unwrap_or_default();
    if let Some(why) = &words.why {
        prompt.push_str(&format!(
            "\n\n{}",
            message!(
                messages,
                "mcp-form-why",
                why = MessageValue::Text(why.clone())
            )
            .render(&locale)
            .unwrap_or_default()
        ));
    }
    if let Some(meanwhile) = &words.meanwhile {
        prompt.push_str(&format!(
            "\n\n{}",
            message!(
                messages,
                "mcp-form-meanwhile",
                meanwhile = MessageValue::Text(meanwhile.clone())
            )
            .render(&locale)
            .unwrap_or_default()
        ));
    }
    if let Some(no_answer) = &words.if_no_answer {
        prompt.push_str(&format!(
            "\n\n{}",
            message!(
                messages,
                "mcp-form-if-no-answer",
                by = MessageValue::Text(no_answer.by.wire_value()),
                text = MessageValue::Text(no_answer.text.clone())
            )
            .render(&locale)
            .unwrap_or_default()
        ));
    }
    Ok(prompt)
}

fn form_context(request: &PersonRequest) -> String {
    [
        request.details.task.as_ref().map(|task| task.key.clone()),
        request.details.source_task_title.clone().or_else(|| {
            request
                .details
                .target
                .as_ref()
                .filter(|target| target.kind == "task")
                .map(|target| target.title.clone())
        }),
        request
            .details
            .space
            .as_ref()
            .map(|space| space.name.clone()),
        request.details.key.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}
