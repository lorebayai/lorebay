use lorebay_core::{
    AskApproval, AskControlOperation, AskQuestion, AskedRequest, CallTarget, Caller,
    DecidedRequest, KnowledgeChanges, LibraryState, OfferTask, PersonRequest, PersonRequestError,
    PersonRequestRevision, PersonRequestSource, PersonRequestTarget, RequestAnswer, RequestDecline,
    RequestRead, RequestWords, SpaceIdentity, SubmittedPersonRequest, TargetKind, Write,
    WriteOperation, answer_request_in_namespace, approval_words, ask_approval,
    ask_control_operation, ask_question, control_wait, decline_request_in_namespace,
    list_knowledge, list_request_reads, offer_task, present_person_request, question_words,
    read_knowledge_entry, read_knowledge_entry_by_id, read_person_request_after_withdrawal,
    read_person_request_by_id, read_person_request_by_proposal_id,
    read_person_request_in_namespace_with_space, read_person_request_snapshot, read_task_by_id,
    resent_approval_words, revise_person_request_by_id, rule_words,
    submit_person_request_with_space, withdraw_person_request,
};
use lorebay_http::{WriteOutcome, WriteResult};
use lorebay_messages::Message;
use rmcp::model::CallToolResult;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Arguments, ToolError, ToolName, page_response, target, value};
use crate::arguments::id_only;
use crate::catalog::OwnedCallTarget;
use crate::idempotency::{Written, first_id, record_id, recorded, write_once};
use crate::request_card::ReadMode;

pub(super) async fn ask(
    state: &LibraryState,
    caller: &Caller,
    name: ToolName,
    arguments: &Arguments,
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    let operation = if matches!(name, ToolName::AskQuestion | ToolName::OfferTask) {
        WriteOperation::AskQuestion
    } else {
        WriteOperation::AskApproval
    };
    let input = Ask::parse(name, arguments)?;
    let waits = matches!(input, Ask::Control(_));
    let space_id = ask_space(state, &input, arguments)?;
    let target = space_id
        .as_deref()
        .map_or(CallTarget::None, CallTarget::Space);
    let call = arguments.write_call(caller, operation, target);
    let written = write_once(state, call, async |write| {
        let asked = input.send(write, caller, space_id.as_deref()).await?;
        let id = record_id(&asked.request.details.id)?;
        Ok::<_, ToolError>((asked, recorded(id)))
    })
    .await?;
    let asked = settle_asked(state, caller, waits, written).await?;
    let request_id = match &asked {
        RequestRead::Full(asked) if name != ToolName::OfferTask => {
            Uuid::parse_str(&asked.request.details.id).ok()
        }
        _ => None,
    };
    Ok((asked_result(state, caller, waits, asked).await?, request_id))
}

pub(crate) async fn repeat_ask(
    state: &LibraryState,
    caller: &Caller,
    request: Uuid,
) -> Result<CallToolResult, ToolError> {
    let written = Written::Repeated(recorded(request));
    let asked = settle_asked(state, caller, false, written).await?;
    asked_result(state, caller, false, asked).await
}

async fn asked_result(
    state: &LibraryState,
    caller: &Caller,
    waits: bool,
    asked: RequestRead<AskedRequest>,
) -> Result<CallToolResult, ToolError> {
    let RequestRead::Full(asked) = asked else {
        return Ok(CallToolResult::structured(value(WriteResult {
            outcome: if waits {
                WriteOutcome::Waiting
            } else {
                WriteOutcome::Done
            },
            result: asked,
        })?));
    };
    let space = asked.request.details.space.clone();
    let mut body = if waits {
        waiting_body(state, caller, asked.request).await?
    } else {
        let mut body = value(WriteResult::done(asked.request))?;
        if let Some(address) = asked.address {
            body["address"] = json!(address);
        }
        with_say(body, asked.say.as_deref())
    };
    if !asked.removed.is_empty() {
        body["removed"] = json!(asked.removed);
    }
    request_result(body, space)
}

fn ask_space(
    state: &LibraryState,
    input: &Ask,
    arguments: &Arguments,
) -> Result<Option<String>, ToolError> {
    let spaceless = matches!(
        input,
        Ask::Control(control)
            if state
                .settings()
                .control_operations
                .get(&control.operation)
                .is_some_and(|op| !op.in_space())
    );
    if spaceless && arguments.optional_string("space_id").is_some() {
        return Err(ToolError::validation_field(
            "space_id",
            "unexpected",
            "This operation takes no space.",
        ));
    }
    if spaceless {
        Ok(None)
    } else {
        Ok(Some(arguments.space_id()?))
    }
}

