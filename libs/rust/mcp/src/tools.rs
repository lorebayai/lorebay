use lorebay_core::{
    AcceptTaskInput, CallTarget, Caller, DeclineTaskInput, FileStreams, LibraryState,
    ListedDirectoryPerson, NewTask, NotMeTaskInput, Page, PersonGrants, ReturnTaskInput, SpaceNews,
    SpaceRoleCap, SpaceRoleCaps, TaskError, TaskGroups, TaskPluginOfferHint, TaskRead, TaskState,
    TaskTarget, TaskTitle, TaskVerdictOutcome, TaskWrite, Write, WriteOperation, accept_task,
    add_checkpoint, cancel_task, change_task, claim_task, create_task, decline_task,
    decode_task_id, encode_task_id, finish_task_transition, goals_to_file_under,
    list_arrivals_with_news, list_directory_people, list_space_members, list_spaces_filtered,
    list_task_groups, not_me_task, plan_task, read_checkpoint, read_review_outcome, read_space,
    read_task_by_id, read_task_history, read_task_outline_text, read_task_take_back,
    read_task_verdict, read_verified_item, resolve_result_passages, resolve_verified_item_id,
    return_task, review_task, take_over_task, verify_task,
};
use lorebay_http::WriteResult;
use rmcp::model::{CallToolResult, ContentBlock};
use serde::Serialize;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::arguments::Arguments;
use super::catalog::{OwnedCallTarget, ToolName, WORK_FILE_NOTE};
use super::error::ToolError;
use super::idempotency::{
    Written, find_repeat, first_id, record_id, recorded, recorded_ids, write_once,
};
use super::request_card::ReadMode;

