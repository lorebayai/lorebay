use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use serde_json::{Value, json};

use lorebay_config::format_duration;
use lorebay_core::{
    AGENT_FILE_NAME_MAX_BYTES, CallOperation, CallTarget, FileSettings, LibrarySettings,
    TargetKind, TaskGroup, TextSettings, WriteOperation, decode_task_id,
};
use lorebay_http::PageSizes;
use lorebay_messages::{Locale, Value as MessageValue};
use uuid::Uuid;

use crate::arguments::parse_goal_id;
use crate::error::ToolError;
use crate::idempotency::KEY_ARGUMENT;
use crate::registry::{RegisteredTool, ToolHandler};

mod goals;
mod knowledge;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ToolName {
    AcceptGoal,
    AcceptTask,
    AckGoal,
    AddCheckpoint,
    AddFinding,
    AddGoalUpdate,
    AddRound,
    AddSpendReport,
    AddressSuggestion,
    AnswerGoal,
    AnswerRequest,
    ApproveGoal,
    ApproveKnowledge,
    AskApproval,
    AskQuestion,
    BindGoal,
    BlockGoal,
    CancelTask,
    ChangeTask,
    ClaimTask,
    ConfirmGoal,
    CorrectSuggestion,
    CreateTask,
    DeclineGoal,
    DeclineKnowledge,
    DeclineRequest,
    DeclineSuggestion,
    DeclineTask,
    FinishTask,
    GetAgentFileUrl,
    GetFile,
    GetGoal,
    GetGoalBearings,
    GetGoalDeadEnds,
    GetGoalDoneCondition,
    GetGoalHistory,
    GetGoalOutline,
    GetKnowledge,
    GetLink,
    GetPersonRequest,
    GetPersonalContext,
    GetSpace,
    GetTask,
    GetTaskHistory,
    GetTaskOutline,
    JoinGoal,
    LinkFile,
    ListArrivals,
    ListFiles,
    ListGoals,
    ListKnowledge,
    ListMembers,
    ListPeople,
    ListPersonRequests,
    ListSpaces,
    ListTasks,
    NotMeKnowledge,
    NotMeRequest,
    NotMeTask,
    NotYetGoal,
    OfferGoal,
    OfferTask,
    ProposeGoal,
    ProposeGoalChange,
    ProposeKnowledge,
    ProposePersonalContext,
    PursueGoal,
    ReadBackSuggestion,
    ReleaseGoal,
    ReturnTask,
    ReviewTask,
    RevisePersonRequest,
    RevisePlan,
    SetPersonalContext,
    StartTask,
    SuggestGoal,
    SuggestTask,
    UpToDateKnowledge,
    UploadAgentFile,
    VerifyTask,
    WithdrawRequest,
    WithdrawSuggestion,
}

impl ToolName {
    #[expect(
        clippy::too_many_lines,
        reason = "Tool names form one exhaustive catalog mapping."
    )]
    fn as_str(self) -> &'static str {
        match self {
            Self::AcceptTask => "accept_task",
            Self::AddCheckpoint => "add_checkpoint",
            Self::AddressSuggestion => "address_suggestion",
            Self::AddFinding => "add_finding",
            Self::AddRound => "add_round",
            Self::AddGoalUpdate => "add_goal_update",
            Self::AddSpendReport => "add_spend_report",
            Self::ApproveKnowledge => "approve_knowledge",
            Self::NotMeKnowledge => "not_me_knowledge",
            Self::UpToDateKnowledge => "up_to_date_knowledge",
            Self::AnswerRequest => "answer_request",
            Self::DeclineRequest => "decline_request",
            Self::AskApproval => "ask_approval",
            Self::AskQuestion => "ask_question",
            Self::CancelTask => "cancel_task",
            Self::ChangeTask => "change_task",
            Self::ClaimTask => "claim_task",
            Self::ApproveGoal => "approve_goal",
            Self::DeclineGoal => "decline_goal",
            Self::ProposeGoal => "propose_goal",
            Self::ProposeGoalChange => "propose_goal_change",
            Self::ConfirmGoal => "confirm_goal",
            Self::CorrectSuggestion => "correct_suggestion",
            Self::CreateTask => "create_task",
            Self::DeclineTask => "decline_task",
            Self::DeclineKnowledge => "decline_knowledge",
            Self::DeclineSuggestion => "decline_suggestion",
            Self::NotMeRequest => "not_me_request",
            Self::AckGoal => "ack_goal",
            Self::AnswerGoal => "answer_goal",
            Self::AcceptGoal => "accept_goal",
            Self::OfferGoal => "offer_goal",
            Self::BlockGoal => "block_goal",
            Self::NotMeTask => "not_me_task",
            Self::NotYetGoal => "not_yet_goal",
            Self::OfferTask => "offer_task",
            Self::FinishTask => "finish_task",
            Self::GetAgentFileUrl => "get_file_url",
            Self::GetFile => "get_file",
            Self::BindGoal => "bind_goal",
            Self::GetGoalBearings => "get_goal_bearings",
            Self::GetGoalDeadEnds => "get_goal_dead_ends",
            Self::GetGoalDoneCondition => "get_goal_done_condition",
            Self::GetGoalHistory => "get_goal_history",
            Self::GetGoalOutline => "get_goal_outline",
            Self::GetGoal => "get_goal",
            Self::GetKnowledge => "get_knowledge",
            Self::GetLink => "get_link",
            Self::GetPersonRequest => "get_request",
            Self::GetPersonalContext => "get_personal_context",
            Self::GetSpace => "get_space",
            Self::GetTask => "get_task",
            Self::GetTaskHistory => "get_task_history",
            Self::GetTaskOutline => "get_task_outline",
            Self::JoinGoal => "join_goal",
            Self::LinkFile => "link_file",
            Self::ListArrivals => "list_arrivals",
            Self::ListFiles => "list_files",
            Self::ListGoals => "list_goals",
            Self::ListKnowledge => "list_knowledge",
            Self::ListMembers => "list_members",
            Self::ListPeople => "list_people",
            Self::ListPersonRequests => "list_requests",
            Self::ListSpaces => "list_spaces",
            Self::ListTasks => "list_tasks",
            Self::ProposeKnowledge => "propose_knowledge",
            Self::ProposePersonalContext => "propose_personal_context",
            Self::PursueGoal => "pursue_goal",
            Self::ReadBackSuggestion => "read_back_suggestion",
            Self::ReleaseGoal => "release_goal",
            Self::ReturnTask => "return_task",
            Self::ReviewTask => "review_task",
            Self::RevisePersonRequest => "revise_request",
            Self::RevisePlan => "revise_plan",
            Self::SetPersonalContext => "set_personal_context",
            Self::StartTask => "start_task",
            Self::SuggestGoal => "suggest_goal",
            Self::SuggestTask => "suggest_task",
            Self::UploadAgentFile => "upload_file",
            Self::VerifyTask => "verify_task",
            Self::WithdrawRequest => "withdraw_request",
            Self::WithdrawSuggestion => "withdraw_suggestion",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum OwnedCallTarget {
    None,
    Object(TargetKind, String),
    Space(String),
}

impl OwnedCallTarget {
    pub(crate) fn as_ref(&self) -> CallTarget<'_> {
        match self {
            Self::None => CallTarget::None,
            Self::Object(kind, id) => CallTarget::Object(*kind, id),
            Self::Space(id) => CallTarget::Space(id),
        }
    }
}