async fn settle_asked(
    state: &LibraryState,
    caller: &Caller,
    waits: bool,
    written: Written<AskedRequest>,
) -> Result<RequestRead<AskedRequest>, ToolError> {
    match written {
        Written::First(asked) => Ok(RequestRead::Full(asked)),
        Written::Repeated(outcome) => {
            let (request, _) =
                read_person_request_by_id(state, caller, &first_id(&outcome)?.to_string()).await?;
            let request = present_person_request(state, caller, request).await?;
            let request = match request {
                RequestRead::Full(request) => request,
                RequestRead::Waiting { say, address } => {
                    return Ok(RequestRead::Waiting { say, address });
                }
            };
            // A control operation's answer words itself in `waiting_body`.
            let say = if waits {
                None
            } else {
                resent_approval_words(state, caller, &request).await?
            };
            Ok(RequestRead::Full(AskedRequest {
                request,
                say,
                address: None,
                inbox: None,
                removed: Vec::new(),
            }))
        }
    }
}

pub(super) async fn list(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    page_response(
        list_knowledge(
            state,
            caller,
            &arguments.space_id()?,
            arguments.page()?,
            arguments.knowledge_filters()?,
        )
        .await?,
    )
}

pub(super) async fn read(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let entry = match arguments.entry_id()? {
        Some(entry_id) => read_knowledge_entry_by_id(state, caller, &entry_id).await?,
        None => {
            let space = arguments.space_id()?;
            read_knowledge_entry(state, caller, &space, arguments.knowledge_target()?).await?
        }
    };
    if matches!(
        entry.state,
        lorebay_core::KnowledgeEntryState::InForce
            | lorebay_core::KnowledgeEntryState::ChangeWaiting
    ) && let Some(space_id) = entry
        .space
        .as_ref()
        .and_then(|space| uuid::Uuid::parse_str(&space.id).ok())
        && let Ok(entry_id) = uuid::Uuid::parse_str(&entry.id)
    {
        lorebay_core::record_knowledge_reads(state, caller, space_id, &[entry_id]).await;
    }
    value(entry)
}

pub(super) async fn propose(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    let task_id = arguments.string("task_id")?;
    let content = arguments.person_request()?;
    let source = PersonRequestSource::Task(target(&task_id));
    let call = arguments.write_call(
        caller,
        WriteOperation::SubmitPersonRequest,
        target(&task_id),
    );
    let written = write_once(state, call, async |write| {
        let written = submit_person_request_with_space(write, caller, source, content).await?;
        let id = record_id(
            written
                .0
                .proposal_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Submission has no proposal"))?,
        )?;
        Ok::<_, ToolError>((written, recorded(id)))
    })
    .await?;
    let (request, space) = match written {
        Written::First(written) => written,
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?;
            let (request, space) =
                read_person_request_by_proposal_id(state, caller, &id.to_string()).await?;
            let request = present_person_request(state, caller, request).await?;
            let RequestRead::Full(request) = request else {
                let mut body = value(request)?;
                body["proposal_ids"] = json!([id.to_string()]);
                return Ok((CallToolResult::structured(body), None));
            };
            let read = read_task_by_id(state, caller, &task_id, None).await?;
            (
                SubmittedPersonRequest {
                    say: rule_words(state.settings(), &request).map(str::to_owned),
                    address: None,
                    removed: Vec::new(),
                    person_request: request,
                    task_title: Some(read.task.title),
                    proposal_ids: vec![id.to_string()],
                },
                space,
            )
        }
    };
    let request_id = Uuid::parse_str(&request.person_request.details.id).ok();
    Ok((request_result(request, Some(space))?, request_id))
}

pub(super) async fn person_requests(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    match arguments.optional_string("view").as_deref() {
        Some("relayed") => {
            arguments.refuse_fields(&["status", "keyword"])?;
            let filters = lorebay_core::WaitingRequestFilters {
                space: arguments.optional_id("space_id"),
                agent: arguments.optional_id("agent"),
                kind: arguments.optional_string("kind"),
                ..Default::default()
            };
            return value(
                lorebay_core::list_relayed_decisions(state, caller, arguments.page()?, filters)
                    .await?,
            );
        }
        None | Some("all") => arguments.refuse_fields(&["agent", "kind"])?,
        _ => {
            return Err(ToolError::validation_field(
                "view",
                "invalid",
                "Choose all or relayed.",
            ));
        }
    }
    page_response(
        list_request_reads(
            state,
            caller,
            &arguments.space_id()?,
            arguments.page()?,
            arguments.person_request_filters()?,
        )
        .await?,
    )
}

