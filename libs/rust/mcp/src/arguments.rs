use std::borrow::Cow;
use std::collections::BTreeSet;
use std::mem::take;
use std::time::Duration;

use rmcp::model::{JsonObject, Tool};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use lorebay_core::{
    AcceptTaskInput, CallTarget, Caller, CancelTaskInput, Checkpoint, CheckpointBody,
    CheckpointHeadline, CheckpointSteps, ConfidenceLevel, DecisionInput, DeclineTaskInput,
    FORBIDDEN_PERSONAL_CONTEXT_SELECTORS, HistoryPageInput, NewCheckpoint, NewRoundUsed,
    NotePassageInput, OpenNoteInput, OpenNoteKind, OrgRole, PageArgument, PageOptions,
    PeopleListOptions, PeopleSort, ResultConfidence, ReturnTaskInput, ReviewTaskInput, ReviewerRef,
    SpaceMemberFilters, SpaceMemberKind, SpaceRole, SpaceView, SpaceVisibility, TaskCancelCode,
    TaskCancelReason, TaskChangeError, TaskChanges, TaskDeclineReason, TaskEnding,
    TaskFailureInput, TaskFilters, TaskFinishInput, TaskGoalChange, TaskGroup, TaskGroupError,
    TaskGroupQuery, TaskInclude, TaskIncludeRequest, TaskKeyword, TaskNote, TaskOutlineTextInput,
    TaskReason, TaskResultDraft, TaskResultInput, TaskReturnTag, TaskState, TaskStateError,
    TaskTitle, VerifiedAgentOutcome, VerifiedItemInput, VerifyTaskInput, WriteOperation,
    decode_task_id,
};
use lorebay_http::{ApiTime, KeyedWrite, PageSizes};
use lorebay_problem::InvalidField;

use crate::catalog::ToolName;
use crate::error::{ToolError, agent_only};
use crate::idempotency::{WriteCall, keyed_write, rekey_verified_item, take_key};
use crate::registry::{RegisteredTool, ToolHandler};
use crate::times;

mod files;
mod knowledge;