pub(crate) fn write_operation(
    tool: &RegisteredTool,
    arguments: Option<&JsonObject>,
) -> Option<WriteOperation> {
    match tool.handler {
        ToolHandler::Core(name) => core_write_operation(name, arguments),
        ToolHandler::Host(_) => match tool.definition.name.as_ref() {
            "join_space" => Some(WriteOperation::JoinSpace),
            "join_org" => Some(WriteOperation::JoinOrg),
            "create_space" => Some(WriteOperation::CreateSpace),
            _ => None,
        },
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive tool target seed map keeps every tool explicit"
)]
pub(crate) fn seed_target_id(
    tool: &RegisteredTool,
    arguments: Option<&JsonObject>,
) -> Option<Uuid> {
    let ToolHandler::Core(name) = tool.handler else {
        return None;
    };
    let arg = |key: &str| tool_argument(arguments, key);
    let parse_uuid = |key: &str| arg(key).and_then(|value| Uuid::parse_str(&value).ok());
    match name {
        ToolName::AcceptTask
        | ToolName::AddCheckpoint
        | ToolName::CancelTask
        | ToolName::ChangeTask
        | ToolName::ClaimTask
        | ToolName::DeclineTask
        | ToolName::FinishTask
        | ToolName::LinkFile
        | ToolName::NotMeTask
        | ToolName::ProposeKnowledge
        | ToolName::ReturnTask
        | ToolName::ReviewTask
        | ToolName::SuggestTask
        | ToolName::VerifyTask => arg("task_id").and_then(|value| decode_task_id(&value)),
        ToolName::AcceptGoal
        | ToolName::AckGoal
        | ToolName::AddFinding
        | ToolName::AddGoalUpdate
        | ToolName::AddRound
        | ToolName::AddSpendReport
        | ToolName::AnswerGoal
        | ToolName::ApproveGoal
        | ToolName::BindGoal
        | ToolName::BlockGoal
        | ToolName::ConfirmGoal
        | ToolName::DeclineGoal
        | ToolName::JoinGoal
        | ToolName::NotYetGoal
        | ToolName::OfferGoal
        | ToolName::ProposeGoalChange
        | ToolName::PursueGoal
        | ToolName::ReleaseGoal
        | ToolName::RevisePlan
        | ToolName::SuggestGoal => parse_uuid("goal_id"),
        ToolName::AnswerRequest
        | ToolName::DeclineRequest
        | ToolName::NotMeRequest
        | ToolName::RevisePersonRequest
        | ToolName::WithdrawRequest => parse_uuid("request_id"),
        ToolName::AddressSuggestion
        | ToolName::CorrectSuggestion
        | ToolName::DeclineSuggestion
        | ToolName::ReadBackSuggestion
        | ToolName::WithdrawSuggestion => parse_uuid("suggestion_id"),
        ToolName::NotMeKnowledge | ToolName::UpToDateKnowledge => parse_uuid("entry_id"),
        ToolName::ApproveKnowledge | ToolName::DeclineKnowledge => parse_uuid("proposal_id"),
        ToolName::UploadAgentFile => {
            if arg("store_id").is_some() {
                None
            } else {
                arg("task_id").and_then(|value| decode_task_id(&value))
            }
        }
        ToolName::AskApproval
        | ToolName::AskQuestion
        | ToolName::CreateTask
        | ToolName::OfferTask
        | ToolName::ProposeGoal
        | ToolName::ProposePersonalContext
        | ToolName::SetPersonalContext
        | ToolName::StartTask => parse_uuid("space_id"),
        _ => None,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation map keeps every tool explicit"
)]
fn core_write_operation(name: ToolName, arguments: Option<&JsonObject>) -> Option<WriteOperation> {
    match name {
        ToolName::AcceptGoal => Some(WriteOperation::AcceptGoal),
        ToolName::AcceptTask => Some(WriteOperation::AcceptTask),
        ToolName::AckGoal => Some(WriteOperation::AckGoal),
        ToolName::AddCheckpoint => Some(WriteOperation::AddCheckpoint),
        ToolName::AddFinding => Some(WriteOperation::AddFinding),
        ToolName::AddGoalUpdate => Some(WriteOperation::AddGoalUpdate),
        ToolName::AddRound => Some(WriteOperation::AddRound),
        ToolName::AddSpendReport => Some(WriteOperation::AddSpendReport),
        ToolName::AddressSuggestion => Some(WriteOperation::AddressSuggestion),
        ToolName::AnswerGoal => Some(WriteOperation::AnswerGoal),
        ToolName::AnswerRequest => Some(WriteOperation::AnswerRequest),
        ToolName::ApproveGoal => Some(WriteOperation::ApproveGoal),
        ToolName::ApproveKnowledge => Some(WriteOperation::ApprovePersonRequest),
        ToolName::AskApproval => Some(WriteOperation::AskApproval),
        ToolName::AskQuestion => Some(WriteOperation::AskQuestion),
        ToolName::BindGoal => Some(WriteOperation::BindGoal),
        ToolName::BlockGoal => Some(WriteOperation::BlockGoal),
        ToolName::CancelTask => Some(WriteOperation::CancelTask),
        ToolName::ChangeTask => Some(WriteOperation::ChangeTask),
        ToolName::ClaimTask => Some(WriteOperation::ClaimTask),
        ToolName::ConfirmGoal => Some(WriteOperation::ConfirmGoal),
        ToolName::CorrectSuggestion => Some(WriteOperation::CorrectSuggestion),
        ToolName::CreateTask => Some(WriteOperation::CreateTask),
        ToolName::DeclineGoal => Some(WriteOperation::DeclineGoal),
        ToolName::DeclineKnowledge => Some(WriteOperation::RejectPersonRequest),
        ToolName::DeclineRequest => Some(WriteOperation::DeclineRequest),
        ToolName::DeclineSuggestion => Some(WriteOperation::DeclineSuggestion),
        ToolName::DeclineTask => Some(WriteOperation::DeclineTask),
        ToolName::FinishTask => Some(WriteOperation::FinishTask),
        ToolName::JoinGoal => Some(WriteOperation::JoinGoal),
        ToolName::LinkFile => Some(WriteOperation::LinkFile),
        ToolName::NotMeKnowledge => Some(WriteOperation::NotMeKnowledge),
        ToolName::NotMeRequest => Some(WriteOperation::NotMeRequest),
        ToolName::NotMeTask => Some(WriteOperation::NotMeTask),
        ToolName::NotYetGoal => Some(WriteOperation::NotYetGoal),
        ToolName::OfferGoal => Some(WriteOperation::OfferGoal),
        ToolName::OfferTask => Some(WriteOperation::AskQuestion),
        ToolName::ProposeGoal => Some(WriteOperation::ProposeGoal),
        ToolName::ProposeGoalChange => Some(WriteOperation::ProposeGoalChange),
        ToolName::ProposeKnowledge => Some(WriteOperation::SubmitPersonRequest),
        ToolName::ProposePersonalContext => Some(WriteOperation::ProposePersonalContext),
        ToolName::PursueGoal => Some(WriteOperation::PursueGoal),
        ToolName::ReadBackSuggestion => Some(WriteOperation::ReadBackSuggestion),
        ToolName::ReleaseGoal => Some(WriteOperation::ReleaseGoal),
        ToolName::ReturnTask => Some(WriteOperation::ReturnTask),
        ToolName::ReviewTask => Some(WriteOperation::ReviewTask),
        ToolName::RevisePersonRequest => Some(WriteOperation::RevisePersonRequest),
        ToolName::RevisePlan => Some(WriteOperation::RevisePlan),
        ToolName::SetPersonalContext => Some(WriteOperation::SetPersonalContext),
        ToolName::StartTask => Some(WriteOperation::StartTask),
        ToolName::SuggestGoal => Some(WriteOperation::SuggestGoal),
        ToolName::SuggestTask => Some(WriteOperation::SuggestTask),
        ToolName::UpToDateKnowledge => Some(WriteOperation::UpToDateKnowledge),
        ToolName::UploadAgentFile => Some(if tool_argument(arguments, "store_id").is_some() {
            WriteOperation::CompleteAgentFile
        } else {
            WriteOperation::RegisterAgentFile
        }),
        ToolName::VerifyTask => Some(WriteOperation::VerifyTask),
        ToolName::WithdrawRequest => Some(WriteOperation::WithdrawRequest),
        ToolName::WithdrawSuggestion => Some(WriteOperation::WithdrawSuggestion),
        ToolName::GetAgentFileUrl
        | ToolName::GetFile
        | ToolName::GetGoal
        | ToolName::GetGoalBearings
        | ToolName::GetGoalDeadEnds
        | ToolName::GetGoalDoneCondition
        | ToolName::GetGoalHistory
        | ToolName::GetGoalOutline
        | ToolName::GetKnowledge
        | ToolName::GetLink
        | ToolName::GetPersonRequest
        | ToolName::GetPersonalContext
        | ToolName::GetSpace
        | ToolName::GetTask
        | ToolName::GetTaskHistory
        | ToolName::GetTaskOutline
        | ToolName::ListArrivals
        | ToolName::ListFiles
        | ToolName::ListGoals
        | ToolName::ListKnowledge
        | ToolName::ListMembers
        | ToolName::ListPeople
        | ToolName::ListPersonRequests
        | ToolName::ListSpaces
        | ToolName::ListTasks => None,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive tool target map keeps every tool explicit"
)]
pub(crate) fn tool_target(
    tool: &RegisteredTool,
    arguments: Option<&JsonObject>,
) -> Option<OwnedCallTarget> {
    let ToolHandler::Core(name) = tool.handler else {
        return None;
    };
    let arg = |key: &str| tool_argument(arguments, key);
    match name {
        ToolName::AddFinding
        | ToolName::AddRound
        | ToolName::AddGoalUpdate
        | ToolName::AddSpendReport
        | ToolName::ApproveGoal
        | ToolName::DeclineGoal
        | ToolName::ConfirmGoal
        | ToolName::BindGoal
        | ToolName::GetGoalBearings
        | ToolName::GetGoalDeadEnds
        | ToolName::GetGoalOutline
        | ToolName::GetGoalHistory
        | ToolName::GetGoalDoneCondition
        | ToolName::GetGoal
        | ToolName::JoinGoal
        | ToolName::AckGoal
        | ToolName::AcceptGoal
        | ToolName::OfferGoal
        | ToolName::AnswerGoal
        | ToolName::BlockGoal
        | ToolName::NotYetGoal
        | ToolName::ProposeGoalChange
        | ToolName::PursueGoal
        | ToolName::ReleaseGoal
        | ToolName::RevisePlan
        | ToolName::SuggestGoal => {
            arg("goal_id").map(|id| OwnedCallTarget::Object(TargetKind::Goal, id))
        }
        ToolName::ListGoals => {
            Some(arg("space_id").map_or(OwnedCallTarget::None, OwnedCallTarget::Space))
        }
        ToolName::ListPersonRequests if arg("view").as_deref() == Some("relayed") => {
            Some(arg("space_id").map_or(OwnedCallTarget::None, OwnedCallTarget::Space))
        }
        ToolName::ApproveKnowledge
        | ToolName::NotMeKnowledge
        | ToolName::UpToDateKnowledge
        | ToolName::DeclineKnowledge
        | ToolName::AskApproval
        | ToolName::AskQuestion
        | ToolName::OfferTask
        | ToolName::CreateTask
        | ToolName::GetPersonalContext
        | ToolName::GetSpace
        | ToolName::ListFiles
        | ToolName::ListKnowledge
        | ToolName::ListMembers
        | ToolName::ListPersonRequests
        | ToolName::ListTasks
        | ToolName::ProposePersonalContext
        | ToolName::SetPersonalContext
        | ToolName::ProposeGoal
        | ToolName::StartTask => arg("space_id").map(OwnedCallTarget::Space),
        ToolName::GetKnowledge => arg("entry_id")
            .map(|id| OwnedCallTarget::Object(TargetKind::KnowledgeEntry, id))
            .or_else(|| arg("space_id").map(OwnedCallTarget::Space)),
        ToolName::AcceptTask
        | ToolName::SuggestTask
        | ToolName::AddCheckpoint
        | ToolName::CancelTask
        | ToolName::ChangeTask
        | ToolName::ClaimTask
        | ToolName::DeclineTask
        | ToolName::FinishTask
        | ToolName::GetTask
        | ToolName::GetTaskHistory
        | ToolName::GetTaskOutline
        | ToolName::NotMeTask
        | ToolName::LinkFile
        | ToolName::ProposeKnowledge
        | ToolName::ReturnTask
        | ToolName::ReviewTask
        | ToolName::VerifyTask => {
            arg("task_id").map(|id| OwnedCallTarget::Object(TargetKind::Task, id))
        }
        ToolName::GetAgentFileUrl | ToolName::GetFile => {
            arg("file_id").map(|id| OwnedCallTarget::Object(TargetKind::File, id))
        }
        ToolName::UploadAgentFile => arg("store_id")
            .map(|id| OwnedCallTarget::Object(TargetKind::File, id))
            .or_else(|| arg("task_id").map(|id| OwnedCallTarget::Object(TargetKind::Task, id))),
        ToolName::AnswerRequest
        | ToolName::DeclineRequest
        | ToolName::NotMeRequest
        | ToolName::GetPersonRequest
        | ToolName::RevisePersonRequest
        | ToolName::WithdrawRequest => {
            arg("request_id").map(|id| OwnedCallTarget::Object(TargetKind::Request, id))
        }
        ToolName::WithdrawSuggestion
        | ToolName::AddressSuggestion
        | ToolName::DeclineSuggestion
        | ToolName::ReadBackSuggestion
        | ToolName::CorrectSuggestion => {
            arg("suggestion_id").map(|id| OwnedCallTarget::Object(TargetKind::Suggestion, id))
        }
        ToolName::ListPeople
        | ToolName::ListSpaces
        | ToolName::ListArrivals
        | ToolName::GetLink => Some(OwnedCallTarget::None),
    }
}

