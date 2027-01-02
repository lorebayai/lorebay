use std::str::from_utf8;

use aws_lc_rs::constant_time::verify_slices_are_equal;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_only;
use super::person_requests::read_request_in_tenant;
use super::request_ask::{approval_page, invalid, is_step_up_page_only};
use super::request_decide::decide_in_form;
use super::request_reads::shared_request_words;
use super::request_relays::{RelayAct, RelayTarget, relay_gate_at};
use super::short_links::request_short_link;
use super::step_ups::step_up_decisions;
use super::stored::stored_id;
use crate::entity::space_person_request;
use crate::repository::PersonRequestRepository;
use crate::{
    ActorChannel, CallTarget, Caller, DecidedRequest, LibraryState, OperationHandle, PersonRequest,
    PersonRequestError, PersonRequestStatus, RequestAsker, RequestOption, RequestWords, TargetKind,
    Write, messages,
};

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FormAnswer {
    #[builder(default = None)]
    pub option: Option<String>,
    #[builder(default = None)]
    pub text: Option<String>,
    #[builder(default = None)]
    pub note: Option<String>,
    #[builder(default = None)]
    pub version: Option<i64>,
}

#[derive(Clone, Debug)]
pub enum FormOffer {
    Form {
        request: Box<PersonRequest>,
        options: Vec<RequestOption>,
        note_limit: usize,
        request_state: String,
    },
    None,
    Open {
        url: String,
        key: Option<String>,
    },
    Outcome,
    ReadOnly(String),
    Removed(String),
}

#[derive(Clone, Debug)]
pub enum FormOutcome {
    Outcome(String),
    ReadOnly(String),
    Recorded(Box<DecidedRequest>),
    Refused {
        sentence: String,
        page: Option<String>,
    },
    Removed(String),
}

/// Authenticates a form retry for this caller and raising tool before any creation is skipped.
pub fn form_request_id(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    request_state: &str,
) -> Result<Uuid, PersonRequestError> {
    let open = || {
        let bytes = URL_SAFE_NO_PAD.decode(request_state).ok()?;
        let (id, mac) = bytes.split_first_chunk()?;
        let id = Uuid::from_bytes(*id);
        let expected = form_mac(state, caller, tool, "form", &id.to_string())?;
        verify_slices_are_equal(&expected, mac).ok()?;
        Some(id)
    };
    open().ok_or_else(|| {
        invalid(
            "requestState",
            agent_only("The form's requestState is invalid."),
        )
    })
}

/// Seals a completed tool body for an `open` URL round bound to this caller and raising tool.
pub fn sealed_open(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    body: &serde_json::Value,
) -> Result<String, PersonRequestError> {
    let subject =
        serde_json::to_string(body).map_err(|e| PersonRequestError::Internal(e.into()))?;
    let mac = form_mac(state, caller, tool, "open", &subject).ok_or_else(|| {
        invalid(
            "requestState",
            agent_only("An open round needs an agent sign-in."),
        )
    })?;
    let mut bytes = subject.into_bytes();
    bytes.extend_from_slice(&mac);
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Verifies and unpacks a sealed tool body from an `open` URL round retry.
pub fn opened_result(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    request_state: &str,
) -> Result<serde_json::Value, PersonRequestError> {
    let open = || {
        let bytes = URL_SAFE_NO_PAD.decode(request_state).ok()?;
        let (payload, mac) = bytes.split_last_chunk::<32>()?;
        let subject = from_utf8(payload).ok()?;
        let expected = form_mac(state, caller, tool, "open", subject)?;
        verify_slices_are_equal(&expected, mac).ok()?;
        serde_json::from_str(subject).ok()
    };
    open().ok_or_else(|| {
        invalid(
            "requestState",
            agent_only("The form's requestState is invalid."),
        )
    })
}

/// Offers a Question form or an open URL for a waiting request on the attended sign-in's person.
pub async fn read_form_offer(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    request_id: &str,
) -> Result<FormOffer, PersonRequestError> {
    if !caller.is_agent() || shared_request_words(state, caller).await?.is_some() {
        return Ok(FormOffer::None);
    }
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Object(TargetKind::Request, request_id),
            async |handle| {
                let (request, _) =
                    read_request_in_tenant((handle, state), caller, request_id).await?;
                let row = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .read_in_tenant(&caller.tenant_id, request_id)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                if row.take_option_id.is_some() || row.waits_on != stored_id(caller.person_id()) {
                    return Ok(FormOffer::None);
                }
                if request.details.status != PersonRequestStatus::Pending {
                    return Ok(FormOffer::Outcome);
                }
                if row.kind == "question" && row.words_removed {
                    return Ok(FormOffer::Removed(words_removed_line(&request).english()));
                }
                if let Some(sentence) = &request.details.held_space_detail {
                    return Ok(FormOffer::ReadOnly(sentence.clone()));
                }
                if row.kind != "question" {
                    return offer_open(
                        handle,
                        state,
                        caller,
                        &row,
                        (request_id, request.details.key),
                    )
                    .await;
                }
                offer_question((handle, state), caller, tool, (&row, request)).await
            },
        )
        .await
}