const MAX_UNKNOWN_FIELD_NAME_BYTES: usize = 64;
const NESTED_FIELDS: &[&str] = &["reason", "result"];
const OUTLINE_TEXT_FIELDS: &[&str] = &["chapter", "round", "part", "revision", "order"];
const PAGING_FIELDS: &[&str] = &["limit", "cursor"];
const UNKNOWN_FIELD_ELLIPSIS: &str = "...";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Arguments {
    values: JsonObject,
    keyed: Option<KeyedWrite>,
    #[builder(default = None)]
    resolved_space: Option<String>,
    pages: PageSizes,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundUsedArguments {
    task_id: String,
    version: i64,
}

impl From<RoundUsedArguments> for NewRoundUsed {
    fn from(item: RoundUsedArguments) -> Self {
        Self {
            task: task_id_only(item.task_id),
            version: item.version,
        }
    }
}

impl Arguments {
    pub fn ask_input_with_goal<T: DeserializeOwned>(&self) -> Result<T, ToolError> {
        let mut values = self.values.clone();
        values.remove("space_id");
        values.remove("request_id");
        values.remove("idempotency_key");
        values.remove("agent_id");
        values.remove("session_id");
        if values.contains_key("task_id") {
            values.insert(
                "task_id".into(),
                json!(self.string("task_id").map(|id| {
                    if lorebay_core::decode_task_id(&id).is_some() {
                        id
                    } else {
                        String::new()
                    }
                })?),
            );
        }
        if let Some(by) = values
            .get_mut("if_no_answer")
            .and_then(Value::as_object_mut)
            .and_then(|object| object.get_mut("by"))
            && let Some(raw) = by.as_str()
        {
            let time = ApiTime::parse_utc(raw).ok_or_else(|| {
                ToolError::validation_field(
                    "if_no_answer.by",
                    "invalid",
                    "`if_no_answer.by` must be a UTC time, such as 2026-12-24T09:00:00Z.",
                )
            })?;
            *by = json!(time.wire_value());
        }
        serde_json::from_value(Value::Object(values)).map_err(|error| {
            ToolError::validation_field("arguments", "invalid", &error.to_string())
        })
    }

    pub fn ask_input<T: DeserializeOwned>(&self) -> Result<T, ToolError> {
        let mut arguments = self.clone();
        arguments.values.remove("goal_id");
        arguments.values.remove("check_id");
        arguments.ask_input_with_goal()
    }

    pub fn question_input(&self) -> Result<lorebay_core::AskQuestion, ToolError> {
        let check = self.optional_string("check_id").map(id_only);
        let mut input: lorebay_core::AskQuestion = self.ask_input()?;
        input.check = check;
        Ok(input)
    }

    pub fn approval_input(&self) -> Result<lorebay_core::AskApproval, ToolError> {
        let goal = self
            .values
            .get("goal_id")
            .map(|value| parse_goal_id(value, false))
            .transpose()?;
        let check = self.optional_string("check_id").map(id_only);
        let mut input: lorebay_core::AskApproval = self.ask_input()?;
        input.goal = goal;
        input.check = check;
        Ok(input)
    }

    pub fn goal_revision_fields(&self) -> Result<lorebay_core::ProposedGoalFields, ToolError> {
        let mut value = self.ask_input::<Value>()?;
        if let Some(fields) = value.as_object_mut() {
            for name in [
                "rationale",
                "proposal_id",
                "path",
                "name",
                "summary",
                "content",
                "rule",
            ] {
                fields.remove(name);
            }
        }
        let mut fields = serde_json::from_value(value).map_err(|error| {
            ToolError::validation_field("arguments", "invalid", &error.to_string())
        })?;
        goal_field_ids(&mut fields);
        Ok(fields)
    }

    pub fn parse(
        caller: &Caller,
        tool: &Tool,
        values: Option<JsonObject>,
        (resolved_space, pages, kept): (Option<String>, PageSizes, Duration),
    ) -> Result<Self, ToolError> {
        let mut values = values.unwrap_or_default();
        let key = take_key(tool, &mut values, kept)?;
        let keyed = key
            .map(|key| keyed_write(caller, tool, key, &values, resolved_space.as_deref()))
            .transpose()?;
        Ok(Self {
            values,
            keyed,
            resolved_space,
            pages,
        })
    }

    pub fn space_id(&self) -> Result<String, ToolError> {
        match &self.resolved_space {
            Some(space) => Ok(space.clone()),
            None => self.id("space_id"),
        }
    }

    pub fn is_keyed(&self) -> bool {
        self.keyed.is_some()
    }

    pub fn pin_verified_item(&mut self, item_id: Uuid) -> Result<(), ToolError> {
        if let Some(keyed) = &self.keyed {
            self.keyed = Some(rekey_verified_item(
                keyed,
                &self.values,
                self.resolved_space.as_deref(),
                item_id,
            )?);
        }
        Ok(())
    }

    pub fn write_call<'a>(
        &'a self,
        caller: &'a Caller,
        operation: WriteOperation,
        target: impl Into<CallTarget<'a>>,
    ) -> WriteCall<'a> {
        WriteCall::builder()
            .caller(caller)
            .keyed(self.keyed.as_ref())
            .operation(operation)
            .target(target)
            .build()
    }

    pub fn suggestion(&self) -> Result<lorebay_core::SuggestTaskInput, ToolError> {
        let words = self.string("words")?;
        let on: Vec<lorebay_core::SuggestionAnchorInput> = self
            .values
            .get("on")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|error| ToolError::validation_field("on", "invalid", &error.to_string()))?
            .unwrap_or_default();
        if on.iter().any(|anchor| {
            Uuid::parse_str(&anchor.record).is_err()
                && lorebay_core::decode_task_id(&anchor.record).is_none()
        }) {
            return Err(ToolError::validation_field(
                "on",
                "invalid",
                "Pass record IDs, not keys.",
            ));
        }
        Ok(lorebay_core::SuggestTaskInput { words, on })
    }

    pub fn goal_suggestion(&self) -> Result<lorebay_core::SuggestTaskInput, ToolError> {
        let words = self.string("words")?;
        let on: Vec<lorebay_core::SuggestionAnchorInput> = self
            .values
            .get("on")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|error| ToolError::validation_field("on", "invalid", &error.to_string()))?
            .unwrap_or_default();
        if on
            .iter()
            .any(|anchor| !is_goal_anchor_id_or_key(&anchor.record))
        {
            return Err(ToolError::validation_field(
                "on",
                "invalid",
                "Pass record IDs, or M<n> / D-<n> keys.",
            ));
        }
        Ok(lorebay_core::SuggestTaskInput { words, on })
    }

    pub fn string(&self, name: &str) -> Result<String, ToolError> {
        self.values
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ToolError::validation_field(name, "required", &format!("`{name}` is required."))
            })
    }

    pub fn unsigned(&self, name: &str) -> Result<u64, ToolError> {
        self.values
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                ToolError::validation_field(
                    name,
                    "invalid",
                    &format!("`{name}` must be an unsigned integer."),
                )
            })
    }

    pub fn id(&self, name: &str) -> Result<String, ToolError> {
        self.string(name).map(id_only)
    }

    pub fn task_id(&self) -> Result<String, ToolError> {
        let id = self.string("task_id")?;
        if id.starts_with("T-") {
            return Err(ToolError::validation_field(
                "task_id",
                "invalid",
                "Pass the task's task_id from list_tasks.",
            ));
        }
        Ok(id)
    }

    pub fn goal_id(&self) -> Result<String, ToolError> {
        let id = self.string("goal_id")?;
        refuse_goal_key(&id)?;
        Ok(id_only(id))
    }

    pub fn page(&self) -> Result<PageOptions, ToolError> {
        self.page_with_default(self.pages.list)
    }

    /// A page of the task list.
    pub fn task_page(&self) -> Result<PageOptions, ToolError> {
        self.page_with_default(self.pages.tool)
    }

    fn page_with_default(&self, default_limit: u16) -> Result<PageOptions, ToolError> {
        let limit = self
            .values
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(default_limit.into());
        PageOptions::new(Some(limit), self.cursor(), self.pages)
            .map_err(|error| ToolError::invalid_limit(error.largest))
    }

    pub fn goal_history(&self) -> lorebay_core::GoalHistoryInput {
        let sent = |name| self.values.get(name).cloned().map(PageArgument::Json);
        lorebay_core::GoalHistoryInput::builder()
            .chapter(sent("chapter"))
            .limit(sent("limit"))
            .cursor(sent("cursor"))
            .build()
    }

    pub fn history_page(&self) -> HistoryPageInput {
        let sent = |name| self.values.get(name).cloned().map(PageArgument::Json);
        HistoryPageInput::builder()
            .limit(sent("limit"))
            .cursor(sent("cursor"))
            .build()
    }

    pub fn goal_outline_text(&self) -> lorebay_core::GoalOutlineTextInput {
        let sent = |name| self.values.get(name).cloned().map(PageArgument::Json);
        lorebay_core::GoalOutlineTextInput::builder()
            .chapter(sent("chapter"))
            .round(sent("round"))
            .part(sent("part"))
            .revision(sent("revision"))
            .order(sent("order"))
            .build()
    }

    pub fn task_outline_text(&self) -> TaskOutlineTextInput {
        let sent = |name| self.values.get(name).cloned().map(PageArgument::Json);
        TaskOutlineTextInput::builder()
            .chapter(sent("chapter"))
            .part(sent("part"))
            .revision(sent("revision"))
            .order(sent("order"))
            .build()
    }

    pub fn include(&self, caller: &Caller) -> Result<Option<TaskInclude>, ToolError> {
        let requested = requested_include(&self.values);
        if TaskInclude::previews(caller, requested) {
            return Ok(Some(TaskInclude::Preview(checkpoint_size)));
        }
        match requested {
            TaskIncludeRequest::Both => Err(ToolError::validation_field(
                "include_outline",
                "invalid",
                "Choose only one of `include_outline` and `include_results`.",
            )),
            TaskIncludeRequest::Results => self.page().map(TaskInclude::Results).map(Some),
            TaskIncludeRequest::Outline => self.page().map(TaskInclude::Outline).map(Some),
            TaskIncludeRequest::None => {
                let Some(name) = PAGING_FIELDS.iter().find(|name| self.contains(name)) else {
                    return Ok(None);
                };
                let includes = if caller.is_agent() {
                    "`include_results`"
                } else {
                    "`include_outline` or `include_results`"
                };
                Err(ToolError::validation_field(
                    name,
                    "invalid",
                    &format!("`{name}` requires {includes}."),
                ))
            }
        }
    }

    fn optional_spend(&self) -> Result<Option<lorebay_core::SpendInput>, ToolError> {
        self.values
            .get("spend")
            .filter(|v| !v.is_null())
            .map(|value| {
                serde_json::from_value(value.clone()).map_err(|_| {
                    ToolError::validation_field(
                        "spend",
                        "invalid",
                        "Send a spending report object.",
                    )
                })
            })
            .transpose()
    }

    pub fn checkpoint(&self) -> Result<NewCheckpoint, ToolError> {
        let headline = CheckpointHeadline::try_from(self.string("headline")?)
            .map_err(|error| ToolError::task_text("headline", error))?;
        let body = self
            .optional_string("body")
            .map(CheckpointBody::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("body", error))?;
        let steps = self
            .values
            .get("steps")
            .filter(|steps| !steps.is_null())
            .map(|steps| {
                let done = steps["done"].as_i64().ok_or_else(ToolError::internal)?;
                let of = steps["of"].as_i64().ok_or_else(ToolError::internal)?;
                CheckpointSteps::try_new(done, of).map_err(ToolError::from)
            })
            .transpose()?;
        let used = self
            .values
            .get("used")
            .cloned()
            .map(serde_json::from_value::<Vec<RoundUsedArguments>>)
            .transpose()
            .map_err(|error| ToolError::validation_field("used", "invalid", &error.to_string()))?
            .unwrap_or_default();
        Ok(NewCheckpoint {
            headline,
            body,
            steps,
            result: self.optional_task_result()?,
            spend: self.optional_spend()?,
            used: used.into_iter().map(Into::into).collect(),
        })
    }

    pub fn change_task(&self) -> Result<TaskChanges, ToolError> {
        let title = self.optional_task_title()?;
        let result = self.optional_task_result()?;
        let goal = self.optional_goal_id(true)?.map(TaskGoalChange::from);
        if title.is_none() && result.is_none() && goal.is_none() {
            return Err(ToolError::validation_field(
                TaskChangeError::FIELD,
                TaskChangeError::FIELD_CODE,
                "Provide a title, result or goal_id.",
            ));
        }
        Ok(TaskChanges::builder()
            .title(title)
            .state(None::<TaskState>)
            .result(result)
            .goal(goal)
            .build())
    }

    pub fn finish_task(&self) -> Result<TaskFinishInput, ToolError> {
        match self
            .values
            .get(TaskStateError::FIELD)
            .and_then(Value::as_str)
        {
            Some("done") => self.finish_done(),
            Some("failed") => self.finish_failed(),
            _ => Err(ToolError::validation_field(
                TaskStateError::FIELD,
                TaskStateError::FIELD_CODE,
                "Send `done` or `failed`.",
            )),
        }
    }

    fn finish_done(&self) -> Result<TaskFinishInput, ToolError> {
        self.refuse_fields(&["reason", "tried", "needs", "next"])?;
        let review = self.optional_bool("review")?;
        let reviewer = self.optional_string("reviewer").map(ReviewerRef::Id);
        if review == Some(false) && reviewer.is_some() {
            return Err(ToolError::validation_field(
                "review",
                "invalid",
                "Do not set review to false when naming a reviewer.",
            ));
        }
        Ok(TaskFinishInput::builder()
            .spend(self.optional_spend()?)
            .result(self.optional_task_result()?)
            .review(review)
            .reviewer(reviewer)
            .ending(TaskEnding::Done)
            .build())
    }

    pub fn review_task(&self) -> Result<(String, ReviewTaskInput), ToolError> {
        Ok((
            self.string("task_id")?,
            ReviewTaskInput::builder()
                .reviewer(self.optional_string("reviewer").map(ReviewerRef::Id))
                .build(),
        ))
    }

    pub fn accept_task(&self) -> Result<(String, AcceptTaskInput), ToolError> {
        let task_id = self.task_id()?;
        let version = self
            .values
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(ToolError::internal)?;
        let review_revision = self.optional_i64("review_revision").unwrap_or(0);
        Ok((
            task_id,
            AcceptTaskInput::builder()
                .version(version)
                .review_revision(review_revision)
                .quote(self.optional_string("quote"))
                .build(),
        ))
    }

    pub fn return_task(&self) -> Result<(String, ReturnTaskInput), ToolError> {
        let task_id = self.string("task_id")?;
        let version = self
            .values
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(ToolError::internal)?;
        let reason = TaskReason::try_from(self.string("reason")?)
            .map_err(|error| ToolError::task_text("reason", error))?;
        let tag = self
            .optional_string("tag")
            .as_deref()
            .map(TaskReturnTag::try_from)
            .transpose()?;
        let review_revision = self.optional_i64("review_revision").unwrap_or(0);
        Ok((
            task_id,
            ReturnTaskInput::builder()
                .version(version)
                .reason(reason)
                .tag(tag)
                .review_revision(review_revision)
                .quote(self.optional_string("quote"))
                .build(),
        ))
    }

    pub fn decline_task(&self) -> Result<(String, DeclineTaskInput), ToolError> {
        let task_id = self.string("task_id")?;
        let version = self
            .values
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(ToolError::internal)?;
        let reason = TaskDeclineReason::try_from(self.string("reason")?.as_str())?;
        let of = self.optional_string("of");
        if reason == TaskDeclineReason::Duplicate
            && of.as_deref().map(str::trim).is_none_or(str::is_empty)
        {
            return Err(ToolError::validation_field(
                "of",
                "required",
                "Name another task in this space.",
            ));
        }
        if reason != TaskDeclineReason::Duplicate && of.is_some() {
            return Err(ToolError::validation_field(
                "of",
                "invalid",
                "Send `of` only when reason is `duplicate`.",
            ));
        }
        let review_revision = self.optional_i64("review_revision").unwrap_or(0);
        Ok((
            task_id,
            DeclineTaskInput::builder()
                .version(version)
                .reason(reason)
                .of(of)
                .review_revision(review_revision)
                .quote(self.optional_string("quote"))
                .build(),
        ))
    }

    pub fn verify_task(&self) -> Result<(String, String, VerifyTaskInput), ToolError> {
        let task_id = self.string("task_id")?;
        let item = self.string("item")?;
        let pass = self
            .values
            .get("pass")
            .and_then(Value::as_bool)
            .ok_or_else(ToolError::internal)?;
        let evidence = self.optional_string("evidence");
        let note = self.optional_task_note("note")?;
        let version = self.values.get("version").and_then(Value::as_i64);
        Ok((
            task_id,
            item,
            VerifyTaskInput::builder()
                .pass(pass)
                .evidence(evidence)
                .note(note)
                .version(version)
                .build(),
        ))
    }

    fn finish_failed(&self) -> Result<TaskFinishInput, ToolError> {
        self.refuse_fields(&["review", "reviewer"])?;
        let reason = match self.values.get("reason") {
            None => {
                return Err(ToolError::validation_field(
                    "reason",
                    "required",
                    "Send a reason.",
                ));
            }
            Some(Value::String(reason)) => TaskReason::try_from(reason.clone())
                .map_err(|error| ToolError::task_text("reason", error))?,
            Some(_) => {
                return Err(ToolError::validation_field(
                    "reason",
                    "invalid",
                    "Send a one-line string reason.",
                ));
            }
        };
        let failure = TaskFailureInput::builder()
            .reason(reason)
            .tried(self.optional_task_note("tried")?)
            .needs(self.optional_task_note("needs")?)
            .next(self.optional_task_note("next")?)
            .build();
        Ok(TaskFinishInput::builder()
            .spend(self.optional_spend()?)
            .result(self.optional_task_result()?)
            .ending(TaskEnding::Failed(failure))
            .build())
    }

    pub fn cancel_task(&self) -> Result<CancelTaskInput, ToolError> {
        let reason = match self.values.get("reason") {
            None => {
                return Err(ToolError::validation_field(
                    "reason",
                    "required",
                    "Send a reason.",
                ));
            }
            Some(Value::Object(object)) => parse_cancel_reason(object)?,
            Some(_) => {
                return Err(ToolError::validation_field(
                    "reason",
                    "invalid",
                    "Send an agent cancel reason with code and words.",
                ));
            }
        };
        Ok(CancelTaskInput::builder()
            .reason(reason)
            .side_effects(self.optional_task_note("side_effects")?)
            .build())
    }

    fn optional_task_title(&self) -> Result<Option<TaskTitle>, ToolError> {
        self.optional_string("title")
            .map(TaskTitle::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("title", error))
    }

    fn optional_task_note(&self, name: &str) -> Result<Option<TaskNote>, ToolError> {
        self.optional_string(name)
            .map(TaskNote::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text(name, error))
    }

    fn optional_task_result(&self) -> Result<Option<TaskResultInput>, ToolError> {
        let Some(value) = self.values.get("result") else {
            return Ok(None);
        };
        let object = value.as_object().ok_or_else(ToolError::internal)?;
        let headline = object
            .get("headline")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let decisions = object
            .get("decisions")
            .map(parse_decisions)
            .transpose()?
            .unwrap_or_default();
        let verified = object
            .get("verified")
            .map(parse_verified_items)
            .transpose()?
            .unwrap_or_default();
        let open = object
            .get("open")
            .map(parse_open_notes)
            .transpose()?
            .unwrap_or_default();
        let next = object
            .get("next")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let confidence = object.get("confidence").map(parse_confidence).transpose()?;
        let draft = TaskResultDraft::builder()
            .headline(headline)
            .decisions(decisions)
            .verified(verified)
            .open(open)
            .next(next)
            .confidence(confidence)
            .build();
        Ok(Some(TaskResultInput::try_new(draft)?))
    }

    pub fn people(&self, filter_ids: usize) -> Result<PeopleListOptions, ToolError> {
        let person_ids = self
            .values
            .get("person_id")
            .map(|value| {
                let invalid = |field: &str| {
                    ToolError::validation_field(
                        field,
                        "invalid",
                        &format!(
                            "Send 1 to {filter_ids} canonical lowercase hyphenated person UUIDs."
                        ),
                    )
                };
                let values = value.as_array().ok_or_else(|| invalid("person_id"))?;
                if values.is_empty() || values.len() > filter_ids {
                    return Err(invalid("person_id"));
                }
                values
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        value
                            .as_str()
                            .and_then(canonical_uuid)
                            .ok_or_else(|| invalid(&format!("person_id[{index}]")))
                    })
                    .collect::<Result<BTreeSet<_>, _>>()
            })
            .transpose()?;
        let role =
            self.optional_parsed("role", "`role` must be admin or member.", OrgRole::parse)?;
        let sort = self
            .optional_parsed("sort", "`sort` must be name or role.", |sort| match sort {
                "name" => Some(PeopleSort::Name),
                "role" => Some(PeopleSort::Role),
                _ => None,
            })?
            .unwrap_or(PeopleSort::Name);
        Ok(PeopleListOptions::builder()
            .former(self.enabled("former"))
            .find(self.optional_string("find"))
            .role(role)
            .person_ids(person_ids)
            .sort(sort)
            .space(self.optional_id("space_id"))
            .page(self.page()?)
            .build())
    }

    pub fn spaces_view(&self) -> Result<SpaceView, ToolError> {
        Ok(self
            .optional_parsed(
                "view",
                "Send `active` or `archived`.",
                |value| match value {
                    "active" => Some(SpaceView::Active),
                    "archived" => Some(SpaceView::Archived),
                    _ => None,
                },
            )?
            .unwrap_or_default())
    }

    pub fn spaces_q(&self) -> Result<Option<TaskKeyword>, ToolError> {
        self.optional_string("q")
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("q", error))
    }

    pub fn spaces_visibility(&self) -> Result<Option<SpaceVisibility>, ToolError> {
        self.optional_parsed("visibility", "Send `open` or `private`.", |value| {
            SpaceVisibility::try_from(value).ok()
        })
    }

    pub fn member_filters(&self) -> Result<SpaceMemberFilters, ToolError> {
        let role = self.optional_parsed("role", "Invalid space role", |role| {
            SpaceRole::try_from(role).ok()
        })?;
        let kind =
            self.optional_parsed("kind", "Send `person` or `agent`.", |kind| match kind {
                "person" => Some(SpaceMemberKind::Person),
                "agent" => Some(SpaceMemberKind::Agent),
                _ => None,
            })?;
        Ok(SpaceMemberFilters {
            role,
            kind,
            q: self.spaces_q()?,
            former: self.enabled("former"),
        })
    }

    pub fn tasks(&self) -> Result<TaskGroupQuery, ToolError> {
        let state = self.state().map_err(|error| {
            ToolError::validation_field(
                TaskStateError::FIELD,
                TaskStateError::FIELD_CODE,
                &error.to_string(),
            )
        })?;
        let keyword = self
            .optional_string("keyword")
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| ToolError::task_text("keyword", error))?;
        let filters = TaskFilters {
            person: self.optional_string("person"),
            agent: self.optional_string("agent"),
            goal: self.optional_goal_id(true)?,
            state,
            own: self.enabled("own"),
            claimable: self.enabled("claimable"),
            keyword,
        };
        filters.validate().map_err(|error| {
            ToolError::validation_field(error.field(), "invalid", &error.to_string())
        })?;
        let group = self
            .values
            .get(TaskGroupError::FIELD)
            .and_then(Value::as_str)
            .map(TaskGroup::try_from)
            .transpose()
            .map_err(|error| {
                ToolError::validation_field(
                    TaskGroupError::FIELD,
                    TaskGroupError::FIELD_CODE,
                    &error.to_string(),
                )
            })?;
        Ok(TaskGroupQuery {
            filters,
            group,
            without_prompt: false,
        })
    }

    pub(super) fn enabled(&self, name: &str) -> bool {
        self.values
            .get(name)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn state(&self) -> Result<Option<TaskState>, TaskStateError> {
        self.values
            .get(TaskStateError::FIELD)
            .and_then(Value::as_str)
            .map(TaskState::try_from)
            .transpose()
    }

    pub(crate) fn value(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    pub(crate) fn optional_i64(&self, name: &str) -> Option<i64> {
        self.values.get(name).and_then(Value::as_i64)
    }

    pub(crate) fn optional_bool(&self, name: &str) -> Result<Option<bool>, ToolError> {
        self.values
            .get(name)
            .map(|value| {
                value.as_bool().ok_or_else(|| {
                    ToolError::validation_field(
                        name,
                        "invalid",
                        &format!("`{name}` must be a boolean."),
                    )
                })
            })
            .transpose()
    }

    pub(crate) fn optional_string(&self, name: &str) -> Option<String> {
        self.values
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    pub(crate) fn optional_string_list(
        &self,
        name: &str,
    ) -> Result<Option<Vec<String>>, ToolError> {
        self.values
            .get(name)
            .map(|value| {
                value
                    .as_array()
                    .and_then(|items| {
                        items
                            .iter()
                            .map(|item| item.as_str().map(str::to_owned))
                            .collect::<Option<Vec<String>>>()
                    })
                    .ok_or_else(|| {
                        ToolError::validation_field(
                            name,
                            "invalid",
                            &format!("`{name}` must be an array of strings."),
                        )
                    })
            })
            .transpose()
    }

    /// Task IDs alone: anything else, a key included, is emptied and finds nothing.
    pub(crate) fn optional_task_ids(&self, name: &str) -> Result<Vec<String>, ToolError> {
        let mut values = self.optional_string_list(name)?.unwrap_or_default();
        for value in &mut values {
            if decode_task_id(value).is_none() {
                value.clear();
            }
        }
        Ok(values)
    }

    pub(crate) fn optional_id(&self, name: &str) -> Option<String> {
        self.optional_string(name).map(id_only)
    }

    pub(crate) fn optional_goal_id(
        &self,
        allow_unfiled: bool,
    ) -> Result<Option<String>, ToolError> {
        self.values
            .get("goal_id")
            .map(|value| parse_goal_id(value, allow_unfiled))
            .transpose()
    }

    fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    fn require_fields(&self, names: &[&str]) -> Result<(), ToolError> {
        let errors: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| !self.contains(name))
            .map(required_field)
            .collect();
        if !errors.is_empty() {
            return Err(ToolError::validation_fields(errors));
        }
        Ok(())
    }

    pub(crate) fn refuse_fields(&self, names: &[&str]) -> Result<(), ToolError> {
        let errors: Vec<_> = names
            .iter()
            .copied()
            .filter(|name| self.values.contains_key(*name))
            .map(|name| {
                InvalidField::builder()
                    .field(name)
                    .code("invalid")
                    .detail(agent_only(format!("`{name}` is not accepted.")))
                    .build()
            })
            .collect();
        if !errors.is_empty() {
            return Err(ToolError::validation_fields(errors));
        }
        Ok(())
    }

    fn optional_parsed<T>(
        &self,
        name: &str,
        detail: &str,
        parse: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, ToolError> {
        self.optional_string(name)
            .map(|value| {
                parse(&value).ok_or_else(|| ToolError::validation_field(name, "invalid", detail))
            })
            .transpose()
    }

    fn cursor(&self) -> Option<String> {
        self.values
            .get("cursor")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }
}

pub(crate) fn validate_schema(
    tool: &RegisteredTool,
    caller: &Caller,
    values: Option<&JsonObject>,
    unknown_named: usize,
) -> Result<(), ToolError> {
    let empty = JsonObject::new();
    let values = values.unwrap_or(&empty);
    let schema = &tool.definition.input_schema;
    if !schema.get("properties").is_some_and(Value::is_object) {
        return Err(ToolError::internal());
    }
    let schema = Value::Object((**schema).clone());
    let mut errors = schema_errors(("", unknown_named), values, &schema);
    if skips_paging(tool, caller, values) {
        errors.retain(|error| !PAGING_FIELDS.contains(&error.field.as_ref()));
    }
    if matches!(tool.handler, ToolHandler::Core(ToolName::GetGoalHistory)) {
        errors.retain(|error| error.field != "chapter");
    }
    if skips_outline_text_fields(tool) {
        errors.retain(|error| {
            !OUTLINE_TEXT_FIELDS.contains(&error.field.as_ref())
                || (error.field == "round"
                    && !matches!(tool.handler, ToolHandler::Core(ToolName::GetGoalOutline)))
        });
    }
    if skips_personal_context_fields(tool) {
        errors.retain(|error| {
            !FORBIDDEN_PERSONAL_CONTEXT_SELECTORS.contains(&error.field.as_ref())
                && !(error.field == "revision" && error.code == "required")
        });
    }
    if matches!(tool.handler, ToolHandler::Core(ToolName::UploadAgentFile)) {
        // The server counts these bytes itself, so the caller's count of them is ignored.
        errors.retain(|error| match error.field.as_ref() {
            "sent" => !values.contains_key("store_id"),
            "size" => !values.get("content").is_some_and(Value::is_string),
            _ => true,
        });
    }
    if !errors.is_empty() {
        return Err(ToolError::validation_fields(errors));
    }
    Ok(())
}

// Core checks outline text fields after verifying task access.
fn skips_outline_text_fields(tool: &RegisteredTool) -> bool {
    matches!(
        tool.handler,
        ToolHandler::Core(ToolName::GetTaskOutline | ToolName::GetGoalOutline)
    )
}

// Core checks personal-context selectors and missing revision after caller and space access.
fn skips_personal_context_fields(tool: &RegisteredTool) -> bool {
    matches!(
        tool.handler,
        ToolHandler::Core(
            ToolName::GetPersonalContext
                | ToolName::SetPersonalContext
                | ToolName::ProposePersonalContext
        )
    )
}

// A preview ignores paging, and Core checks a history's once the caller may read the record.
fn skips_paging(tool: &RegisteredTool, caller: &Caller, values: &JsonObject) -> bool {
    match tool.handler {
        ToolHandler::Core(ToolName::GetTask) => previews(caller, values),
        ToolHandler::Core(ToolName::GetTaskHistory | ToolName::GetGoalHistory) => true,
        _ => false,
    }
}

fn previews(caller: &Caller, values: &JsonObject) -> bool {
    TaskInclude::previews(caller, requested_include(values))
}

fn requested_include(values: &JsonObject) -> TaskIncludeRequest {
    match (
        values.get("include_outline") == Some(&Value::Bool(true)),
        values.get("include_results") == Some(&Value::Bool(true)),
    ) {
        (true, true) => TaskIncludeRequest::Both,
        (false, false) => TaskIncludeRequest::None,
        (true, false) => TaskIncludeRequest::Outline,
        (false, true) => TaskIncludeRequest::Results,
    }
}

fn checkpoint_size(checkpoint: &Checkpoint) -> anyhow::Result<usize> {
    let mut value = serde_json::to_value(checkpoint)?;
    times::convert_value(&mut value);
    Ok(value.to_string().chars().count())
}

fn schema_errors(
    (prefix, unknown_named): (&str, usize),
    values: &JsonObject,
    schema: &Value,
) -> Vec<InvalidField> {
    let Some(properties) = schema["properties"].as_object() else {
        return Vec::new();
    };
    let mut errors = if schema["additionalProperties"] == false {
        unknown_fields((prefix, unknown_named), values, properties)
    } else {
        Vec::new()
    };
    for (name, value) in values {
        if let Some(field_schema) = properties.get(name) {
            collect_field_error(
                (prefix, unknown_named),
                name,
                value,
                field_schema,
                &mut errors,
            );
        }
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        errors.extend(
            required
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| !values.contains_key(*name))
                .map(|name| required_field(&format!("{prefix}{name}"))),
        );
    }
    errors
}

fn collect_field_error(
    (prefix, unknown_named): (&str, usize),
    name: &str,
    value: &Value,
    schema: &Value,
    errors: &mut Vec<InvalidField>,
) {
    let field = format!("{prefix}{name}");
    if prefix.is_empty()
        && NESTED_FIELDS.contains(&name)
        && schema["properties"].is_object()
        && let Some(nested) = value.as_object()
    {
        let prefix = format!("{field}.");
        errors.extend(schema_errors((&prefix, unknown_named), nested, schema));
        return;
    }
    if let Some(detail) = argument_error(&field, value, schema) {
        if let Some(items) = value.as_array()
            && let Some(item_schema) = schema.get("items")
            && let Some(item_errors) =
                first_item_errors((&field, unknown_named), items, item_schema)
        {
            errors.extend(item_errors);
        } else {
            errors.push(invalid_field(field, detail));
        }
    }
}

fn first_item_errors(
    (field, unknown_named): (&str, usize),
    values: &[Value],
    schema: &Value,
) -> Option<Vec<InvalidField>> {
    values.iter().enumerate().find_map(|(index, item)| {
        let field = format!("{field}[{index}]");
        let detail = argument_error(&field, item, schema)?;
        if let Some(properties) = schema["properties"].as_object() {
            if let Some(object) = item.as_object() {
                return Some(schema_errors(
                    (&format!("{field}."), unknown_named),
                    object,
                    schema,
                ));
            }
            let detail = object_item_error(&field, schema, properties);
            return Some(vec![invalid_field(field, detail)]);
        }
        Some(vec![invalid_field(field, detail)])
    })
}

fn object_item_error(field: &str, schema: &Value, properties: &JsonObject) -> String {
    let required = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    let names = |fields: &[&str]| {
        fields
            .iter()
            .map(|name| format!("`{name}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let optional = properties
        .keys()
        .map(String::as_str)
        .filter(|key| !required.contains(key))
        .collect::<Vec<_>>();
    let fields = match (required.is_empty(), optional.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!(" with optional {}", names(&optional)),
        (false, true) => format!(" with {}", names(&required)),
        (false, false) => format!(
            " with {}, and optionally {}",
            names(&required),
            names(&optional)
        ),
    };
    format!("`{field}` must be an object{fields}.")
}

fn invalid_field(field: String, detail: String) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code("invalid")
        .detail(agent_only(detail))
        .build()
}

fn parse_cancel_reason(object: &JsonObject) -> Result<TaskCancelReason, ToolError> {
    let raw_code = object
        .get("code")
        .and_then(Value::as_str)
        .ok_or_else(ToolError::internal)?;
    let code = TaskCancelCode::try_from(raw_code)?;
    let raw_words = object
        .get("words")
        .and_then(Value::as_str)
        .ok_or_else(ToolError::internal)?;
    let words = TaskReason::try_from(raw_words.to_owned())
        .map_err(|error| ToolError::task_text("reason.words", error))?;
    if code != TaskCancelCode::Duplicate {
        if object.contains_key("of") {
            return Err(ToolError::validation_field(
                "reason.of",
                "invalid",
                "Send reason.of only when code is duplicate.",
            ));
        }
        return Ok(TaskCancelReason::Agent {
            code,
            words,
            of: None,
        });
    }
    let of = match object.get("of") {
        Some(Value::String(value)) if !value.trim().is_empty() => value.clone(),
        None | Some(Value::String(_)) => {
            return Err(ToolError::validation_field(
                "reason.of",
                "required",
                "Name another task in this space.",
            ));
        }
        Some(_) => return Err(ToolError::internal()),
    };
    Ok(TaskCancelReason::Agent {
        code,
        words,
        of: Some(of),
    })
}

fn unknown_fields(
    (prefix, named): (&str, usize),
    values: &JsonObject,
    properties: &JsonObject,
) -> Vec<InvalidField> {
    let mut errors = Vec::new();
    let mut omitted = 0usize;
    for key in values.keys().filter(|key| !properties.contains_key(*key)) {
        if errors.len() < named {
            let truncated = truncate_field_name(key);
            let field = format!("{prefix}{truncated}");
            let detail = format!("Unknown argument `{field}`.");
            errors.push(
                InvalidField::builder()
                    .field(field)
                    .code("invalid")
                    .detail(agent_only(detail))
                    .build(),
            );
        } else {
            omitted += 1;
        }
    }
    if omitted > 0 {
        let suffix = if omitted == 1 { "" } else { "s" };
        errors.push(
            InvalidField::builder()
                .field("arguments")
                .code("invalid")
                .detail(agent_only(format!(
                    "{omitted} more unknown argument{suffix} omitted."
                )))
                .build(),
        );
    }
    errors
}

fn truncate_field_name(name: &str) -> Cow<'_, str> {
    if name.len() <= MAX_UNKNOWN_FIELD_NAME_BYTES {
        return Cow::Borrowed(name);
    }
    let limit = MAX_UNKNOWN_FIELD_NAME_BYTES.saturating_sub(UNKNOWN_FIELD_ELLIPSIS.len());
    let end = name.floor_char_boundary(limit);
    Cow::Owned(format!("{}{UNKNOWN_FIELD_ELLIPSIS}", &name[..end]))
}

fn argument_error(name: &str, value: &Value, schema: &Value) -> Option<String> {
    let (types, nullable) = schema_types(schema);
    if nullable && value.is_null() {
        return None;
    }
    let kind = matching_type(value, &types);
    let range_error = integer_error(name, value, schema, nullable);
    let valid = match kind {
        Some("string" | "boolean" | "integer" | "number") => true,
        Some("array") => array_matches(value, schema),
        Some("object") => object_matches(value, schema),
        _ => false,
    };
    if !valid {
        let suffix = if nullable { " or null" } else { "" };
        let expected = expected_types(&types);
        return Some(
            range_error.unwrap_or_else(|| format!("`{name}` must be {expected}{suffix}.")),
        );
    }
    if let Some(options) = schema["enum"].as_array()
        && !options.contains(value)
    {
        let list = options
            .iter()
            .map(|option| format!("`{}`", option.as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", ");
        return Some(format!("`{name}` must be one of {list}."));
    }
    if range_error.is_some() {
        return range_error;
    }
    if name == "idempotency_key"
        && !value
            .as_str()
            .is_some_and(|key| Uuid::parse_str(key).is_ok())
    {
        return Some(format!("`{name}` must be a UUID."));
    }
    None
}

fn schema_types(schema: &Value) -> (Vec<&str>, bool) {
    if let Some(kind) = schema["type"].as_str() {
        return (vec![kind], false);
    }
    let Some(types) = schema["type"].as_array() else {
        return (Vec::new(), false);
    };
    let nullable = types.iter().any(|kind| kind.as_str() == Some("null"));
    let non_null = types
        .iter()
        .filter_map(Value::as_str)
        .filter(|kind| *kind != "null")
        .collect();
    (non_null, nullable)
}

fn matching_type<'a>(value: &Value, types: &[&'a str]) -> Option<&'a str> {
    types.iter().copied().find(|kind| match *kind {
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => false,
    })
}