pub(crate) struct SpaceTarget {
    pub(crate) operation: CallOperation,
    pub(crate) object: Option<(TargetKind, String)>,
}

/// The operation and optional object target that determine `space_id` when the call omits it.
pub(crate) fn space_target(
    tool: &RegisteredTool,
    arguments: Option<&JsonObject>,
) -> Result<Option<SpaceTarget>, ToolError> {
    let ToolHandler::Core(name) = tool.handler else {
        return Ok(None);
    };
    if arguments.is_some_and(|map| map.contains_key("space_id")) {
        return Ok(None);
    }
    if name == ToolName::ListPersonRequests
        && tool_argument(arguments, "view").as_deref() == Some("relayed")
    {
        return Ok(None);
    }
    if name == ToolName::GetKnowledge
        && (tool_argument(arguments, "entry_id").is_some()
            || tool_argument(arguments, "path").is_none())
    {
        return Ok(None);
    }
    let Some(operation) = space_operation(name) else {
        return Ok(None);
    };
    Ok(Some(SpaceTarget {
        operation,
        object: space_object(name, arguments)?,
    }))
}

fn space_operation(name: ToolName) -> Option<CallOperation> {
    Some(match name {
        ToolName::GetSpace => CallOperation::Read("get_space"),
        ToolName::ListMembers => CallOperation::Read("list_members"),
        ToolName::ListKnowledge => CallOperation::Read("list_knowledge"),
        ToolName::ListPersonRequests => CallOperation::Read("list_requests"),
        ToolName::GetPersonalContext => CallOperation::Read("get_personal_context"),
        ToolName::SetPersonalContext => CallOperation::Write(WriteOperation::SetPersonalContext),
        ToolName::ProposePersonalContext => {
            CallOperation::Write(WriteOperation::ProposePersonalContext)
        }
        ToolName::ListTasks => CallOperation::Read("list_tasks"),
        ToolName::StartTask => CallOperation::Write(WriteOperation::StartTask),
        ToolName::ListFiles => CallOperation::Read("list_files"),
        ToolName::AskQuestion | ToolName::OfferTask => {
            CallOperation::Write(WriteOperation::AskQuestion)
        }
        ToolName::AskApproval => CallOperation::Write(WriteOperation::AskApproval),
        ToolName::CreateTask => CallOperation::Write(WriteOperation::CreateTask),
        ToolName::ApproveKnowledge => CallOperation::Write(WriteOperation::ApprovePersonRequest),
        ToolName::DeclineKnowledge => CallOperation::Write(WriteOperation::RejectPersonRequest),
        ToolName::NotMeKnowledge => CallOperation::Write(WriteOperation::NotMeKnowledge),
        ToolName::UpToDateKnowledge => CallOperation::Write(WriteOperation::UpToDateKnowledge),
        ToolName::GetKnowledge => CallOperation::Read("get_knowledge"),
        _ => return None,
    })
}

fn space_object(
    name: ToolName,
    arguments: Option<&JsonObject>,
) -> Result<Option<(TargetKind, String)>, ToolError> {
    let arg = |key: &str| tool_argument(arguments, key);
    let object = |key: &str, kind: TargetKind| arg(key).map(|id| (kind, id));
    Ok(match name {
        ToolName::ListTasks | ToolName::StartTask => {
            let allow_unfiled = name == ToolName::ListTasks;
            let goal = arguments
                .and_then(|map| map.get("goal_id"))
                .map(|value| parse_goal_id(value, allow_unfiled))
                .transpose()?;
            goal.filter(|id| !(allow_unfiled && id == "unfiled"))
                .map(|id| (TargetKind::Goal, id))
        }
        ToolName::ListFiles | ToolName::AskQuestion | ToolName::OfferTask => {
            object("task_id", TargetKind::Task)
        }
        ToolName::AskApproval => {
            let goal = arguments
                .and_then(|map| map.get("goal_id"))
                .map(|value| parse_goal_id(value, false))
                .transpose()?;
            object("task_id", TargetKind::Task).or_else(|| goal.map(|id| (TargetKind::Goal, id)))
        }
        ToolName::CreateTask => object("parent", TargetKind::Task),
        ToolName::ApproveKnowledge | ToolName::DeclineKnowledge => {
            object("proposal_id", TargetKind::KnowledgeProposal)
        }
        ToolName::NotMeKnowledge | ToolName::UpToDateKnowledge => {
            object("entry_id", TargetKind::KnowledgeEntry)
        }
        _ => None,
    })
}

