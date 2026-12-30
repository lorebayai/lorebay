use aws_lc_rs::constant_time::verify_slices_are_equal;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_only;
use super::person_requests::read_request_in_tenant;
use super::request_ask::invalid;
use super::request_decide::decide_in_form;
use super::request_reads::shared_request_words;
use super::request_relays::{RelayAct, RelayTarget, relay_gate_at};
use super::stored::stored_id;
use crate::repository::PersonRequestRepository;
use crate::{
    CallTarget, Caller, DecidedRequest, LibraryState, PersonRequest, PersonRequestError,
    PersonRequestStatus, RequestOption, RequestWords, TargetKind, Write,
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
    Outcome,
    ReadOnly(String),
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
        let expected = form_mac(state, caller, tool, id)?;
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

/// Offers a Question, excluding task offers, waiting on the attended sign-in's own person.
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
                if row.kind != "question"
                    || row.take_option_id.is_some()
                    || row.waits_on != stored_id(caller.person_id())
                {
                    return Ok(FormOffer::None);
                }
                if request.details.status != PersonRequestStatus::Pending {
                    return Ok(FormOffer::Outcome);
                }
                if let Some(sentence) = &request.details.held_space_detail {
                    return Ok(FormOffer::ReadOnly(sentence.clone()));
                }
                match relay_gate_at(
                    (state, handle.transaction()),
                    caller,
                    RelayTarget::Request(&row),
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
            },
        )
        .await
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

fn sealed_form(
    state: &LibraryState,
    caller: &Caller,
    tool: &str,
    request: Uuid,
) -> Result<String, PersonRequestError> {
    let mut bytes = request.as_bytes().to_vec();
    bytes
        .extend(form_mac(state, caller, tool, request).ok_or_else(|| {
            invalid("requestState", agent_only("A form needs an agent sign-in."))
        })?);
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn form_mac(state: &LibraryState, caller: &Caller, tool: &str, request: Uuid) -> Option<[u8; 32]> {
    let binding = json!([
        "form",
        caller.tenant_id,
        caller.agent_sign_in_id.as_deref()?,
        caller.agent_id()?,
        tool,
        request
    ]);
    Some(state.request_state_mac(&binding.to_string()))
}