fn expected_types(types: &[&str]) -> String {
    let labels: Vec<_> = types
        .iter()
        .map(|kind| match *kind {
            "string" => "a string",
            "boolean" => "a boolean",
            "integer" => "an integer",
            "number" => "a number",
            "array" => "an array of valid items",
            "object" => "an object with the required fields",
            _ => "a valid value",
        })
        .collect();
    if labels.is_empty() {
        "a valid value".to_owned()
    } else {
        labels.join(" or ")
    }
}

fn array_matches(value: &Value, schema: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        items
            .iter()
            .all(|item| argument_error("item", item, &schema["items"]).is_none())
    })
}

fn object_matches(value: &Value, schema: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        schema["properties"].is_object() && schema_errors(("", 0), object, schema).is_empty()
    })
}

fn integer_error(name: &str, value: &Value, schema: &Value, nullable: bool) -> Option<String> {
    if !schema_types(schema).0.contains(&"integer") {
        return None;
    }
    let minimum = schema["minimum"].as_i64();
    let maximum = schema["maximum"].as_i64();
    if minimum.is_none() && maximum.is_none() {
        return None;
    }
    let integer = value
        .as_i64()
        .map(i128::from)
        .or_else(|| value.as_u64().map(i128::from));
    let valid = integer.is_some_and(|integer| {
        minimum.is_none_or(|min| integer >= i128::from(min))
            && maximum.is_none_or(|max| integer <= i128::from(max))
    });
    if valid {
        return None;
    }
    let expected = match (minimum, maximum) {
        (Some(1), Some(i64::MAX)) if nullable => "a positive integer or null".to_owned(),
        (Some(min), Some(max)) => format!("an integer from {min} to {max}"),
        _ => "an integer".to_owned(),
    };
    Some(format!("`{name}` must be {expected}."))
}