pub(super) async fn person_request(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
    delivery_target: &mut Option<OwnedCallTarget>,
    read_mode: ReadMode,
) -> Result<CallToolResult, ToolError> {
    let request_ref = arguments.string("request_id")?;
    let (request, space) = if read_mode == ReadMode::Card {
        read_person_request_snapshot(state, caller, &request_ref).await?
    } else {
        read_person_request_in_namespace_with_space(state, caller, &request_ref, true).await?
    };
    *delivery_target = Some(OwnedCallTarget::Object(
        TargetKind::Request,
        request.details.id.clone(),
    ));
    let mut request = match lorebay_core::present_person_request(state, caller, request).await? {
        lorebay_core::RequestRead::Full(request) => request,
        waiting => return Ok(CallToolResult::structured(value(waiting)?)),
    };
    if read_mode == ReadMode::Ordinary {
        lorebay_core::record_pickup_if_needed(state, caller, &mut request).await?;
    }
    let worded = approval_words(state, caller, &request)
        .await?
        .or_else(|| rule_words(state.settings(), &request).map(str::to_owned));
    let erased = match &request.details.words {
        Some(RequestWords::Proposal(words)) => words
            .erased_at
            .as_ref()
            .map(|at| format!("Erased · {}", at.0.format("%b %-d"))),
        _ => None,
    };
    let erased = erased.or_else(|| {
        let lines = request
            .details
            .proposals
            .iter()
            .filter_map(|child| child.erased.as_ref())
            .map(|erased| erased.words().english())
            .collect::<Vec<_>>();
        (!lines.is_empty()).then(|| lines.join("\n"))
    });
    let combined = match (worded, erased) {
        (Some(words), Some(erased)) => Some(format!("{words}\n{erased}")),
        (words, erased) => words.or(erased),
    };
    let say = match combined {
        Some(say) => Some(say),
        None => question_words(state, caller, &request).await?,
    };
    request_result(with_say(value(request)?, say.as_deref()), space)
}

pub(super) async fn revise(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    let request_id = arguments.string("request_id")?;
    let proposal_id = arguments.optional_id("proposal_id").unwrap_or_default();
    let revision = revision_input(arguments, &proposal_id)?;
    let call = arguments.write_call(
        caller,
        WriteOperation::RevisePersonRequest,
        CallTarget::Object(TargetKind::Request, &request_id),
    );
    let written = write_once(state, call, async |write| {
        let written = revise_person_request_by_id(write, caller, &request_id, revision).await?;
        let id = record_id(if written.0.proposal_id.is_empty() {
            &written.0.person_request.details.id
        } else {
            &written.0.proposal_id
        })?;
        Ok::<_, ToolError>((written, recorded(id)))
    })
    .await?;
    match written {
        Written::First((request, space)) => {
            let raised = Uuid::parse_str(&request.person_request.details.id).ok();
            let say = rule_words(state.settings(), &request.person_request);
            Ok((
                request_result(with_say(value(request)?, say), Some(space))?,
                raised,
            ))
        }
        // The write's record holds no outdated mark, so a repeat can't say whether the request was outdated.
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?;
            let (request, space) = if proposal_id.is_empty() {
                lorebay_core::read_person_request_by_id(state, caller, &id.to_string()).await?
            } else {
                let (request, space) =
                    read_person_request_by_proposal_id(state, caller, &id.to_string()).await?;
                (request, Some(space))
            };
            let (mut request, space, raised) =
                match present_person_request(state, caller, request).await? {
                    RequestRead::Full(request) => {
                        let raised = Uuid::parse_str(&request.details.id).ok();
                        (
                            with_say(value(&request)?, rule_words(state.settings(), &request)),
                            space,
                            raised,
                        )
                    }
                    notice => (value(notice)?, None, None),
                };
            if !proposal_id.is_empty() {
                request["proposal_id"] = json!(id.to_string());
            }
            Ok((request_result(request, space)?, raised))
        }
    }
}