async fn offer_open(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    row: &space_person_request::Model,
    (request_id, key): (&str, Option<String>),
) -> Result<FormOffer, PersonRequestError> {
    let Some(sign_in) = state.relay_sign_in(handle.transaction(), caller).await? else {
        return Ok(FormOffer::None);
    };
    if sign_in.unattended || sign_in.posts || is_step_up_page_only(state.settings(), row) {
        return Ok(FormOffer::None);
    }
    Ok(
        match open_page(handle, state, caller, row, request_id).await? {
            Some(url) => FormOffer::Open { url, key },
            None => FormOffer::None,
        },
    )
}

async fn offer_question(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    tool: &str,
    (row, request): (&space_person_request::Model, PersonRequest),
) -> Result<FormOffer, PersonRequestError> {
    match relay_gate_at(
        (state, handle.transaction()),
        caller,
        RelayTarget::Request(row),
        (false, RelayAct::Answer),
    )
    .await
    {
        Ok(Some(_)) => {}
        Ok(None) | Err(PersonRequestError::RelayNotAllowed(_)) => {
            return Ok(FormOffer::None);
        }
        Err(error) => return Err(error),
    }
    let Some(RequestWords::Question(words)) = &request.details.words else {
        return Ok(FormOffer::None);
    };
    let options = words.options.clone();
    let request_state = sealed_form(state, caller, tool, row.id)?;
    Ok(FormOffer::Form {
        request: Box::new(request),
        options,
        note_limit: state.settings().core.texts.note,
        request_state,
    })
}

async fn open_page(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    row: &space_person_request::Model,
    request_id: &str,
) -> Result<Option<String>, PersonRequestError> {
    if row.kind == "approval" {
        return approval_page((handle.transaction(), state), &caller.tenant_id, row).await;
    }
    let pages = state.settings().decision_pages;
    let has_page = if pages.space || pages.inbox {
        true
    } else if pages.step_up {
        step_up_serves(handle, state, caller, request_id).await?
    } else {
        false
    };
    if !has_page {
        return Ok(None);
    }
    if let Some(link) = request_short_link(state.settings(), &row.link_token) {
        return Ok(Some(link));
    }
    approval_page((handle.transaction(), state), &caller.tenant_id, row).await
}

async fn step_up_serves(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<bool, PersonRequestError> {
    // Agent projections strip decision choices, so check step-up eligibility as the waiting person.
    let person = Caller {
        agent: None,
        agent_sign_in_id: None,
        channel: Some(ActorChannel::Web),
        ..caller.clone()
    };
    match read_request_in_tenant((handle, state), &person, request_id).await {
        Ok((as_person, _)) => Ok(!step_up_decisions(state.settings(), &as_person).is_empty()),
        Err(PersonRequestError::NotFound) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Records a harness form confirmation under the ordinary Question decision lock and relay rules.
pub async fn answer_request_in_form(
    write: &mut Write<'_>,
    caller: &Caller,
    tool: &str,
    request_state: &str,
    answer: FormAnswer,
) -> Result<FormOutcome, PersonRequestError> {
    let request = form_request_id(write.state(), caller, tool, request_state)?;
    decide_in_form(write, caller, request, answer).await
}

pub(super) fn asker_name(request: &PersonRequest) -> &str {
    match &request.details.asker {
        RequestAsker::Agent { name, .. } | RequestAsker::Person { name, .. } => name,
    }
}

pub(super) fn words_removed_line(request: &PersonRequest) -> Message {
    message!(
        messages,
        "request-form-words-removed",
        asker = MessageValue::Text(asker_name(request).to_owned())
    )
}

fn sealed_form(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    request: Uuid,
) -> Result<String, PersonRequestError> {
    let mut bytes = request.as_bytes().to_vec();
    bytes.extend(
        form_mac(state, caller, tool, "form", &request.to_string())
            .ok_or_else(|| invalid("requestState", agent_only("A form needs an agent sign-in.")))?,
    );
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn form_mac(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    mode: &str,
    subject: &str,
) -> Option<[u8; 32]> {
    let binding = json!([
        mode,
        caller.tenant_id,
        caller.agent_sign_in_id.as_deref()?,
        caller.agent_id()?,
        tool,
        subject
    ]);
    Some(state.request_state_mac(&binding.to_string()))
}