fn required_field(name: &str) -> InvalidField {
    InvalidField::builder()
        .field(name)
        .code("required")
        .detail(agent_only(format!("`{name}` is required.")))
        .build()
}

// Tools take the ID alone, so an ordinary slug or a key is emptied and finds nothing.
// A slug shaped like a UUID still passes: Core tries an ID that names no space as a slug.
pub(crate) fn id_only(value: String) -> String {
    if canonical_uuid(&value).is_some() {
        value
    } else {
        String::new()
    }
}

pub(crate) fn goal_field_ids(fields: &mut lorebay_core::ProposedGoalFields) {
    for check in &mut fields.checks {
        check.decider = check.decider.take().map(id_only);
    }
    if let Some(gate) = &mut fields.gate {
        gate.person = id_only(take(&mut gate.person));
    }
}

pub(crate) fn task_id_only(value: String) -> String {
    if decode_task_id(&value).is_some() {
        value
    } else {
        String::new()
    }
}

pub(crate) fn canonical_uuid(value: &str) -> Option<Uuid> {
    Uuid::parse_str(value)
        .ok()
        .filter(|id| id.hyphenated().to_string() == value)
}

fn parse_verified_items(value: &Value) -> Result<Vec<VerifiedItemInput>, ToolError> {
    let items = value.as_array().ok_or_else(ToolError::internal)?;
    items
        .iter()
        .map(|entry| {
            let object = entry.as_object().ok_or_else(ToolError::internal)?;
            let what = object
                .get("what")
                .and_then(Value::as_str)
                .ok_or_else(ToolError::internal)?
                .to_owned();
            let outcome = match object.get("outcome").and_then(Value::as_str) {
                Some("pass") => VerifiedAgentOutcome::Pass,
                Some("fail") => VerifiedAgentOutcome::Fail,
                Some("not_run") => VerifiedAgentOutcome::NotRun,
                _ => return Err(ToolError::internal()),
            };
            let evidence = object
                .get("evidence")
                .and_then(Value::as_str)
                .map(str::to_owned);
            Ok(VerifiedItemInput::builder()
                .what(what)
                .outcome(outcome)
                .evidence(evidence)
                .build())
        })
        .collect()
}