pub(super) async fn withdraw(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let request_id = arguments.id("request_id")?;
    let proposal_id = arguments.optional_id("proposal_id");
    let call = arguments.write_call(
        caller,
        WriteOperation::WithdrawRequest,
        CallTarget::Object(TargetKind::Request, &request_id),
    );
    let request_target = PersonRequestTarget::Id(&request_id);
    let proposal = proposal_id.as_deref();
    let written = write_once(state, call, async |write| {
        let request = withdraw_person_request(write, caller, request_target, proposal).await?;
        let id = record_id(&request.details.id)?;
        Ok::<_, ToolError>((request, recorded(id)))
    })
    .await?;
    let request = match written {
        Written::First(request) => RequestRead::Full(request),
        Written::Repeated(outcome) => {
            let request = read_person_request_after_withdrawal(
                state,
                caller,
                &first_id(&outcome)?.to_string(),
            )
            .await?;
            present_person_request(state, caller, request).await?
        }
    };
    let mut result = value(request)?;
    result["outcome"] = json!("done");
    Ok(CallToolResult::structured(result))
}

/// What an ask tool's arguments ask for.
#[derive(Clone)]
enum Ask {
    Approval(AskApproval),
    /// `ask_approval` with `operation`, for a change only the person makes.
    Control(AskControlOperation),
    Offer(OfferTask),
    Question(AskQuestion),
}

impl Ask {
    fn parse(name: ToolName, arguments: &Arguments) -> Result<Self, ToolError> {
        if name == ToolName::OfferTask {
            return arguments.ask_input().map(Self::Offer);
        }
        if name == ToolName::AskQuestion {
            return arguments.question_input().map(Self::Question);
        }
        if arguments.optional_string("operation").is_some() {
            return arguments.ask_input_with_goal().map(Self::Control);
        }
        arguments.approval_input().map(Self::Approval)
    }

    async fn send(
        self,
        write: &mut Write<'_>,
        caller: &Caller,
        space: Option<&str>,
    ) -> Result<AskedRequest, PersonRequestError> {
        match self {
            Self::Approval(input) => {
                ask_approval(
                    write,
                    caller,
                    space.ok_or(PersonRequestError::NotFound)?,
                    input,
                )
                .await
            }
            Self::Control(input) => ask_control_operation(write, caller, space, input).await,
            Self::Offer(input) => {
                offer_task(
                    write,
                    caller,
                    space.ok_or(PersonRequestError::NotFound)?,
                    input,
                )
                .await
            }
            Self::Question(input) => {
                ask_question(
                    write,
                    caller,
                    space.ok_or(PersonRequestError::NotFound)?,
                    input,
                )
                .await
            }
        }
    }
}

async fn waiting_body(
    state: &LibraryState,
    caller: &Caller,
    request: PersonRequest,
) -> Result<Value, ToolError> {
    let wait = control_wait(state, caller, &request).await?;
    Ok(json!({
        "outcome": WriteOutcome::Waiting,
        "request": value(request)?,
        "waiting_on": wait.waiting_on,
        "say": wait.detail.english(),
    }))
}

fn with_say(mut request: Value, say: Option<&str>) -> Value {
    if let Some(say) = say {
        request["say"] = json!(say);
    }
    request
}

fn request_result(
    request: impl Serialize,
    space: Option<SpaceIdentity>,
) -> Result<CallToolResult, ToolError> {
    let mut content = value(request)?;
    if let Some(space) = space {
        content["space"] = value(space)?;
    }
    Ok(CallToolResult::structured(content))
}

pub(super) async fn decline(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let space = arguments.space_id()?;
    let proposal = arguments.id("proposal_id")?;
    let reason = arguments
        .optional_string("reason")
        .as_deref()
        .map(lorebay_core::DeclineReason::try_from)
        .transpose()?;
    let duplicate = arguments
        .optional_string("duplicate_of")
        .map(lorebay_core::KnowledgeTarget::from_reference)
        .transpose()
        .map_err(|_| lorebay_core::PersonRequestError::InvalidDuplicateOf)?;
    let mut rejection = lorebay_core::PersonRequestRejection::new(
        arguments.string("hash")?,
        reason,
        duplicate,
        arguments.optional_string("text"),
    )?;
    rejection.quote = arguments.optional_string("quote");
    let call = arguments.write_call(
        caller,
        WriteOperation::RejectPersonRequest,
        CallTarget::Space(&space),
    );
    let written = write_once(state, call, async |write| {
        let result =
            lorebay_core::reject_person_request(write, caller, &space, &proposal, rejection)
                .await?;
        let id = record_id(&proposal)?;
        Ok::<_, ToolError>((result, recorded(id)))
    })
    .await?;
    finish_proposal(
        state,
        caller,
        (WriteOperation::RejectPersonRequest, &proposal),
        written,
    )
    .await
}