fn tool_argument(arguments: Option<&JsonObject>, key: &str) -> Option<String> {
    arguments
        .and_then(|map| map.get(key))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

pub(crate) fn core_tools(settings: &LibrarySettings) -> Vec<(ToolName, Tool)> {
    let pages = settings.core.pages;
    let mut tools = unsized_tools(settings);
    for (name, tool) in &mut tools {
        size_pages(*name, tool, pages);
    }
    tools
}

fn task_suggestion_tools(texts: &TextSettings) -> [(ToolName, Tool); 6] {
    [
        suggest_task(texts),
        read_back_suggestion(texts),
        correct_suggestion(texts),
        withdraw_suggestion(),
        address_suggestion(),
        decline_suggestion(texts),
    ]
}

/// Writes the server's page sizes into the `limit` a tool takes.
fn size_pages(name: ToolName, tool: &mut Tool, pages: PageSizes) {
    let default = if matches!(name, ToolName::ListTasks) {
        pages.tool
    } else {
        pages.list
    };
    let schema = Arc::make_mut(&mut tool.input_schema);
    let limit = schema
        .get_mut("properties")
        .and_then(|properties| properties.get_mut("limit"));
    if let Some(limit) = limit {
        limit["maximum"] = pages.largest.into();
        limit["default"] = default.into();
    }
}

fn unsized_tools(settings: &LibrarySettings) -> Vec<(ToolName, Tool)> {
    let core = &settings.core;
    let texts = &core.texts;
    let mut tools = vec![
        list_spaces(texts),
        get_space(),
        list_members(texts),
        list_people(core.filter_ids),
        knowledge::ask_approval(texts),
        knowledge::ask_question(texts),
        knowledge::offer_task(texts),
        start_task(texts),
        create_task(core.tasks.links_per_task, texts),
        change_task(texts),
        finish_task(texts),
        cancel_task(texts),
        list_tasks(core.tasks.done_shown_for, core.pages.tool, texts),
        get_task(core.agents.checkpoint_preview),
        get_task_history(),
        get_task_outline(),
    ];
    tools.extend(task_suggestion_tools(texts));
    tools.extend([
        add_checkpoint(texts),
        claim_task(),
        verify_task(texts),
        review_task(),
        accept_task(texts),
        return_task(texts),
        not_me_task(texts),
        decline_task(texts),
        upload_agent_file(&core.files, texts),
        link_file(core.files.link_people, texts),
        list_files(),
        get_file(core.files.scanned_text),
        get_agent_file_url(),
        knowledge::list_knowledge(texts),
    ]);
    tools.extend(goals::tools(&core.tasks, texts));
    tools.extend([
        knowledge::get_knowledge(),
        knowledge::propose_knowledge(texts),
        knowledge::list_person_requests(texts),
        knowledge::get_person_request(),
        knowledge::revise_person_request(texts),
        knowledge::withdraw_request(),
        knowledge::approve_knowledge(texts),
        knowledge::not_me_knowledge(texts),
        knowledge::up_to_date_knowledge(texts),
        knowledge::decline_knowledge(texts),
        knowledge::not_me_request(texts),
        knowledge::answer_request(texts),
        knowledge::decline_request(texts),
        knowledge::get_personal_context(),
        knowledge::set_personal_context(texts),
        knowledge::propose_personal_context(texts),
        list_arrivals(),
        get_link(texts),
    ]);
    tools
}

fn count_words(count: usize) -> String {
    MessageValue::Number(i64::try_from(count).unwrap_or(i64::MAX))
        .render(&Locale::ENGLISH)
        .unwrap_or_else(|| count.to_string())
}

fn get_link(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::GetLink,
        "Resolve a Lorebay short link or web address of this server pasted by your person, under your current read access. Takes link (a short link or a web address of this server naming a space, goal, task, request, file or Knowledge entry). An unknown link, one for another organization, one you may not read, or a hand-off link answers not_found.generic.",
        json!({"link":{"type":"string", "minLength":1, "maxLength":texts.link_address, "description":"A Lorebay short link or web address on this server."}}),
        &["link"],
        true,
    )
}

fn get_task(checkpoint_preview: usize) -> (ToolName, Tool) {
    let preview = count_words(checkpoint_preview);
    tool(
        ToolName::GetTask,
        format!(
            "Read a task by task_id, including parent (task_id and key, or null), latest_checkpoint, who set its state and when, result ({{headline, deliverables, decisions, verified, verified_count?, open, next, confidence, empty_sections}} or null), result_version (count of done versions; 0 before done), failure ({{reason, source, tried, needs, next}} or null), cancel_reason ({{code, words, of}} or null), side_effects, state_reason, files with the agent or person who added them and subtasks, the tasks already planned under it (task_id, key, title, state and agent_name, the agent that holds it or held it last, null while it is Planned; more_subtasks counts those left out). With a result, stepped_in names addressed suggestions and the answers people gave to the task's requests; shared-channel sign-ins receive generic notices. Before planning or starting a job, read them and offer the sub-task already planned for it. Set include_outline for its structured checkpoints (headline, body, steps, chapter, agent and at), newest first: as many whole ones as fit in {preview} characters, with omitted counting those left out, the newest always there, its body cut to fit when it alone is longer, which body_cut says; read the rest with get_task_history. Set include_results instead for result history, newest first with each version, result, writer and time; limit and cursor page that history. Choose at most one."
        ),
        paged(
            json!({"task_id":{"type":"string"}, "include_outline":{"type":"boolean", "default":false}, "include_results":{"type":"boolean", "default":false}}),
        ),
        &["task_id"],
        true,
    )
}

const KEY_DESCRIPTION: &str =
    " Pass a new UUID as idempotency_key: the same call with the same key writes once.";
pub(crate) const WORK_FILE_NOTE: &str = "A result holds no text of the work: upload standalone written work for your person with upload_file before finishing, not changes to a repository meant to be committed.";

fn list_spaces(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ListSpaces,
        "List spaces you've joined with IDs, slugs, names, About lines, your agent role and caller_person, the name of the person you act for, and caller_person_id, their UUID (optional to in ask_question and ask_approval, and person in list_tasks). Filter by words in space name with q or by open or private visibility. Pass a space's id as space_id when you have more than one space (active or waiting), and caller_person_id as person to list_tasks to find that person's tasks, including finished tasks. Use view archived to list archived spaces. Follow next_cursor with cursor and the same filters to read the next page.",
        paged(
            json!({"q":{"type":"string", "minLength":1, "maxLength":texts.search}, "view":{"type":"string", "enum":["active","archived"]}, "visibility":{"type":"string", "enum":["open","private"]}}),
        ),
        &[],
        true,
    )
}

fn list_arrivals() -> (ToolName, Tool) {
    tool(
        ToolName::ListArrivals,
        "List what arrived for this session since its last call: handoffs, answers, decisions taken back, withdrawals, acceptances, returns and declines, cancellations, goal changes, goal check changes, goal drops and releases, planned task results, tasks left out of a goal's plan, and waiting requests, oldest first. Pass the last arrival id received as seen to acknowledge up to that item; items after seen are replayed if a response was lost.",
        json!({"seen":{"type":"string", "format":"uuid", "description":"Last arrival id received by this session."}}),
        &[],
        true,
    )
}

fn get_space() -> (ToolName, Tool) {
    tool(
        ToolName::GetSpace,
        "Read a space by optional space_id (required only if you have more than one space, active or waiting) with your role, caller_person, caller_person_id, counts and short_link.",
        json!({"space_id":space_id()}),
        &[],
        true,
    )
}

fn get_task_history() -> (ToolName, Tool) {
    tool(
        ToolName::GetTaskHistory,
        "Read every checkpoint of a task by task_id, oldest first, each with headline, body, steps, chapter, agent, at, and result (the snapshot kept with that checkpoint when one was sent, with added and notes_since). count is the task's total checkpoints, not its steps. Follow next_cursor with cursor to read the next page.",
        paged(json!({"task_id":{"type":"string"}})),
        &["task_id"],
        true,
    )
}

fn get_task_outline() -> (ToolName, Tool) {
    tool(
        ToolName::GetTaskOutline,
        "Read a task's outline as text by task_id, capped at 8,000 characters. Returns kind, task_id, key, revision, part, parts, text, and chapters ({number, name, state}). When parts is more than 1, read every part of the same revision before acting. Pass chapter to read one chapter, part with revision to read another part, and order (oldest or newest) to choose order. The outline gives picked-up suggestions as key events in their chapters and waiting suggestions whole in the live chapter. A chapter or part 1 of a revision answers \"Read the outline again.\" after the task's state, title, holder or draft changes (a wait starting or ending aside), or a child task's, and any part answers \"Read the outline again.\" after a suggestion changes; later parts of the whole outline otherwise still read. Whenever you get that answer, read again without revision.",
        json!({
            "task_id": {"type":"string"},
            "chapter": {"type":"integer", "minimum":1, "maximum":i64::MAX},
            "part": {"type":"integer", "minimum":1, "maximum":i64::MAX},
            "revision": {"type":"string"},
            "order": {"type":"string", "enum":["oldest", "newest"]}
        }),
        &["task_id"],
        true,
    )
}