fn parse_decisions(value: &Value) -> Result<Vec<DecisionInput>, ToolError> {
    let items = value.as_array().ok_or_else(ToolError::internal)?;
    items
        .iter()
        .map(|entry| {
            let object = entry.as_object().ok_or_else(ToolError::internal)?;
            let choice = object
                .get("choice")
                .and_then(Value::as_str)
                .ok_or_else(ToolError::internal)?
                .to_owned();
            Ok(DecisionInput::builder()
                .choice(choice)
                .reason(optional_field(object, "reason"))
                .alternatives_ruled_out(optional_field(object, "alternatives_ruled_out"))
                .dead_ends(optional_field(object, "dead_ends"))
                .build())
        })
        .collect()
}

fn parse_open_notes(value: &Value) -> Result<Vec<OpenNoteInput>, ToolError> {
    let items = value.as_array().ok_or_else(ToolError::internal)?;
    items
        .iter()
        .map(|entry| {
            let object = entry.as_object().ok_or_else(ToolError::internal)?;
            let kind = match object.get("kind").and_then(Value::as_str) {
                None | Some("note") => OpenNoteKind::Note,
                Some("watch_for") => OpenNoteKind::WatchFor,
                Some(_) => return Err(ToolError::internal()),
            };
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(ToolError::internal)?
                .to_owned();
            Ok(OpenNoteInput::builder()
                .kind(kind)
                .text(text)
                .if_happens(optional_field(object, "if_happens"))
                .passage(object.get("passage").map(parse_passage).transpose()?)
                .build())
        })
        .collect()
}