async fn finish_proposal(
    state: &LibraryState,
    caller: &Caller,
    (operation, proposal): (WriteOperation, &str),
    written: Written<lorebay_core::PersonRequestWrite>,
) -> Result<CallToolResult, ToolError> {
    let (result, removed) = settle_proposal_written(state, caller, written).await?;
    let RequestRead::Full(result) = result else {
        return Ok(CallToolResult::structured(value(WriteResult::done(
            result,
        ))?));
    };
    let say = lorebay_core::relay_copy_say(state, caller, operation, proposal).await?;
    let mut body = value(WriteResult::done(result))?;
    if !removed.is_empty() {
        body["removed"] = json!(removed);
    }
    request_result(with_say(body, say.as_deref()), None)
}

async fn settle_proposal_written(
    state: &LibraryState,
    caller: &Caller,
    written: Written<lorebay_core::PersonRequestWrite>,
) -> Result<(RequestRead<PersonRequest>, Vec<String>), ToolError> {
    match written {
        Written::First(result) => Ok((RequestRead::Full(result.request), result.removed)),
        Written::Repeated(outcome) => {
            let (request, _) =
                read_person_request_by_proposal_id(state, caller, &first_id(&outcome)?.to_string())
                    .await?;
            Ok((
                present_person_request(state, caller, request).await?,
                Vec::new(),
            ))
        }
    }
}

pub(super) async fn not_me(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let request_id = arguments.id("request_id")?;
    let input = lorebay_core::NotMeRequestInput {
        decision: arguments.optional_string("decision"),
        quote: arguments.optional_string("quote"),
        hold: None,
        undo: None,
        held: None,
        confirm: arguments.optional_bool("confirm")?,
        preview: arguments.optional_string_list("preview")?,
    };
    let call = arguments.write_call(
        caller,
        WriteOperation::NotMeRequest,
        CallTarget::Object(TargetKind::Request, &request_id),
    );
    let written = write_once(state, call, async |write| {
        let result = lorebay_core::not_me_request(
            write,
            caller,
            PersonRequestTarget::Id(&request_id),
            input,
        )
        .await?;
        let id = record_id(&result.request.details.id)?;
        Ok::<_, ToolError>((result, recorded(id)))
    })
    .await?;
    decided(state, caller, WriteOperation::NotMeRequest, written).await
}

/// Records the person's decision on a Question or Approval through their agent.
pub(super) async fn decide_request(
    state: &LibraryState,
    caller: &Caller,
    name: ToolName,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let request_id = arguments.id("request_id")?;
    let operation = match name {
        ToolName::AnswerRequest => WriteOperation::AnswerRequest,
        _ => WriteOperation::DeclineRequest,
    };
    let call = arguments.write_call(
        caller,
        operation,
        CallTarget::Object(TargetKind::Request, &request_id),
    );
    let written = write_once(state, call, async |write| {
        let result = relay_decision(write, caller, (&request_id, name), arguments).await?;
        let id = record_id(&result.request.details.id)?;
        Ok::<_, ToolError>((result, recorded(id)))
    })
    .await?;
    decided(state, caller, operation, written).await
}

async fn relay_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    (request, name): (&str, ToolName),
    arguments: &Arguments,
) -> Result<DecidedRequest, ToolError> {
    let version = arguments.optional_i64("version");
    let quote = arguments.optional_string("quote");
    Ok(match name {
        ToolName::AnswerRequest => {
            let input = RequestAnswer {
                option: arguments.optional_string("option"),
                text: arguments.optional_string("text"),
                version,
                quote,
                ..RequestAnswer::default()
            };
            answer_request_in_namespace(write, caller, request, input).await?
        }
        _ => {
            let input = RequestDecline {
                reason: arguments.optional_string("reason"),
                version,
                quote,
                held: None,
            };
            decline_request_in_namespace(write, caller, request, input).await?
        }
    })
}