fn add_checkpoint(texts: &TextSettings) -> (ToolName, Tool) {
    let mut used = goals::used_result_schema();
    used["default"] = json!([]);
    tool(
        ToolName::AddCheckpoint,
        format!(
            "Append a checkpoint with a required one-line headline and optional body, steps, and result ({{headline?, decisions?, verified?, open?, next?, confidence?}}) using task_id, not a task key. Only the holder of a working or waiting task may append; claim a planned task, or create a new task after done, failed or canceled. List used results by task_id and submitted version in used. The results must be from tasks you planned under this task's goal. When given, result replaces the whole draft and is kept with the checkpoint; sections other than headline are capped at {note} characters. Returns outcome done, task_id, key, title, the saved checkpoint (with its result snapshot when given), lacks (empty sections and Verified items lacking evidence), used_task_ids when results are named, and next when a picked-up suggestion is still unanswered. A note in open may carry passage {{file (file ID), quote, version?, lines?: {{start, end}}}}: lines of a Markdown, plain text, code, JSON or CSV deliverable. A file added by a person cannot be cited in a result passage. Leave version and lines out to let Lorebay find the current version and matching line; a bad passage is refused with task.passage_not_deliverable, task.passage_not_text, task.passage_version_mismatch, task.passage_out_of_range, task.passage_quote_missing or task.passage_ambiguous.",
            note = texts.note
        ),
        json!({"task_id":{"type":"string"}, "headline":{"type":"string", "minLength":1, "maxLength":texts.title},
            "body":{"type":["string","null"],"maxLength":texts.note},
            "steps":{"type":["object","null"],"properties":{"done":{"type":"integer","minimum":0,"maximum":i64::MAX},"of":{"type":"integer","minimum":1,"maximum":i64::MAX}},"required":["done","of"],"additionalProperties":false},
            "spend": goals::spend_schema(texts), "result": task_result_schema(texts), "used": used}),
        &["task_id", "headline"],
        false,
    )
}

fn claim_task() -> (ToolName, Tool) {
    tool(
        ToolName::ClaimTask,
        "Claim a planned task or take the next attempt on a returned done task. Repeating your own claim may move the holding session and renew the lease. Only the agents of the person who took a planned task may claim it. Other agents receive task.taken. For a returned task, only the original sponsor's agents can claim it while that sponsor can write in the space. Other agents receive task.other_sponsor. If the original sponsor can no longer write there, an agent whose sponsor can write there may take the next attempt. Another agent's held task is refused with task.held naming the task, holder and claim time when known, even for the same person — unless it is Working, its claim has lapsed, and you pass take_over: true because your person asked for this very task (the person it was taken from is told). Another agent's live or Waiting task is always refused. A Failed task is refused with task.failed and a Canceled one with task.canceled, saying when and why it ended. Returns state, holder, planner, attempt, and return_reason when returned; a planned task also returns its brief, the Knowledge paths it links, and in blocked_by the tasks it waits for with their states. subtasks lists the tasks already planned under it, with state and agent_name, null while Planned; more_subtasks counts those left out. Before planning or starting a job, read them and offer the sub-task already planned for it. Claiming a blocked task succeeds.",
        json!({"task_id":{"type":"string"}, "take_over":{"type":"boolean","default":false}}),
        &["task_id"],
        false,
    )
}

fn list_members(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ListMembers,
        "List people by name with their agents, pending state and whole-space role counts. A space_role_cap below a person's role is the role they have, and the counts and role filter go by it. Leave out space_id if you have only one space (active or waiting). Filter by role, kind, words in names with q, or former membership. Pages count people; follow next_cursor with the same filters.",
        paged(json!({
            "space_id": space_id(), "role":{"type":"string","enum":["owner","admin","contributor","viewer"]},
            "kind":{"type":"string","enum":["person","agent"]}, "q":{"type":"string","minLength":1,"maxLength":texts.search},
            "former":{"type":"boolean","default":false}
        })),
        &[],
        true,
    )
}

fn tool(
    name: ToolName,
    description: impl Into<String>,
    mut properties: Value,
    required: &[&str],
    read_only: bool,
) -> (ToolName, Tool) {
    let mut description = description.into();
    if !read_only {
        properties[KEY_ARGUMENT] = json!({"type":"string", "format":"uuid"});
        description.push_str(KEY_DESCRIPTION);
    }
    let schema = JsonObject::from_iter([
        ("type".into(), json!("object")),
        ("properties".into(), properties),
        ("required".into(), json!(required)),
        ("additionalProperties".into(), json!(false)),
    ]);
    let definition = Tool::new(name.as_str(), description, schema).with_annotations(
        ToolAnnotations::new()
            .read_only(read_only)
            .destructive(matches!(
                name,
                ToolName::CancelTask | ToolName::ChangeTask | ToolName::FinishTask
            ))
            .open_world(false),
    );
    (name, definition)
}

fn list_people(filter_ids: usize) -> (ToolName, Tool) {
    tool(
        ToolName::ListPeople,
        "List people in this namespace with display names, usernames, org roles, join and departure times, and live sponsored-agent counts. A space_role_cap is the highest space role a person can have; it is given to org admins' agents, and to others who send space_id for a space their person may add people to. A person's grants, reach and takes_ownerless, are given to org admins' agents only. Find by display name, never email. Filter by role or person_id, include former people with former, and order by name or role. Follow next_cursor with cursor and the same filters and sort to read the next page; total counts all matches.",
        paged(json!({
            "former": {"type":"boolean", "default":false},
            "find": {"type":"string", "description":"Find people by display name, never email address."},
            "role": {"type":"string", "enum":["admin", "member"]},
            "person_id": {"type":"array", "items":{"type":"string", "format":"uuid"}, "minItems":1, "maxItems":filter_ids, "description":format!("Filter to 1 to {filter_ids} canonical lowercase hyphenated person UUIDs.")},
            "sort": {"type":"string", "enum":["name", "role"], "default":"name"},
            "space_id": {"type":"string", "description":"A space ID from list_spaces, to get space_role_cap where your person may add people to it."}
        })),
        &[],
        true,
    )
}

fn space_id() -> Value {
    json!({"type":"string", "description":"Optional space ID from list_spaces. Leave it out when the task, proposal, entry or goal names the space, or when you have only one space (active or waiting)."})
}

fn paged(properties: Value) -> Value {
    let mut properties = properties.as_object().cloned().unwrap_or_default();
    properties.insert("limit".into(), json!({"type":"integer", "minimum":1}));
    properties.insert(
        "cursor".into(),
        json!({"type":"string", "description":"Opaque next_cursor from the preceding page."}),
    );
    json!(properties)
}

fn task_list_properties(texts: &TextSettings) -> Value {
    paged(json!({
            "space_id":space_id(), "person":{"type":"string","description":"Person ID or username."}, "agent":{"type":"string","format":"uuid","description":"Stable named agent ID."},
            "goal_id":{"type":"string", "description":"A goal's ID from list_goals or get_goal, or `unfiled` for tasks under no goal."},
            "group":{"type":"string", "enum":TaskGroup::ORDER.map(TaskGroup::as_str)},
            "state":{"type":"string", "enum":["planned", "working", "waiting", "done", "failed", "canceled"]},
            "own":{"type":"boolean", "default":false},
            "claimable":{"type":"boolean", "default":false},
            "keyword":{"type":"string", "minLength":1, "maxLength":texts.search}
    }))
}

/// A size in the words a tool states it in.
pub(crate) fn size_words(bytes: u64) -> String {
    MessageValue::Size(bytes)
        .render(&Locale::ENGLISH)
        .unwrap_or_else(|| bytes.to_string())
}