fn parse_passage(value: &Value) -> Result<NotePassageInput, ToolError> {
    let object = value.as_object().ok_or_else(ToolError::internal)?;
    let file = object
        .get("file")
        .and_then(Value::as_str)
        .ok_or_else(ToolError::internal)?
        .to_owned();
    let version = object
        .get("version")
        .map(|value| value.as_i64().ok_or_else(ToolError::internal))
        .transpose()?;
    let (start, end) = match object.get("lines") {
        Some(value) => {
            let lines = value.as_object().ok_or_else(ToolError::internal)?;
            let start = lines
                .get("start")
                .and_then(Value::as_i64)
                .ok_or_else(ToolError::internal)?;
            let end = lines
                .get("end")
                .and_then(Value::as_i64)
                .ok_or_else(ToolError::internal)?;
            (Some(start), Some(end))
        }
        None => (None, None),
    };
    let quote = object
        .get("quote")
        .and_then(Value::as_str)
        .ok_or_else(ToolError::internal)?
        .to_owned();
    Ok(NotePassageInput::builder()
        .file(file)
        .version(version)
        .start(start)
        .end(end)
        .quote(quote)
        .build())
}

fn parse_confidence(value: &Value) -> Result<ResultConfidence, ToolError> {
    let object = value.as_object().ok_or_else(ToolError::internal)?;
    let level = match object.get("level").and_then(Value::as_str) {
        Some("high") => ConfidenceLevel::High,
        Some("medium") => ConfidenceLevel::Medium,
        Some("low") => ConfidenceLevel::Low,
        _ => return Err(ToolError::internal()),
    };
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(ToolError::internal)?
        .to_owned();
    Ok(ResultConfidence::builder()
        .level(level)
        .reason(reason)
        .build())
}