mod files;
mod goals;
pub(super) mod knowledge;
mod links;
mod personal_context;

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive tool dispatch keeps every tool explicit"
)]
pub(super) async fn call(
    state: &LibraryState,
    (streams, offer_hint): (&FileStreams, Option<&TaskPluginOfferHint>),
    caller: &Caller,
    (name, delivery_target, read_mode): (ToolName, &mut Option<OwnedCallTarget>, ReadMode),
    arguments: Arguments,
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    // Boxed, or every arm's future would sit in this function's stack frame.
    let result = match name {
        ToolName::GetGoal => Box::pin(goals::read(state, caller, &arguments)).await,
        ToolName::GetLink => Box::pin(links::open(state, caller, &arguments)).await,
        ToolName::ListGoals => Box::pin(goals::list(state, caller, &arguments)).await,
        ToolName::PursueGoal => Box::pin(goals::pursue(state, caller, &arguments)).await,
        ToolName::JoinGoal => Box::pin(goals::join(state, caller, &arguments)).await,
        ToolName::BindGoal => Box::pin(goals::bind(state, caller, &arguments)).await,
        ToolName::GetGoalOutline => Box::pin(goals::outline(state, caller, &arguments)).await,
        ToolName::GetGoalHistory => Box::pin(goals::history(state, caller, &arguments)).await,
        ToolName::GetGoalBearings => Box::pin(goals::bearings(state, caller, &arguments)).await,
        ToolName::GetGoalDeadEnds => Box::pin(goals::dead_ends(state, caller, &arguments)).await,
        ToolName::GetGoalDoneCondition => {
            Box::pin(goals::done_condition(state, caller, &arguments)).await
        }
        ToolName::ReleaseGoal => Box::pin(goals::release(state, caller, &arguments)).await,
        ToolName::AddFinding => Box::pin(goals::add_finding(state, caller, &arguments)).await,
        ToolName::AddGoalUpdate => {
            Box::pin(goals::add_goal_update(state, caller, &arguments)).await
        }
        ToolName::AddSpendReport => {
            Box::pin(goals::add_spend_report(state, caller, &arguments)).await
        }
        ToolName::AddRound => Box::pin(goals::add_round(state, caller, &arguments)).await,
        ToolName::RevisePlan => Box::pin(goals::revise_plan(state, caller, &arguments)).await,
        ToolName::SuggestGoal => Box::pin(goals::suggest(state, caller, &arguments)).await,
        ToolName::ApproveGoal => Box::pin(goals::approve(state, caller, &arguments)).await,
        ToolName::DeclineGoal => Box::pin(goals::decline(state, caller, &arguments)).await,
        ToolName::ProposeGoalChange => {
            let (body, raised) = Box::pin(goals::propose_change(state, caller, &arguments)).await?;
            return Ok((CallToolResult::structured(body), raised));
        }
        ToolName::ProposeGoal => {
            return Box::pin(goals::propose(state, caller, &arguments)).await;
        }
        ToolName::ConfirmGoal => Box::pin(goals::confirm(state, caller, &arguments)).await,
        ToolName::AckGoal => Box::pin(goals::ack(state, caller, &arguments)).await,
        ToolName::AcceptGoal => Box::pin(goals::accept(state, caller, &arguments)).await,
        ToolName::OfferGoal => Box::pin(goals::offer(state, caller, &arguments)).await,
        ToolName::AnswerGoal => Box::pin(goals::answer(state, caller, &arguments)).await,
        ToolName::BlockGoal => Box::pin(goals::block(state, caller, &arguments)).await,
        ToolName::NotYetGoal => Box::pin(goals::not_yet(state, caller, &arguments)).await,
        ToolName::ListSpaces => Box::pin(spaces(state, caller, &arguments)).await,
        ToolName::GetSpace => Box::pin(space(state, caller, &arguments)).await,
        ToolName::ListMembers => Box::pin(members(state, caller, &arguments)).await,
        ToolName::ListPeople => Box::pin(people(state, caller, &arguments)).await,
        ToolName::AskApproval | ToolName::AskQuestion | ToolName::OfferTask => {
            return Box::pin(knowledge::ask(state, caller, name, &arguments)).await;
        }
        ToolName::SuggestTask => Box::pin(suggest(state, caller, &arguments)).await,
        ToolName::ReadBackSuggestion => {
            Box::pin(read_back_suggestion(state, caller, &arguments)).await
        }
        ToolName::CorrectSuggestion => {
            Box::pin(correct_suggestion(state, caller, &arguments)).await
        }
        ToolName::WithdrawSuggestion => {
            Box::pin(withdraw_suggestion(state, caller, &arguments)).await
        }
        ToolName::AddressSuggestion => {
            Box::pin(address_suggestion(state, caller, &arguments)).await
        }
        ToolName::DeclineSuggestion => {
            Box::pin(decline_suggestion(state, caller, &arguments)).await
        }
        ToolName::StartTask => Box::pin(start(state, caller, &arguments)).await,
        ToolName::CreateTask => Box::pin(create(state, caller, &arguments)).await,
        ToolName::ChangeTask => Box::pin(change(state, streams, caller, &arguments)).await,
        ToolName::FinishTask => {
            return Box::pin(finish(state, streams, caller, (&arguments, offer_hint))).await;
        }
        ToolName::CancelTask => Box::pin(cancel(state, caller, &arguments)).await,
        ToolName::ClaimTask => {
            return Box::pin(hold(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::ReviewTask => return Box::pin(review(state, caller, &arguments)).await,
        ToolName::AcceptTask | ToolName::ReturnTask | ToolName::DeclineTask => {
            Box::pin(verdict(state, caller, &arguments, name)).await
        }
        ToolName::VerifyTask => Box::pin(verify(state, caller, &arguments)).await,
        ToolName::ListTasks => Box::pin(tasks(state, caller, &arguments)).await,
        ToolName::GetTask => Box::pin(task(state, caller, &arguments)).await,
        ToolName::GetTaskHistory => Box::pin(history(state, caller, &arguments)).await,
        ToolName::GetTaskOutline => Box::pin(outline_text(state, caller, &arguments)).await,
        ToolName::AddCheckpoint => Box::pin(append(state, streams, caller, &arguments)).await,
        ToolName::UploadAgentFile => {
            Box::pin(files::upload(state, streams, caller, &arguments)).await
        }
        ToolName::LinkFile => Box::pin(files::link(state, caller, &arguments)).await,
        ToolName::ListArrivals => {
            return Box::pin(arrivals(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::ListFiles => Box::pin(files::list(state, caller, &arguments)).await,
        ToolName::GetFile => Box::pin(files::read(state, streams, caller, &arguments)).await,
        ToolName::GetAgentFileUrl => Box::pin(files::download_url(state, caller, &arguments)).await,
        ToolName::ListKnowledge => Box::pin(knowledge::list(state, caller, &arguments)).await,
        ToolName::GetKnowledge => Box::pin(knowledge::read(state, caller, &arguments)).await,
        ToolName::ProposeKnowledge => {
            return Box::pin(knowledge::propose(state, caller, &arguments)).await;
        }
        ToolName::ListPersonRequests => {
            Box::pin(knowledge::person_requests(state, caller, &arguments)).await
        }
        ToolName::RevisePersonRequest => {
            return Box::pin(knowledge::revise(state, caller, &arguments)).await;
        }
        ToolName::ApproveKnowledge => {
            return Box::pin(knowledge::approve(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::NotMeKnowledge => {
            return Box::pin(knowledge::take_back(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::UpToDateKnowledge => {
            return Box::pin(knowledge::mark_up_to_date(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::DeclineKnowledge => {
            return Box::pin(knowledge::decline(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::NotMeTask => Box::pin(take_back_task(state, caller, &arguments)).await,
        ToolName::NotMeRequest => {
            return Box::pin(knowledge::not_me(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::AnswerRequest | ToolName::DeclineRequest => {
            return Box::pin(knowledge::decide_request(state, caller, name, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::WithdrawRequest => {
            return Box::pin(knowledge::withdraw(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::GetPersonRequest => {
            return Box::pin(knowledge::person_request(
                state,
                caller,
                &arguments,
                delivery_target,
                read_mode,
            ))
            .await
            .map(|r| (r, None));
        }
        ToolName::GetPersonalContext => {
            return Box::pin(personal_context::get(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::SetPersonalContext => {
            return Box::pin(personal_context::set(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
        ToolName::ProposePersonalContext => {
            return Box::pin(personal_context::propose(state, caller, &arguments))
                .await
                .map(|r| (r, None));
        }
    }?;
    Ok((CallToolResult::structured(result), None))
}

async fn arrivals(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let seen = arguments.optional_string("seen");
    let list = list_arrivals_with_news(state, caller, seen.as_deref()).await?;
    let others = list.news.as_ref().map(SpaceNews::text);
    let mut result = CallToolResult::structured(value(list)?);
    result.content.extend(others.map(ContentBlock::text));
    Ok(result)
}

async fn people(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let options = arguments.people(state.settings().core.filter_ids)?;
    let page = list_directory_people(state, caller, options).await?;
    let caps = page.space_role_caps;
    let items = page
        .items
        .into_iter()
        .map(|item| PersonListItemResponse::new(item, caps))
        .collect::<Vec<_>>();
    value(
        PeopleListResponse::builder()
            .items(items)
            .total(page.total)
            .next_cursor(page.next_cursor)
            .build(),
    )
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PeopleListResponse {
    items: Vec<PersonListItemResponse>,
    total: u64,
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonListItemResponse {
    id: String,
    username: String,
    name: String,
    role: Option<String>,
    added_at: i64,
    removed_at: Option<i64>,
    left: Option<bool>,
    agents: u64,
    photo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    space_role_cap: Option<Option<SpaceRoleCap>>,
    #[serde(flatten)]
    grants: Option<PersonGrants>,
}

impl PersonListItemResponse {
    fn new(item: ListedDirectoryPerson, caps: SpaceRoleCaps) -> Self {
        Self::builder()
            .id(item.person.id)
            .username(item.person.username)
            .name(item.person.name)
            .role(item.role)
            .added_at(item.person.created_at)
            .removed_at(item.person.removed_at)
            .left(item.person.removed_at.map(|_| item.person.left))
            .agents(item.agents)
            .photo(None)
            .space_role_cap(caps.field(item.person.space_role_cap))
            .grants(item.grants)
            .build()
    }
}

async fn spaces(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let mut page = page_response(
        list_spaces_filtered(
            state,
            caller,
            arguments.page()?,
            arguments.spaces_q()?.as_ref(),
            (arguments.spaces_view()?, arguments.spaces_visibility()?),
        )
        .await?,
    )?;
    if let Some(items) = page["items"].as_array_mut() {
        for item in items {
            describe_caller(item, caller);
        }
    }
    Ok(page)
}

fn describe_caller(space: &mut Value, caller: &Caller) {
    space["caller_person_id"] = json!(caller.person_id());
    // An agent reads `agent_role` as its own role; the space's setting stays in `settings`.
    space["agent_role"] = space["role"].clone();
}

async fn members(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    value(
        list_space_members(
            state,
            caller,
            &arguments.space_id()?,
            arguments.page()?,
            arguments.member_filters()?,
        )
        .await?,
    )
}

async fn space(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let mut result = value(read_space(state, caller, &arguments.space_id()?).await?)?;
    describe_caller(&mut result, caller);
    Ok(result)
}

async fn start(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    start_or_plan(state, caller, arguments, None).await
}

async fn create(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let parent = arguments.string("parent")?;
    start_or_plan(state, caller, arguments, Some(parent)).await
}

async fn start_or_plan(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
    parent: Option<String>,
) -> Result<Value, ToolError> {
    let title = TaskTitle::try_from(arguments.string("title")?)
        .map_err(|error| ToolError::task_text("title", error))?;
    let space = arguments.space_id()?;
    let goal = if parent.is_none() {
        arguments.optional_goal_id(false)?
    } else {
        None
    };
    let operation = if parent.is_some() {
        WriteOperation::CreateTask
    } else {
        WriteOperation::StartTask
    };
    let call = arguments.write_call(caller, operation, CallTarget::Space(&space));
    // start_task's schema takes none of these, so only create_task sends them.
    let new_task = NewTask::builder()
        .title(title)
        .goal(goal)
        .brief(arguments.optional_string("brief"))
        .blocked_by(arguments.optional_task_ids("blocked_by")?)
        .knowledge(
            arguments
                .optional_string_list("knowledge")?
                .unwrap_or_default(),
        )
        .build();
    let written = write_once(state, call, async |write| {
        let created = if let Some(parent) = parent.as_deref() {
            plan_task(write, caller, &space, parent, new_task).await?
        } else {
            create_task(write, caller, &space, new_task).await?
        };
        let id = task_record(created.task_id.expose())?;
        let task = created.into_task_write(write, caller).await?;
        Ok::<_, ToolError>((task, recorded(id)))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?;
            TaskWrite {
                reviewer_note: None,
                read: read_task_by_id(state, caller, &encode_task_id(id), None).await?,
                removed: Vec::new(),
                say: None,
                address: None,
                review_request: None,
            }
        }
    };
    finish_start_or_plan(state, caller, parent.is_none(), task).await
}

async fn finish_start_or_plan(
    state: &LibraryState,
    caller: &Caller,
    started: bool,
    task: TaskWrite,
) -> Result<Value, ToolError> {
    let offer_space =
        (started && task.read.task.goal.is_none()).then(|| task.read.space.id.clone());
    let mut answer = task_write_response(task)?;
    if let Some(space_id) = offer_space {
        let (goals, more) = goals_to_file_under(state, caller, &space_id).await;
        if !goals.is_empty() {
            answer["goals_to_file_under"] = json!(goals);
        }
        if more {
            answer["more_goals"] = json!(true);
        }
    }
    Ok(answer)
}

async fn resolve_if_fresh(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    (arguments, operation): (&Arguments, WriteOperation),
    result: Option<&mut lorebay_core::TaskResultInput>,
) -> Result<(), ToolError> {
    let Some(result) = result.filter(|result| result.needs_passage_lookup()) else {
        return Ok(());
    };
    let task_id = arguments.string("task_id")?;
    let call = arguments.write_call(caller, operation, target(&task_id));
    if find_repeat::<ToolError>(state, &call).await?.is_none() {
        resolve_result_passages(
            (state, streams),
            caller,
            operation,
            target(&task_id),
            result,
        )
        .await?;
    }
    Ok(())
}

async fn change(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let mut changes = arguments.change_task()?;
    changes.validate()?;
    let call = (arguments, WriteOperation::ChangeTask);
    resolve_if_fresh((state, streams), caller, call, changes.result.as_mut()).await?;
    let read = write_task(
        state,
        caller,
        arguments,
        WriteOperation::ChangeTask,
        async |write: &mut Write<'_>, target: TaskTarget<'_>| {
            change_task(write, caller, target, changes).await
        },
    )
    .await?;
    task_write_response(read)
}

async fn finish(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    (arguments, offer_hint): (&Arguments, Option<&TaskPluginOfferHint>),
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    let task_id = arguments.task_id()?;
    let mut input = arguments.finish_task()?;
    input.validate()?;
    let call = (arguments, WriteOperation::FinishTask);
    resolve_if_fresh((state, streams), caller, call, input.result.as_mut()).await?;
    let call = arguments.write_call(caller, WriteOperation::FinishTask, target(&task_id));
    let (read, changed) = match write_once(state, call, async |write| {
        let (read, changed) = Box::pin(finish_task_transition(
            write,
            caller,
            target(&task_id),
            input,
        ))
        .await?;
        let id = task_record(read.read.task.task_id.expose())?;
        Ok::<_, ToolError>(((read, changed), recorded(id)))
    })
    .await?
    {
        Written::First(result) => result,
        Written::Repeated(_) => (repeated_task_write(state, caller, &task_id).await?, false),
    };
    if changed
        && read.read.task.state == TaskState::Done
        && caller.agent.is_some()
        && let Some(hint) = offer_hint.filter(|hint| hint.is_pending())
    {
        hint.mark_completed(read.read.space.name.clone());
    }
    let review_request = read.review_request;
    Ok((
        CallToolResult::structured(task_write_response(read)?),
        review_request,
    ))
}

async fn cancel(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let input = arguments.cancel_task()?;
    let read = write_task(
        state,
        caller,
        arguments,
        WriteOperation::CancelTask,
        async |write: &mut Write<'_>, target: TaskTarget<'_>| {
            cancel_task(write, caller, target, input).await
        },
    )
    .await?;
    task_write_response(read)
}

async fn tasks(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let query = arguments.tasks()?;
    let options = arguments.task_page()?;
    groups_response(list_task_groups(state, caller, &arguments.space_id()?, options, query).await?)
}

async fn task(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    task_response(
        read_task_by_id(
            state,
            caller,
            &arguments.task_id()?,
            arguments.include(caller)?,
        )
        .await?,
    )
}

fn task_write_response(read: TaskWrite) -> Result<Value, ToolError> {
    let TaskWrite {
        read,
        removed,
        say,
        address,
        reviewer_note,
        review_request: _,
    } = read;
    let task_title = read.task.title.clone();
    let mut response = task_response(read)?;
    if !removed.is_empty() {
        response["removed"] = value(removed)?;
    }
    if let Some(say) = say {
        response["say"] = json!(say);
    }
    if let Some(note) = reviewer_note {
        response["reviewer_note"] = json!(note);
    }
    if let Some(address) = address {
        response["address"] = json!(address);
    }
    response["task_title"] = json!(task_title);
    value(WriteResult::done(response))
}

async fn history(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let page = arguments.history_page();
    value(read_task_history(state, caller, target(&task_id), page).await?)
}

async fn outline_text(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let input = arguments.task_outline_text();
    value(read_task_outline_text(state, caller, target(&task_id), input).await?)
}

async fn append(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let mut input = arguments.checkpoint()?;
    let call = (arguments, WriteOperation::AddCheckpoint);
    resolve_if_fresh((state, streams), caller, call, input.result.as_mut()).await?;
    let call = arguments.write_call(caller, WriteOperation::AddCheckpoint, target(&task_id));
    let written = write_once(state, call, async |write| {
        let checkpoint = add_checkpoint(write, caller, target(&task_id), input).await?;
        let id = record_id(&checkpoint.checkpoint.id)?;
        let mut ids = vec![id];
        for source in &checkpoint.used_task_ids {
            ids.push(decode_task_id(source).ok_or_else(ToolError::internal)?);
        }
        Ok::<_, ToolError>((checkpoint, recorded_ids(ids)))
    })
    .await?;
    let checkpoint = match written {
        Written::First(checkpoint) => checkpoint,
        Written::Repeated(outcome) => {
            let mut checkpoint =
                read_checkpoint(state, caller, &task_id, &first_id(&outcome)?.to_string()).await?;
            checkpoint.used_task_ids = outcome
                .result_ids
                .into_iter()
                .skip(1)
                .map(encode_task_id)
                .collect();
            checkpoint
        }
    };
    let mut response = value(checkpoint)?;
    response["outcome"] = json!("done");
    Ok(response)
}

async fn verify(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let (task_id, item, input) = arguments.verify_task()?;
    let mut arguments = arguments.clone();
    let item_arg = if arguments.is_keyed() {
        let item_id =
            resolve_verified_item_id(state, caller, target(&task_id), &item, input.version).await?;
        arguments.pin_verified_item(item_id)?;
        item_id.to_string()
    } else {
        item
    };
    let call = arguments.write_call(caller, WriteOperation::VerifyTask, target(&task_id));
    let written = write_once(state, call, async |write| {
        let verified = verify_task(write, caller, target(&task_id), &item_arg, input).await?;
        let id = verified.item_id;
        Ok::<_, ToolError>((verified, recorded(id)))
    })
    .await?;
    let verified = match written {
        Written::First(verified) => verified,
        Written::Repeated(outcome) => {
            read_verified_item(state, caller, &task_id, first_id(&outcome)?).await?
        }
    };
    value(WriteResult::done(verified))
}

async fn review(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<(CallToolResult, Option<Uuid>), ToolError> {
    let (task_id, input) = arguments.review_task()?;
    let call = arguments.write_call(caller, WriteOperation::ReviewTask, target(&task_id));
    let written = write_once(state, call, async |write| {
        let reviewed = review_task(write, caller, target(&task_id), input).await?;
        let mut ids = vec![reviewed.task_random_id];
        if let Some(request_id) = reviewed.request_id {
            ids.push(request_id);
        }
        Ok::<_, ToolError>((reviewed, recorded_ids(ids)))
    })
    .await?;
    let reviewed = match written {
        Written::First(reviewed) => reviewed,
        Written::Repeated(outcome) => {
            read_review_outcome(state, caller, &task_id, outcome.result_ids.get(1).copied()).await?
        }
    };
    let request_id = reviewed.request_id;
    Ok((
        CallToolResult::structured(value(WriteResult::done(reviewed))?),
        request_id,
    ))
}

#[derive(Clone)]
enum VerdictCall {
    Accept(AcceptTaskInput),
    Decline(DeclineTaskInput),
    Return(ReturnTaskInput),
}

impl VerdictCall {
    const fn operation(&self) -> WriteOperation {
        match self {
            Self::Accept(_) => WriteOperation::AcceptTask,
            Self::Return(_) => WriteOperation::ReturnTask,
            Self::Decline(_) => WriteOperation::DeclineTask,
        }
    }
}

async fn verdict(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
    tool: ToolName,
) -> Result<Value, ToolError> {
    let (task_id, input) = match tool {
        ToolName::AcceptTask => {
            let (id, input) = arguments.accept_task()?;
            (id, VerdictCall::Accept(input))
        }
        ToolName::ReturnTask => {
            let (id, input) = arguments.return_task()?;
            (id, VerdictCall::Return(input))
        }
        ToolName::DeclineTask => {
            let (id, input) = arguments.decline_task()?;
            (id, VerdictCall::Decline(input))
        }
        _ => return Err(ToolError::internal()),
    };
    let operation = input.operation();
    let call = arguments.write_call(caller, operation, target(&task_id));
    let written = write_once(state, call, async |write| {
        let outcome = match input {
            VerdictCall::Accept(input) => {
                accept_task(write, caller, target(&task_id), input).await?
            }
            VerdictCall::Return(input) => {
                return_task(write, caller, target(&task_id), input).await?
            }
            VerdictCall::Decline(input) => {
                decline_task(write, caller, target(&task_id), input).await?
            }
        };
        let id = Uuid::parse_str(&outcome.verdict.id).map_err(|_| ToolError::internal())?;
        Ok::<_, ToolError>((outcome, recorded(id)))
    })
    .await?;
    let outcome: TaskVerdictOutcome = match written {
        Written::First(outcome) => outcome,
        Written::Repeated(recorded) => {
            read_task_verdict(state, caller, &task_id, first_id(&recorded)?).await?
        }
    };
    let say = lorebay_core::relay_copy_say(state, caller, operation, &outcome.verdict.id).await?;
    let mut body = value(outcome)?;
    if let Some(say) = say {
        body["say"] = serde_json::json!(say);
    }
    Ok(body)
}

async fn take_back_task(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.string("task_id")?;
    let input = NotMeTaskInput::builder()
        .decision(arguments.string("decision")?)
        .quote(arguments.optional_string("quote"))
        .confirm(arguments.optional_bool("confirm")?)
        .preview(arguments.optional_string_list("preview")?)
        .build();
    let call = arguments.write_call(caller, WriteOperation::NotMeTask, target(&task_id));
    let outcome = match write_once(state, call, async |write| {
        let outcome = not_me_task(write, caller, target(&task_id), input).await?;
        let id = record_id(&outcome.decision)?;
        Ok::<_, ToolError>((outcome, recorded(id)))
    })
    .await?
    {
        Written::First(outcome) => outcome,
        Written::Repeated(recorded) => {
            read_task_take_back(state, caller, &task_id, first_id(&recorded)?).await?
        }
    };
    value(outcome)
}

fn target(task_id: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id,
    }
}

fn task_response(read: TaskRead) -> Result<Value, ToolError> {
    let mut result = value(read.task)?;
    result["suggestions"] = value(read.suggestions)?;
    result["waiting_requests"] = value(read.waiting_requests)?;
    result["offer"] = value(read.offer)?;
    result["files"] = value(read.files)?;
    result["space"] = value(read.space)?;
    if let Some(outline) = read.outline {
        result["outline"] = page_response(outline)?;
    }
    if let Some(preview) = read.preview {
        result["outline"] = value(preview)?;
    }
    if let Some(results) = read.results {
        result["results"] = page_response(results)?;
    }
    Ok(result)
}

fn page_response<T: Serialize>(page: Page<T>) -> Result<Value, ToolError> {
    value(
        lorebay_http::Page::builder()
            .items(page.items)
            .next_cursor(page.next_cursor)
            .build(),
    )
}

fn groups_response(tasks: TaskGroups) -> Result<Value, ToolError> {
    let mut page = page_response(Page {
        items: tasks.items,
        next_cursor: tasks.next_cursor,
    })?;
    if let Some(groups) = tasks.groups {
        page["groups"] = value(groups)?;
    }
    Ok(page)
}

fn value(data: impl Serialize) -> Result<Value, ToolError> {
    serde_json::to_value(data).map_err(|error| {
        tracing::error!(%error, "MCP result serialization failed");
        ToolError::internal()
    })
}

async fn hold(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<CallToolResult, ToolError> {
    let take_over = arguments.optional_bool("take_over")?.unwrap_or(false);
    let read = write_task(
        state,
        caller,
        arguments,
        WriteOperation::ClaimTask,
        async |write: &mut Write<'_>, target: TaskTarget<'_>| {
            let result = if take_over {
                take_over_task(write, caller, target).await
            } else {
                claim_task(write, caller, target).await
            };
            result.map(|read| TaskWrite {
                reviewer_note: None,
                read,
                removed: Vec::new(),
                say: None,
                address: None,
                review_request: None,
            })
        },
    )
    .await?;
    let mut result = CallToolResult::structured(task_response(read.read)?);
    result.content.push(ContentBlock::text(WORK_FILE_NOTE));
    Ok(result)
}

async fn write_task(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
    operation: WriteOperation,
    write: impl AsyncFnOnce(&mut Write<'_>, TaskTarget<'_>) -> Result<TaskWrite, TaskError> + Clone,
) -> Result<TaskWrite, ToolError> {
    let task_id = arguments.string("task_id")?;
    let call = arguments.write_call(caller, operation, target(&task_id));
    match write_once(state, call, async |context| {
        // Inline, these futures overflow a 2 MiB worker stack in debug builds.
        let read = Box::pin(write(context, target(&task_id))).await?;
        let id = task_record(read.read.task.task_id.expose())?;
        Ok::<_, ToolError>((read, recorded(id)))
    })
    .await?
    {
        Written::First(read) => Ok(read),
        Written::Repeated(_) => repeated_task_write(state, caller, &task_id).await,
    }
}

async fn repeated_task_write(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
) -> Result<TaskWrite, ToolError> {
    Ok(TaskWrite {
        reviewer_note: None,
        read: read_task_by_id(state, caller, task_id, None).await?,
        removed: Vec::new(),
        say: None,
        address: None,
        review_request: None,
    })
}

fn task_record(task_id: &str) -> Result<Uuid, ToolError> {
    decode_task_id(task_id).ok_or_else(ToolError::internal)
}

async fn suggest(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let task_id = arguments.task_id()?;
    let input = arguments.suggestion()?;
    let call = arguments.write_call(caller, WriteOperation::SuggestTask, target(&task_id));
    let written = write_once(state, call, async |write| {
        let sent = lorebay_core::suggest_task(write, caller, target(&task_id), input).await?;
        let id = record_id(&sent.id)?;
        Ok::<_, ToolError>((sent, recorded(id)))
    })
    .await?;
    let sent = match written {
        Written::First(sent) => sent,
        Written::Repeated(outcome) => read_task_by_id(state, caller, &task_id, None)
            .await?
            .suggestions
            .into_iter()
            .filter_map(|item| match item {
                lorebay_core::RequestRead::Full(sent) => Some(sent),
                lorebay_core::RequestRead::Waiting { .. } => None,
            })
            .find(|sent| first_id(&outcome).is_ok_and(|id| id.to_string() == sent.id))
            .ok_or_else(ToolError::internal)?,
    };
    let mut response = value(sent)?;
    response["outcome"] = json!("done");
    Ok(response)
}

#[derive(Clone)]
enum SuggestionAction {
    Address(String),
    Decline(String),
    ReadBack(String),
    Withdraw,
}

impl SuggestionAction {
    fn operation(&self) -> WriteOperation {
        match self {
            Self::Address(_) => WriteOperation::AddressSuggestion,
            Self::Decline(_) => WriteOperation::DeclineSuggestion,
            Self::ReadBack(_) => WriteOperation::ReadBackSuggestion,
            Self::Withdraw => WriteOperation::WithdrawSuggestion,
        }
    }

    async fn apply(
        self,
        write: &mut lorebay_core::Write<'_>,
        caller: &Caller,
        target: lorebay_core::SuggestionTarget<'_>,
    ) -> Result<lorebay_core::RequestRead<lorebay_core::Suggestion>, ToolError> {
        Ok(match self {
            Self::Withdraw => lorebay_core::withdraw_suggestion(write, caller, target).await?,
            Self::Address(by) => {
                lorebay_core::address_suggestion(
                    write,
                    caller,
                    target,
                    lorebay_core::AddressSuggestionInput { by },
                )
                .await?
            }
            Self::Decline(reason) => {
                lorebay_core::decline_suggestion(
                    write,
                    caller,
                    target,
                    lorebay_core::DeclineSuggestionInput { reason },
                )
                .await?
            }
            Self::ReadBack(as_line) => {
                lorebay_core::read_back_suggestion(
                    write,
                    caller,
                    target,
                    lorebay_core::ReadBackSuggestionInput { as_line },
                )
                .await?
            }
        })
    }
}

async fn read_back_suggestion(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let suggestion_id = arguments.string("suggestion_id")?;
    let as_line = arguments.string("as")?;
    run_suggestion_tool(
        state,
        caller,
        arguments,
        &suggestion_id,
        SuggestionAction::ReadBack(as_line),
    )
    .await
}

async fn correct_suggestion(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let suggestion_id = arguments.string("suggestion_id")?;
    let words = arguments.string("words")?;
    let target = lorebay_core::SuggestionTarget {
        path_space: None,
        suggestion_id: &suggestion_id,
    };
    let call = arguments.write_call(caller, WriteOperation::CorrectSuggestion, target);
    let written = write_once(state, call, async |write| {
        let sent = lorebay_core::correct_suggestion(
            write,
            caller,
            target,
            lorebay_core::CorrectSuggestionInput { words },
        )
        .await?;
        let id = record_id(&sent.id)?;
        Ok::<_, ToolError>((sent, recorded(id)))
    })
    .await?;
    let sent = match written {
        Written::First(sent) => sent,
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?.to_string();
            match lorebay_core::read_suggestion(
                state,
                caller,
                lorebay_core::SuggestionTarget {
                    path_space: None,
                    suggestion_id: &id,
                },
            )
            .await?
            {
                lorebay_core::RequestRead::Full(sent) => sent,
                lorebay_core::RequestRead::Waiting { .. } => return Err(ToolError::internal()),
            }
        }
    };
    let mut response = value(sent)?;
    response["outcome"] = json!("done");
    Ok(response)
}

async fn withdraw_suggestion(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let suggestion_id = arguments.string("suggestion_id")?;
    run_suggestion_tool(
        state,
        caller,
        arguments,
        &suggestion_id,
        SuggestionAction::Withdraw,
    )
    .await
}

async fn address_suggestion(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let suggestion_id = arguments.string("suggestion_id")?;
    let by = arguments.string("by")?;
    run_suggestion_tool(
        state,
        caller,
        arguments,
        &suggestion_id,
        SuggestionAction::Address(by),
    )
    .await
}

async fn decline_suggestion(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    let suggestion_id = arguments.string("suggestion_id")?;
    let reason = arguments.string("reason")?;
    run_suggestion_tool(
        state,
        caller,
        arguments,
        &suggestion_id,
        SuggestionAction::Decline(reason),
    )
    .await
}

async fn run_suggestion_tool(
    state: &LibraryState,
    caller: &Caller,
    arguments: &Arguments,
    suggestion_id: &str,
    action: SuggestionAction,
) -> Result<Value, ToolError> {
    let target = lorebay_core::SuggestionTarget {
        path_space: None,
        suggestion_id,
    };
    let call = arguments.write_call(caller, action.operation(), target);
    let written = write_once(state, call, async |write| {
        let updated = action.clone().apply(write, caller, target).await?;
        let id = record_id(suggestion_id)?;
        Ok::<_, ToolError>((updated, recorded(id)))
    })
    .await?;
    let updated = match written {
        Written::First(updated) => updated,
        Written::Repeated(outcome) => {
            let id = first_id(&outcome)?.to_string();
            lorebay_core::read_suggestion(
                state,
                caller,
                lorebay_core::SuggestionTarget {
                    path_space: None,
                    suggestion_id: &id,
                },
            )
            .await?
        }
    };
    let mut response = value(updated)?;
    response["outcome"] = json!("done");
    Ok(response)
}