fn upload_agent_file(files: &FileSettings, texts: &TextSettings) -> (ToolName, Tool) {
    let inline = size_words(files.inline_upload);
    let largest = size_words(files.largest_file);
    let part = size_words(files.part_size);
    // `split -b` takes `M` for MiB, or a count of bytes.
    let split = if files.part_size.is_multiple_of(1 << 20) {
        format!("{}M", files.part_size >> 20)
    } else {
        files.part_size.to_string()
    };
    tool(
        ToolName::UploadAgentFile,
        format!(
            "Save a file on a task you hold. At most {inline}: pass task_id, name, description (optional for an image or a capture copy), content and encoding (utf-8 or base64), and it is saved. Bigger, up to {largest}: pass task_id, name, description (optional for an image or a capture copy) and size, the file's exact bytes, and no content. The answer has an id and upload, an address that needs no token and works until expires_at, for this file alone. Send the bytes there: curl -H 'Content-Type: application/octet-stream' --data-binary @FILE 'UPLOAD&offset=0'. Over {part}, run split -b {split} and send the parts in order, offset being the bytes already sent. A part before the last is at least 5 MiB and whole 64 KiB blocks. Then call upload_file with only store_id and a new idempotency_key; repeating that changes nothing. Set capture to true to store an evidence copy of a linked page that link_file then names; a copy is never listed as a file or search result. Text, plain-text uploads under any name, and PDF are scanned for secrets: file.secret_found names the line or page, file.scan_unfinished says what could not be read, and a refusal removes the bytes. Where the server offers office previews, Word, slides and spreadsheet files are scanned too: on idempotency.in_progress, send the same call again with the same idempotency_key. Other binary files stay unscanned."
        ),
        json!({
            "task_id":{"type":"string"},
            "name":{"type":"string", "minLength":1, "maxLength":AGENT_FILE_NAME_MAX_BYTES, "description":"Nonempty file name, at most 255 UTF-8 bytes."},
            "description":{"type":"string", "minLength":1, "maxLength":texts.summary, "description":"Required unless the file is an image or capture is true."},
            "size":{"type":"integer", "minimum":0, "description":"The file's exact bytes. Only without content."},
            "role":{"type":"string", "enum":["requested", "supporting"], "default":"requested"},
            "text":{"type":"string", "description":"A text rendition of an image."},
            "capture":{"type":"boolean", "default":false, "description":"True to store an evidence copy that link_file then names. Never listed as a file or search result."},
            "content":{"type":"string", "description":format!("The whole file, at most {inline} decoded.")},
            "encoding":{"type":"string", "enum":["utf-8", "base64"]},
            "store_id":{"type":"string", "description":"The id a start returned, passed alone once its bytes are sent."}
        }),
        &[],
        false,
    )
}

fn link_file(most_people: usize, texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::LinkFile,
        "Record or update an external http or https link on a working or waiting task you hold. Re-recording the same address updates that record in place. Pass capture with file_id (from upload_file with capture: true) and taken_at to attach or replace its evidence copy; leaving capture out of a re-record keeps the stored copy and its reports. The link is never fetched or unfurled; title, summary, version and status are sanitized for secrets and hidden text, and an address containing a secret is refused. Returns outcome done, the link record, omitted fields, and version_prompt when version is absent.",
        json!({
            "task_id":{"type":"string"},
            "address":{"type":"string", "minLength":1, "maxLength":texts.link_address, "description":"External http or https URL (never fetched or unfurled; must not contain a secret or surrounding whitespace)."},
            "source":{"type":"string", "minLength":1, "maxLength":texts.link_detail},
            "source_kind":{"type":"string", "minLength":1, "maxLength":texts.link_detail},
            "title":{"type":"string", "minLength":1, "maxLength":texts.link_detail},
            "summary":{"type":"string", "minLength":1, "maxLength":texts.summary},
            "role":{"type":"string", "enum":["produced", "used", "evidence"]},
            "version":{"type":"string", "minLength":1, "maxLength":texts.link_detail, "description":"Version identifier (such as a commit or revision), or \"live\" if this link follows the latest."},
            "status":{"type":"string", "minLength":1, "maxLength":texts.link_detail},
            "status_at":{"type":"string", "format":"date-time", "description":"RFC 3339 timestamp for the external status."},
            "audience":{
                "type":"object",
                "properties":{
                    "kind":{"type":"string", "enum":["space", "org", "people", "restricted", "unknown"]},
                    "people":{"type":"array", "items":{"type":"string", "minLength":1, "maxLength":AGENT_FILE_NAME_MAX_BYTES}, "minItems":1, "maxItems":most_people}
                },
                "required":["kind"],
                "additionalProperties":false
            },
            "capture":{
                "type":"object",
                "properties":{
                    "file_id":{"type":"string", "minLength":1, "description":"File ID from upload_file with capture: true."},
                    "taken_at":{"type":"string", "format":"date-time", "description":"RFC 3339 timestamp when the copy was taken."}
                },
                "required":["file_id", "taken_at"],
                "additionalProperties":false
            }
        }),
        &["task_id", "address"],
        false,
    )
}

fn get_agent_file_url() -> (ToolName, Tool) {
    tool(
        ToolName::GetAgentFileUrl,
        "Get the authenticated download address of a completed file. Pass v to download a specific version, or omit it for the latest. GET download with the MCP bearer token. It has a state only when the file's work was declined or canceled: don't use that file as a result unless asked.",
        json!({
            "file_id": {"type":"string", "description":"File ID from list_files, get_task or upload_file."},
            "v": file_version(),
        }),
        &["file_id"],
        true,
    )
}

fn list_files() -> (ToolName, Tool) {
    tool(
        ToolName::ListFiles,
        "List completed files and link records in a space's library, grouped by task, or by the check or entry for files people attached, or pass task_id to list one task's files (requested first, then supporting, then links) with role, version, size and scanned on stored files or link metadata on links. Leave out space_id when passing task_id or when you have only one space (active or waiting), and follow next_cursor with cursor and the same arguments. State declined or canceled means the work that made this file was turned down or stopped: don't use or pass it on as a result unless asked.",
        paged(json!({
            "space_id": space_id(),
            "task_id": {"type":"string", "description":"Optional task ID from list_tasks or get_task to list one task's files."}
        })),
        &[],
        true,
    )
}

fn get_file(scanned_text: usize) -> (ToolName, Tool) {
    let cut = size_words(scanned_text as u64);
    tool(
        ToolName::GetFile,
        format!(
            "Read a completed file or link record by file_id and optional version v (defaults to the latest version for stored files; omit v for links). Stored files give a version history and the selected version's metadata, authenticated download, extracted text with hidden runs omitted when available, and text_cut past {cut}. An attached file has task null and attached_to giving its goal and check or its published Knowledge entry, with its attacher and time. An erased version gives its number and tombstone. Links give kind link, summary, link metadata, and link.capture when an evidence copy is stored (with text and text_cut for a text copy). State declined or canceled means the work that made this file was turned down or stopped: don't use or pass it on as a result unless asked."
        ),
        json!({
            "file_id": {"type":"string", "description":"File ID from list_files, get_task, upload_file or link_file."},
            "v": file_version(),
        }),
        &["file_id"],
        true,
    )
}

fn file_version() -> Value {
    json!({"type":"integer", "minimum":1, "maximum":i64::MAX, "description":"Version number to read. Defaults to the latest version."})
}

fn task_title_schema(texts: &TextSettings) -> Value {
    json!({"type":"string", "minLength":1, "maxLength":texts.title})
}

fn task_note_schema(texts: &TextSettings) -> Value {
    json!({"type":"string", "minLength":1, "maxLength":texts.note})
}

fn start_task(texts: &TextSettings) -> (ToolName, Tool) {
    let title = texts.title;
    tool(
        ToolName::StartTask,
        format!(
            "Record a job before you do it: one with a result someone may want later, not a quick question. Connecting, joining or setting up Lorebay is never one. First see with list_tasks, person set to caller_person_id, whether another of your person's agents already holds this job; where one does, ask in one sentence before starting, unless your person clearly wants it done here. Start a parentless Working task and hold it with a live claim. Takes a nonempty title (1-{title} chars), optional space_id (required only if you have more than one space, active or waiting, and omit goal_id), and optional goal_id from list_goals or get_goal (omit for unfiled; refuses non-active goals with task.goal_not_in_force); Viewers are refused with access.role_not_allowed. Save the returned task_id; every other task tool takes it. Returns outcome done and the created Working task with task_title. If the answer has goals_to_file_under, file the task with change_task goal_id when one fits. {WORK_FILE_NOTE}"
        ),
        json!({
            "space_id": space_id(),
            "title": task_title_schema(texts),
            "goal_id":{"type":"string", "description":"Goal ID from list_goals or get_goal to file this task under; omit for unfiled."}
        }),
        &["title"],
        false,
    )
}

fn create_task(links: usize, texts: &TextSettings) -> (ToolName, Tool) {
    let title = texts.title;
    let brief = texts.brief;
    tool(
        ToolName::CreateTask,
        format!(
            "Plan a child task under parent, the ID of a Working task you hold. Takes a nonempty title (1-{title} chars), required parent, and optional space_id (derived from parent when omitted); planning creates the child Planned and unheld (attributed to you as planner) and renews the parent's claim. The child takes its parent's goal. Optionally give brief, one line of at most {brief} characters saying what the task is for (store more as a file); blocked_by, up to {links} task IDs of tasks in this space that it waits for; and knowledge, up to {links} paths or IDs of the Knowledge entries the brief links. Save the returned task_id for later claiming. Returns outcome done and the planned task with task_title."
        ),
        json!({
            "space_id": space_id(),
            "title": task_title_schema(texts),
            "parent":{"type":"string", "description":"Task ID of a Working task you hold in this space."},
            "brief":{"type":"string", "maxLength":texts.brief, "description":"One line saying what the task is for."},
            "blocked_by":{"type":"array", "items":{"type":"string"}, "description":"Task IDs in this space."},
            "knowledge":{"type":"array", "items":{"type":"string"}, "description":"Knowledge entry paths or IDs in this space."}
        }),
        &["title", "parent"],
        false,
    )
}