pub(crate) fn parse_goal_id(value: &Value, allow_unfiled: bool) -> Result<String, ToolError> {
    let Some(raw) = value.as_str() else {
        return Err(ToolError::validation_field(
            "goal_id",
            "invalid",
            "`goal_id` takes a goal's ID from list_goals or get_goal.",
        ));
    };
    if allow_unfiled && raw == "unfiled" {
        return Ok(raw.to_owned());
    }
    refuse_goal_key(raw)?;
    if canonical_uuid(raw).is_none() {
        return Err(ToolError::validation_field(
            "goal_id",
            "invalid",
            "`goal_id` takes a goal's ID from list_goals or get_goal.",
        ));
    }
    Ok(raw.to_owned())
}

/// A goal's key would otherwise read as a goal that doesn't exist.
fn refuse_goal_key(value: &str) -> Result<(), ToolError> {
    let is_key = value.strip_prefix("G-").is_some_and(|number| {
        number
            .parse::<u64>()
            .is_ok_and(|parsed| parsed > 0 && parsed.to_string() == number)
    });
    if !is_key {
        return Ok(());
    }
    Err(ToolError::validation_field(
        "goal_id",
        "invalid",
        &format!(
            "`goal_id` was given \"{value}\", a goal's key. Pass the goal's ID, which list_goals gives."
        ),
    ))
}

fn optional_field(object: &JsonObject, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn is_goal_anchor_id_or_key(raw: &str) -> bool {
    canonical_uuid(raw).is_some()
        || lorebay_core::decode_task_id(raw).is_some()
        || raw
            .strip_prefix('M')
            .and_then(|rest| rest.parse::<i64>().ok())
            .is_some_and(|n| n >= 1)
        || raw
            .strip_prefix("D-")
            .and_then(|rest| rest.parse::<i64>().ok())
            .is_some_and(|n| n >= 1)
}