async fn decided(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    written: Written<DecidedRequest>,
) -> Result<CallToolResult, ToolError> {
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => {
            let (request, _) =
                read_person_request_by_id(state, caller, &first_id(&outcome)?.to_string()).await?;
            let request = present_person_request(state, caller, request).await?;
            let RequestRead::Full(request) = request else {
                return Ok(CallToolResult::structured(value(WriteResult::done(
                    request,
                ))?));
            };
            DecidedRequest {
                request,
                removed: Vec::new(),
                erasure_entry_id: None,
                yielded: None,
            }
        }
    };
    let say =
        lorebay_core::relay_copy_say(state, caller, operation, &result.request.details.id).await?;
    let mut body = value(WriteResult::done(result.request))?;
    if !result.removed.is_empty() {
        body["removed"] = json!(result.removed);
    }
    request_result(with_say(body, say.as_deref()), None)
}

enum ApproveExit {
    RuleRelay {
        request_id: uuid::Uuid,
        tool_name: String,
        detail: Message,
    },
    Tool(ToolError),
}

impl From<lorebay_core::PersonRequestError> for ApproveExit {
    fn from(error: lorebay_core::PersonRequestError) -> Self {
        match error {
            lorebay_core::PersonRequestError::RuleStepUpRelay {
                request_id,
                tool_name,
                detail,
            } => Self::RuleRelay {
                request_id,
                tool_name,
                detail,
            },
            other => Self::Tool(other.into()),
        }
    }
}

impl From<lorebay_http::IdempotencyError> for ApproveExit {
    fn from(error: lorebay_http::IdempotencyError) -> Self {
        Self::Tool(error.into())
    }
}

impl From<lorebay_core::SpaceError> for ApproveExit {
    fn from(error: lorebay_core::SpaceError) -> Self {
        Self::Tool(error.into())
    }
}

impl From<anyhow::Error> for ApproveExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Tool(error.into())
    }
}

pub(super) async fn approve(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let space = arguments.space_id()?;
    let proposal = arguments.id("proposal_id")?;
    let input = (
        arguments.string("hash")?,
        arguments.optional_string("quote"),
    );
    let call = arguments.write_call(
        caller,
        WriteOperation::ApprovePersonRequest,
        CallTarget::Space(&space),
    );
    let written = match write_once(state, call, async |write| {
        let lorebay_core::ApprovePersonRequestOutcome::Done {
            request, removed, ..
        } = lorebay_core::approve_person_request(write, caller, &space, &proposal, input)
            .await
            .map_err(ApproveExit::from)?
        else {
            return Err(ApproveExit::Tool(ToolError::internal()));
        };
        let result = lorebay_core::PersonRequestWrite {
            request: *request,
            removed,
        };
        Ok::<_, ApproveExit>((
            result,
            recorded(record_id(&proposal).map_err(ApproveExit::Tool)?),
        ))
    })
    .await
    {
        Ok(written) => written,
        Err(ApproveExit::RuleRelay {
            request_id,
            tool_name,
            detail,
        }) => {
            lorebay_core::record_step_up_opener(state, caller, request_id, Some(&tool_name), None)
                .await?;
            return Err(lorebay_core::PersonRequestError::RelayNotAllowed(detail).into());
        }
        Err(ApproveExit::Tool(error)) => return Err(error),
    };
    finish_proposal(
        state,
        caller,
        (WriteOperation::ApprovePersonRequest, &proposal),
        written,
    )
    .await
}

pub(super) async fn take_back(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let space = arguments.space_id()?;
    let entry = arguments.id("entry_id")?;
    let version = arguments.optional_i64("version");
    let mark = arguments.optional_string("mark");
    let is_mark = mark.is_some() && version.is_none();
    let mark_id = mark
        .as_deref()
        .and_then(|raw| uuid::Uuid::parse_str(raw).ok());
    let input = lorebay_core::NotMeKnowledgeInput {
        version,
        mark,
        confirm: arguments.optional_bool("confirm")?.unwrap_or(false),
        quote: arguments.optional_string("quote"),
        preview: None,
    };
    let call = arguments.write_call(
        caller,
        WriteOperation::NotMeKnowledge,
        CallTarget::Space(&space),
    );
    let written = write_once(state, call, async |write| {
        let target = lorebay_core::KnowledgeTarget::from_reference(entry)?;
        let result = lorebay_core::not_me_knowledge(write, caller, &space, target, input).await?;
        let mut outcome = recorded(record_id(&result.entry.id)?);
        let second_id = match &result.request {
            Some(RequestRead::Full(request)) => record_id(&request.details.id)?,
            Some(RequestRead::Waiting { .. }) => return Err(ToolError::internal()),
            None => mark_id.ok_or_else(ToolError::internal)?,
        };
        outcome.result_ids.push(second_id);
        Ok::<_, ToolError>((result, outcome))
    })
    .await?;
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) if is_mark => {
            lorebay_core::read_knowledge_mark_taken_back(
                state,
                caller,
                &outcome.result_ids[0].to_string(),
                &outcome.result_ids[1].to_string(),
            )
            .await?
        }
        Written::Repeated(outcome) => {
            lorebay_core::read_knowledge_taken_back(
                state,
                caller,
                &outcome.result_ids[0].to_string(),
                &outcome.result_ids[1].to_string(),
            )
            .await?
        }
    };
    request_result(WriteResult::done(result), None)
}