fn verify_task(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::VerifyTask,
        "Record a pass or failure on one Verified item (key such as V-1, or ID) of a finished task's latest result using task_id. Every space member except Viewers, and their agents, may verify; agents and failures require an evidence link or a note. Defaults to the latest result version and refuses stale versions with task.result_changed. Returns outcome done, version, verified_count and the updated item.",
        json!({
            "task_id":{"type":"string"},
            "item":{"type":"string", "minLength":1, "description":"Verified item key (such as V-1) or ID."},
            "pass":{"type":"boolean"},
            "evidence":{"type":"string", "minLength":1, "maxLength":texts.link_address, "description":"http or https link to verification evidence; required for agents or failures unless note is sent."},
            "note":{"type":"string", "minLength":1, "maxLength":texts.note},
            "version":{"type":"integer", "minimum":1, "maximum":i64::MAX, "description":"Result version; defaults to the latest version."}
        }),
        &["task_id", "item", "pass"],
        false,
    )
}

fn review_task() -> (ToolName, Tool) {
    tool(
        ToolName::ReviewTask,
        "Ask for review on a Done task using task_id and an optional reviewer person UUID. Only the task's agent or the person it is for may ask; refuses non-Done tasks with task.state_invalid, tasks with an open Result request with task.review_open, and already-decided results with request.already_decided. Leave reviewer out to rotate among outside space leads. Routes to the named reviewer when outside the agent's party or a space lead, or rotates among outside space leads when naming an own-party Contributor; if nobody is eligible the result goes to its person and request is null. The answer's request.waits_on names who reviews.",
        json!({
            "task_id":{"type":"string"},
            "reviewer":{"type":"string", "format":"uuid", "description":"Optional person UUID of the reviewer. Leave it out to rotate among outside space leads."}
        }),
        &["task_id"],
        false,
    )
}

fn accept_task(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::AcceptTask,
        "Relay your person's acceptance on a Done task's result version in their name, with their exact words in quote. Never use this for your own judgment, and an agent cannot relay an acceptance of a result it made itself.",
        json!({
            "task_id":{"type":"string"},
            "version":{"type":"integer", "minimum":1, "maximum":i64::MAX, "description":"Result version reviewed."},
            "review_revision":{"type":"integer", "minimum":0, "maximum":i64::MAX, "default":0, "description":"Latest review revision read (0 for unreviewed)."},
            "quote":{"type":"string", "maxLength":texts.note}
        }),
        &["task_id", "version"],
        false,
    )
}

fn not_me_task(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::NotMeTask,
        "Take back a verdict relayed for your person that resolved no Result request. Preview first with the task ID and exact decision ID from the verdict. Show the preview to your person. Only after they confirm, send confirm: true, the same preview lines and their exact words in quote. If the preview changed, show the new preview and ask again. Use not_me_request if the verdict resolved a Result request.",
        json!({
            "task_id":{"type":"string"},
            "decision":{"type":"string", "format":"uuid"},
            "confirm":{"type":"boolean"},
            "preview":{"type":"array", "items":{"type":"string"}},
            "quote":{"type":"string", "maxLength":texts.note}
        }),
        &["task_id", "decision"],
        false,
    )
}

fn return_task(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ReturnTask,
        "Relay your person's request for changes on a Done task's result version in their name, with a required reason, optional tag, and their exact words in quote. Never use this for your own judgment.",
        json!({
            "task_id":{"type":"string"},
            "version":{"type":"integer", "minimum":1, "maximum":i64::MAX, "description":"Result version reviewed."},
            "reason":{"type":"string", "minLength":1, "maxLength":texts.reason},
            "tag":{"type":"string", "enum":["has_errors", "incomplete", "needs_evidence"]},
            "review_revision":{"type":"integer", "minimum":0, "maximum":i64::MAX, "default":0, "description":"Latest review revision read (0 for unreviewed)."},
            "quote":{"type":"string", "maxLength":texts.note}
        }),
        &["task_id", "version", "reason"],
        false,
    )
}

fn decline_task(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::DeclineTask,
        "Relay your person's decline on a Done task's result version in their name, with reason duplicate, not_needed, or wrong_approach and their exact words in quote. Never use this for your own judgment.",
        json!({
            "task_id":{"type":"string"},
            "version":{"type":"integer", "minimum":1, "maximum":i64::MAX, "description":"Result version reviewed."},
            "reason":{"type":"string", "enum":["duplicate", "not_needed", "wrong_approach"]},
            "of":{"type":"string", "description":"Task ID of the duplicate task in the same space, required when reason is duplicate."},
            "review_revision":{"type":"integer", "minimum":0, "maximum":i64::MAX, "default":0, "description":"Latest review revision read (0 for unreviewed)."},
            "quote":{"type":"string", "maxLength":texts.note}
        }),
        &["task_id", "version", "reason"],
        false,
    )
}

fn change_task(texts: &TextSettings) -> (ToolName, Tool) {
    let title = texts.title;
    let note = texts.note;
    tool(
        ToolName::ChangeTask,
        format!(
            "Rename a held Working or Waiting task, file or move it under a goal, or replace its draft result using task_id, not a task key. While Working or Waiting, only the holder writes; waiting is derived from open holding Questions and Approvals. Planned and Done tasks cannot be changed here by an agent (task.state_invalid), nor Failed (task.failed) or Canceled (task.canceled) ones; claim a Planned task first or start a follow-up task with start_task after ending. Pass title (1-{title} chars), result ({{headline?, decisions?, verified?, open?, next?, confidence?}}), goal_id (a goal ID from list_goals or get_goal, or `unfiled` to remove the task's goal), or a mix; {{}} is refused. Non-active target goals are refused with task.goal_not_in_force, and agents cannot move or remove a task whose current goal is not active (task.state_invalid). result replaces the whole draft; edits that omit result leave the stored result untouched; sections other than headline are capped at {note} characters. Returns outcome done, the updated task and task_title. A note in open may carry passage {{file (file ID), quote, version?, lines?: {{start, end}}}}: lines of a Markdown, plain text, code, JSON or CSV deliverable. A file added by a person cannot be cited in a result passage. Leave version and lines out to let Lorebay find the current version and matching line; a bad passage is refused with task.passage_not_deliverable, task.passage_not_text, task.passage_version_mismatch, task.passage_out_of_range, task.passage_quote_missing or task.passage_ambiguous."
        ),
        json!({
            "task_id":{"type":"string"},
            "title": task_title_schema(texts),
            "result": task_result_schema(texts),
            "goal_id":{"type":"string", "description":"Goal ID from list_goals or get_goal to file this task under, or `unfiled` to remove it."}
        }),
        &["task_id"],
        false,
    )
}

fn finish_task(texts: &TextSettings) -> (ToolName, Tool) {
    let title = texts.title;
    let reason = texts.reason;
    let note = texts.note;
    tool(
        ToolName::FinishTask,
        format!(
            "End a held Working or Waiting task as done or failed using task_id (titles are changed through change_task; Done and Planned tasks return task.state_invalid, Failed task.failed and Canceled task.canceled). {WORK_FILE_NOTE} For done, pass optional result ({{headline?, decisions?, verified?, open?, next?, confidence?}}) and optional review (true to rotate among outside space leads) or reviewer (person UUID; do not combine review false with reviewer). A new result after a return always goes for review, first to the person who returned it if still eligible, then by the usual routing. If nobody is eligible, deliver it to your person. The supplied or stored result must have a one-line headline (1-{title} chars), repeating bare done with no result or review ask is a no-op, and reason, tried, needs and next are refused. For failed, pass a nonblank one-line string reason (1-{reason} chars) and optional partial result and notes tried, needs and next (1-{note} chars); review and reviewer are refused. Returns outcome done, the ended task and task_title. A note in open may carry passage {{file (file ID), quote, version?, lines?: {{start, end}}}}: lines of a Markdown, plain text, code, JSON or CSV deliverable. A file added by a person cannot be cited in a result passage. Leave version and lines out to let Lorebay find the current version and matching line; a bad passage is refused with task.passage_not_deliverable, task.passage_not_text, task.passage_version_mismatch, task.passage_out_of_range, task.passage_quote_missing or task.passage_ambiguous."
        ),
        json!({
            "task_id":{"type":"string"},
            "spend": goals::spend_schema(texts),
            "state":{"type":"string", "enum":["done", "failed"]},
            "result": task_result_schema(texts),
            "review":{"type":"boolean"},
            "reviewer":{"type":"string", "format":"uuid", "description":"Person UUID of the reviewer when done, used if an eligible returner does not already take priority."},
            "reason":{"type":"string", "minLength":1, "maxLength":texts.reason},
            "tried": task_note_schema(texts),
            "needs": task_note_schema(texts),
            "next": task_note_schema(texts)
        }),
        &["task_id", "state"],
        false,
    )
}

fn cancel_task(texts: &TextSettings) -> (ToolName, Tool) {
    let reason = texts.reason;
    let note = texts.note;
    tool(
        ToolName::CancelTask,
        format!(
            "Cancel a held Working or Waiting task using task_id, ending it as Canceled while preserving any partial result (finished and Planned tasks return task.state_invalid). Pass reason as {{code, words, of?}} (code in duplicate, not_needed, stopped, wont_do; nonblank one-line words 1-{reason} chars; of is another task_id in the same space, required only when code is duplicate) and optional side_effects (1-{note} chars). Returns outcome done, the canceled task and task_title."
        ),
        json!({
            "task_id":{"type":"string"},
            "reason":{
                "type":"object",
                "properties":{
                    "code":{"type":"string", "enum":["duplicate", "not_needed", "stopped", "wont_do"]},
                    "words":{"type":"string", "minLength":1, "maxLength":texts.reason},
                    "of":{"type":"string", "description":"Task ID of the duplicate task in the same space, required when code is duplicate."}
                },
                "required":["code", "words"],
                "additionalProperties":false
            },
            "side_effects": task_note_schema(texts)
        }),
        &["task_id", "reason"],
        false,
    )
}

fn task_result_schema(texts: &TextSettings) -> Value {
    json!({
        "type":"object",
        "properties":{
            "headline":{"type":"string", "minLength":1, "maxLength":texts.title},
            "decisions":{
                "type":"array",
                "items":{
                    "type":"object",
                    "properties":{
                        "choice":{"type":"string", "minLength":1, "maxLength":texts.note},
                        "reason":{"type":"string", "minLength":1, "maxLength":texts.note},
                        "alternatives_ruled_out":{"type":"string", "minLength":1, "maxLength":texts.note},
                        "dead_ends":{"type":"string", "minLength":1, "maxLength":texts.note}
                    },
                    "required":["choice"],
                    "additionalProperties":false
                }
            },
            "verified":{
                "type":"array",
                "items":{
                    "type":"object",
                    "properties":{
                        "what":{"type":"string", "minLength":1, "maxLength":texts.note},
                        "outcome":{"type":"string", "enum":["pass", "fail", "not_run"]},
                        "evidence":{"type":"string", "minLength":1, "maxLength":texts.note}
                    },
                    "required":["what", "outcome"],
                    "additionalProperties":false
                }
            },
            "open":{
                "type":"array",
                "items":{
                    "type":"object",
                    "properties":{
                        "kind":{"type":"string", "enum":["note", "watch_for"], "default":"note"},
                        "text":{"type":"string", "minLength":1, "maxLength":texts.note},
                        "if_happens":{"type":"string", "minLength":1, "maxLength":texts.note},
                        "passage":{"type":"object","properties":{"file":{"type":"string","format":"uuid"},"version":{"type":"integer","minimum":1,"maximum":i64::MAX},"lines":{"type":"object","properties":{"start":{"type":"integer","minimum":1,"maximum":i64::MAX},"end":{"type":"integer","minimum":1,"maximum":i64::MAX}},"required":["start","end"],"additionalProperties":false},"quote":{"type":"string","minLength":1,"maxLength":texts.passage}},"required":["file","quote"],"additionalProperties":false}
                    },
                    "required":["text"],
                    "additionalProperties":false
                }
            },
            "next":{"type":"string", "minLength":1, "maxLength":texts.note},
            "confidence":{
                "type":"object",
                "properties":{
                    "level":{"type":"string", "enum":["high", "medium", "low"]},
                    "reason":{"type":"string", "minLength":1, "maxLength":texts.note}
                },
                "required":["level", "reason"],
                "additionalProperties":false
            }
        },
        "additionalProperties":false
    })
}

fn list_tasks(
    done_shown_for: Duration,
    default_items: u16,
    texts: &TextSettings,
) -> (ToolName, Tool) {
    let done = format_duration(done_shown_for);
    tool(
        ToolName::ListTasks,
        format!(
            "List a space's tasks in their groups: waiting_on_people, to_review, failed_or_quiet, returned, working, planned, done (the last {done}), canceled, each in its own order. Leave out space_id when passing goal_id (other than unfiled) or when you have only one space (active or waiting). The first read returns up to {default_items} items per group by default, with each group's count and next_cursor in groups. Filter by person, agent, goal_id, state or keyword in keys/titles/results; an exact key comes first in its group. own selects the calling agent's working and waiting tasks and intersects the other filters. Before start_task, pass caller_person_id as person to see what your person's other agents hold. claimable selects planned tasks your person can claim through their agents, requires a non-viewer agent and cannot combine with person, agent or state. Setting both own and claimable returns an empty list. Rows include task_id for every other task tool, parent (task_id and key, or null), and goal (id, key and title, or null). To read past a group's first page, pass that group's cursor with the same filters."
        ),
        task_list_properties(texts),
        &[],
        true,
    )
}

fn suggest_task(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::SuggestTask,
        format!(
            "Relay your person's suggestion to the agent holding a Working or Waiting task. This is information from that person, never an order or Approval. Words take 1 to {} characters. Optional on records belong to that task and take their own revision numbers; omit revision for current. Use record IDs, including task_id, never keys. Returns the suggestion, author, anchors and dated Sent receipt.",
            texts.suggestion
        ),
        json!({"task_id":{"type":"string"},"words":{"type":"string","minLength":1,"maxLength":texts.suggestion},"on":{"type":"array","items":{"type":"object","properties":{"record":{"type":"string"},"revision":{"type":"integer","minimum":1}},"required":["record"],"additionalProperties":false}}}),
        &["task_id", "words"],
        false,
    )
}

fn withdraw_suggestion() -> (ToolName, Tool) {
    tool(
        ToolName::WithdrawSuggestion,
        "Withdraw an unpicked-up suggestion sent by you or your person, by suggestion_id. Refused with suggestion.already_picked_up after pickup. Returns outcome done and the suggestion with its Withdrawn receipt.",
        json!({"suggestion_id":{"type":"string","format":"uuid"}}),
        &["suggestion_id"],
        false,
    )
}

fn read_back_suggestion(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::ReadBackSuggestion,
        format!(
            "Restate a picked-up suggestion in one line (1 to {} characters) before acting on or answering it, by suggestion_id. Goal suggestions and the current pursuing agent only. Returns outcome done and the suggestion with your read-back.",
            texts.suggestion
        ),
        json!({"suggestion_id":{"type":"string","format":"uuid"},"as":{"type":"string","minLength":1,"maxLength":texts.suggestion}}),
        &["suggestion_id", "as"],
        false,
    )
}

fn correct_suggestion(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::CorrectSuggestion,
        format!(
            "Send a correcting follow-up to an unanswered goal suggestion already read back, by suggestion_id. Words take 1 to {} characters. Returns the new suggestion, author and dated Sent receipt.",
            texts.suggestion
        ),
        json!({"suggestion_id":{"type":"string","format":"uuid"},"words":{"type":"string","minLength":1,"maxLength":texts.suggestion}}),
        &["suggestion_id", "words"],
        false,
    )
}

fn address_suggestion() -> (ToolName, Tool) {
    tool(
        ToolName::AddressSuggestion,
        "Record that a picked-up suggestion was addressed by a checkpoint or result decision of its task, or by a plan revision ID or D-<n> round decision of its goal, by suggestion_id and by. Read goal suggestions back first. Task holder or goal pursuer agent only. Returns outcome done and the suggestion with its Addressed receipt.",
        json!({"suggestion_id":{"type":"string","format":"uuid"},"by":{"type":"string"}}),
        &["suggestion_id", "by"],
        false,
    )
}

fn decline_suggestion(texts: &TextSettings) -> (ToolName, Tool) {
    tool(
        ToolName::DeclineSuggestion,
        format!(
            "Decline a picked-up suggestion with a reason of 1 to {} characters, by suggestion_id. Read goal suggestions back first. Task holder or goal pursuer agent only. Returns outcome done and the suggestion with its Declined receipt.",
            texts.reason
        ),
        json!({"suggestion_id":{"type":"string","format":"uuid"},"reason":{"type":"string","minLength":1,"maxLength":texts.reason}}),
        &["suggestion_id", "reason"],
        false,
    )
}