fn parse_mark_items(
    arguments: &Arguments,
) -> Result<Vec<lorebay_core::KnowledgeMarkTarget>, ToolError> {
    let entry = arguments.id("entry_id")?;
    let version = arguments
        .optional_i64("version")
        .ok_or_else(ToolError::internal)?;
    let mut items = vec![lorebay_core::KnowledgeMarkTarget::new(
        lorebay_core::KnowledgeTarget::from_reference(entry)?,
        version,
    )];
    if let Some(Value::Array(extras)) = arguments.value("entries") {
        for extra in extras {
            let extra_id = extra["entry"]
                .as_str()
                .ok_or_else(ToolError::internal)?
                .to_owned();
            let extra_id = id_only(extra_id);
            if extra_id.is_empty() {
                return Err(ToolError::validation_field(
                    "entries",
                    "invalid",
                    "Pass each entry's canonical ID from read or list.",
                ));
            }
            let extra_version = extra["version"].as_i64().ok_or_else(ToolError::internal)?;
            items.push(lorebay_core::KnowledgeMarkTarget::new(
                lorebay_core::KnowledgeTarget::from_reference(extra_id)?,
                extra_version,
            ));
        }
    }
    Ok(items)
}

pub(super) async fn mark_up_to_date(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    if matches!(arguments.value("entries"), Some(Value::Array(extras)) if !extras.is_empty()) {
        lorebay_http::mark_write_bulk();
    }
    let space = arguments.space_id()?;
    let items = parse_mark_items(arguments)?;
    let quote = arguments.optional_string("quote");
    let call = arguments.write_call(
        caller,
        WriteOperation::UpToDateKnowledge,
        CallTarget::Space(&space),
    );
    let written = write_once(state, call, async |write| {
        let result =
            lorebay_core::mark_knowledge_up_to_date(write, caller, &space, items, quote).await?;
        let outcome = recorded(result.run_id);
        Ok::<_, ToolError>((result, outcome))
    })
    .await?;
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => {
            lorebay_core::read_knowledge_mark_run(state, caller, &space, outcome.result_ids[0])
                .await?
        }
    };
    let outcome = match result.outcome {
        lorebay_core::KnowledgeMarkOutcome::Done => "done",
        lorebay_core::KnowledgeMarkOutcome::PartlyDone => "partly_done",
    };
    let body = json!({
        "outcome": outcome,
        "entries": result.entries,
        "refused": result.refused,
    });
    request_result(body, None)
}

fn revision_input(
    arguments: &Arguments,
    proposal_id: &str,
) -> Result<PersonRequestRevision, ToolError> {
    let path = arguments.optional_string("path");
    let name = arguments.display_name_change();
    let summary = arguments.optional_string("summary");
    let content = arguments.optional_string("content");
    let rule = arguments.optional_bool("rule")?;
    let rationale = arguments.optional_string("rationale");
    let changes = if path.is_none()
        && name == lorebay_core::DisplayNameChange::Keep
        && summary.is_none()
        && content.is_none()
        && rule.is_none()
    {
        None
    } else {
        Some(KnowledgeChanges::new(path, name, summary, content, rule)?)
    };
    let fields = arguments.goal_revision_fields()?;
    Ok(PersonRequestRevision {
        goal: (proposal_id.is_empty() || !fields.is_empty()).then_some(fields),
        proposal_id: proposal_id.to_owned(),
        changes,
        rationale,
    })
}
