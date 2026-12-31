use std::slice::from_ref;

use lorebay_messages::{Value, message};
use sea_orm::{DatabaseTransaction, Set};
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::person_request_apply::{StepUpWait, waiting_person_name};
use super::person_requests::is_asking_agent;
use super::request_ask::{
    approval_page, clean_text, inbox_with_request, invalid, is_step_up_page_only,
    space_goal_destination, space_request_destination, space_task_destination, unapprovable,
};
use super::request_decide::named_request;
use super::short_links::request_short_link;
use super::{PersonRequestError, agent_join_destination, agent_only, people_names};
use crate::domain::control_operations::{ControlRequest, of as control_operation_of};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{
    space_goal, space_knowledge, space_member_suggestion, space_person_request,
    space_request_relay, space_task,
};
use crate::repository::{
    PersonRepository, RequestRelayRepository, SpaceRepository, TaskRepository,
};
use crate::{
    ActorChannel, Caller, CallerError, LibraryState, RelaySignIn, TextSanitizer, Write, messages,
};

/// Proposal, decision, act, the approved entry version and the mapped option.
pub(super) type RelayedDecision = (
    Option<Uuid>,
    Uuid,
    RelayAct,
    Option<(Uuid, i64)>,
    Option<Uuid>,
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RelayAct {
    AcceptGoal,
    AcceptTask,
    AckGoal,
    Answer,
    AnswerGoal,
    Approve,
    ApproveGoal,
    ApproveRequest,
    ConfirmGoal,
    CorrectSuggestion,
    Decide,
    Decline,
    DeclineGoal,
    DeclineRequest,
    DeclineTask,
    NotYetGoal,
    OfferGoal,
    ReturnTask,
    SuggestGoal,
    SuggestTask,
    TakeBack,
    UpToDate,
    WithdrawSuggestion,
}

impl RelayAct {
    fn dismisses(self, target: RelayTarget<'_>) -> bool {
        let request = match target {
            RelayTarget::Request(row) => Some(row),
            RelayTarget::Goal { request, .. } => request,
            _ => None,
        };
        request.is_some_and(|row| {
            (self == Self::DeclineRequest && row.kind == "question")
                || (self == Self::DeclineGoal && row.reverses_decision.is_some())
        })
    }
    pub(super) fn does(self, target: RelayTarget<'_>) -> &'static str {
        if self.dismisses(target) {
            return "dismisses it";
        }
        match self {
            Self::AcceptTask | Self::AcceptGoal => "accepts it",
            Self::AckGoal => "acknowledges it",
            Self::OfferGoal => "offers it",
            Self::Answer | Self::AnswerGoal | Self::NotYetGoal => "answers it",
            Self::Approve | Self::ApproveGoal | Self::ApproveRequest => "approves it",
            Self::ConfirmGoal => "confirms it",
            Self::Decide => "decides it",
            Self::Decline | Self::DeclineGoal | Self::DeclineRequest | Self::DeclineTask => {
                "declines it"
            }
            Self::ReturnTask => "returns it",
            Self::SuggestGoal | Self::SuggestTask => "sends it",
            Self::CorrectSuggestion => "corrects it",
            Self::TakeBack => "takes it back",
            Self::UpToDate => "marks it up to date",
            Self::WithdrawSuggestion => "withdraws it",
        }
    }
    fn verb(self, target: RelayTarget<'_>) -> &'static str {
        if self.dismisses(target) {
            return "dismissed";
        }
        match self {
            Self::AcceptTask | Self::AcceptGoal => "accepted",
            Self::AckGoal => "acknowledged",
            Self::OfferGoal => "offered",
            Self::Answer | Self::AnswerGoal | Self::NotYetGoal => "answered",
            Self::Approve | Self::ApproveGoal | Self::ApproveRequest => "approved",
            Self::ConfirmGoal => "confirmed",
            Self::Decide => "decided",
            Self::Decline | Self::DeclineGoal | Self::DeclineRequest | Self::DeclineTask => {
                "declined"
            }
            Self::ReturnTask => "returned",
            Self::SuggestGoal | Self::SuggestTask => "sent",
            Self::CorrectSuggestion => "corrected",
            Self::TakeBack => "taken back",
            Self::UpToDate => "marked up to date",
            Self::WithdrawSuggestion => "withdrawn",
        }
    }
    fn operation(self) -> Option<&'static str> {
        match self {
            Self::AcceptTask => Some("accept_task"),
            Self::AckGoal => Some("ack_goal"),
            Self::AcceptGoal => Some("accept_goal"),
            Self::OfferGoal => Some("offer_goal"),
            Self::Answer => Some("answer_request"),
            Self::AnswerGoal => Some("answer_goal"),
            Self::Approve => Some("approve_knowledge"),
            Self::ApproveGoal => Some("approve_goal"),
            Self::DeclineGoal => Some("decline_goal"),
            Self::ApproveRequest => Some("approve_request"),
            Self::ConfirmGoal => Some("confirm_goal"),
            Self::Decline => Some("decline_knowledge"),
            Self::DeclineRequest => Some("decline_request"),
            Self::DeclineTask => Some("decline_task"),
            Self::NotYetGoal => Some("not_yet_goal"),
            Self::ReturnTask => Some("return_task"),
            Self::UpToDate => Some("up_to_date_knowledge"),
            Self::CorrectSuggestion
            | Self::Decide
            | Self::SuggestGoal
            | Self::SuggestTask
            | Self::TakeBack
            | Self::WithdrawSuggestion => None,
        }
    }
}

/// What a relay decides, which words its refusals.
#[derive(Clone, Copy, Debug)]
pub(super) enum RelayTarget<'a> {
    Entry(&'a space_person_request::Model, &'a space_knowledge::Model),
    Goal {
        goal: &'a space_goal::Model,
        request: Option<&'a space_person_request::Model>,
    },
    GoalSuggestion(&'a space_goal::Model, &'a space_member_suggestion::Model),
    Mark(&'a space_knowledge::Model),
    Request(&'a space_person_request::Model),
    Result {
        task: &'a space_task::Model,
        version: i64,
        request: Option<&'a space_person_request::Model>,
    },
    Suggestion(&'a space_task::Model, &'a space_member_suggestion::Model),
    Task(&'a space_task::Model),
}

impl<'a> RelayTarget<'a> {
    fn space(self) -> Result<Uuid, PersonRequestError> {
        match self {
            Self::Entry(_, entry) => Ok(entry.space_id),
            Self::Goal { goal, .. } | Self::GoalSuggestion(goal, _) => Ok(goal.space_id),
            Self::Mark(entry) => Ok(entry.space_id),
            Self::Request(row) => row.space_id.ok_or(PersonRequestError::NotFound),
            Self::Result { task, .. } | Self::Suggestion(task, _) | Self::Task(task) => {
                Ok(task.space_id)
            }
        }
    }

    fn tenant(self) -> Uuid {
        match self {
            Self::Entry(parent, _) | Self::Request(parent) => parent.tenant_id,
            Self::Goal { goal, .. } | Self::GoalSuggestion(goal, _) => goal.tenant_id,
            Self::Mark(entry) => entry.tenant_id,
            Self::Result { task, .. } | Self::Suggestion(task, _) | Self::Task(task) => {
                task.tenant_id
            }
        }
    }

    fn request(self) -> Option<&'a space_person_request::Model> {
        match self {
            Self::Entry(parent, _) | Self::Request(parent) => Some(parent),
            Self::Goal { request, .. } | Self::Result { request, .. } => request,
            Self::GoalSuggestion(..) | Self::Mark(_) | Self::Suggestion(..) | Self::Task(_) => None,
        }
    }

    fn quote_location(self) -> Result<String, PersonRequestError> {
        let key = target_key(self)?;
        Ok(format!("{key}'s relay quote"))
    }
}

fn target_key(target: RelayTarget<'_>) -> Result<String, PersonRequestError> {
    Ok(match target {
        RelayTarget::Goal { goal, .. } => format_key(KeyKind::Goal, goal.number),
        RelayTarget::Mark(entry) => format_key(KeyKind::Knowledge, entry.number),
        RelayTarget::Result { task, .. } | RelayTarget::Task(task) => {
            format_key(KeyKind::Task, task.number)
        }
        RelayTarget::GoalSuggestion(_, suggestion) | RelayTarget::Suggestion(_, suggestion) => {
            format_key(KeyKind::Suggestion, suggestion.number)
        }
        RelayTarget::Entry(parent, _) | RelayTarget::Request(parent) => format_key(
            KeyKind::Request,
            parent
                .number
                .ok_or_else(|| anyhow::anyhow!("Missing request number"))?,
        ),
    })
}

pub(super) struct RelayContext {
    pub sign_in: RelaySignIn,
    pub quote: Option<String>,
    pub channel: &'static str,
    pub removed: Vec<String>,
}

pub(super) struct RelayWords {
    pub prefix: String,
    pub person: String,
    /// Absent where this server shows no page for an Approval.
    pub link: Option<String>,
    pub agent: String,
}

impl RelayWords {
    /// " at " and the page, or nothing where there is none.
    pub(super) fn at(&self) -> String {
        let link = self.link.as_ref();
        link.map_or_else(String::new, |link| format!(" at {link}"))
    }
}

pub(super) async fn relay_context(
    write: &Write<'_>,
    caller: &Caller,
    target: RelayTarget<'_>,
    (quote, act): (Option<String>, RelayAct),
) -> Result<Option<RelayContext>, PersonRequestError> {
    let sign_in = relay_gate(write, caller, target, (quote.is_some(), act)).await?;
    relay_words(write, caller, target, (sign_in, quote, act)).await
}

pub(super) async fn relay_gate(
    write: &Write<'_>,
    caller: &Caller,
    target: RelayTarget<'_>,
    (has_quote, act): (bool, RelayAct),
) -> Result<Option<RelaySignIn>, PersonRequestError> {
    relay_gate_at(
        (write.state(), write.transaction()),
        caller,
        target,
        (has_quote, act),
    )
    .await
}

pub(super) async fn relay_gate_at(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    target: RelayTarget<'_>,
    (has_quote, act): (bool, RelayAct),
) -> Result<Option<RelaySignIn>, PersonRequestError> {
    if !caller.is_agent() {
        if has_quote {
            return Err(invalid(
                "quote",
                message!(messages, "core-validation-failed-quote-agent-only"),
            ));
        }
        if act != RelayAct::TakeBack
            && let Some(row) = target.request()
            && let Some(refusal) = taken_back_for_click((state, tx), caller, row).await?
        {
            return Err(refusal);
        }
        return Ok(None);
    }
    let sign_in = state
        .relay_sign_in(tx, caller)
        .await?
        .ok_or(CallerError::AgentNotFound)?;
    if !sign_in.unattended && !sign_in.posts {
        if act != RelayAct::TakeBack
            && let Some(row) = target.request()
            && let Some(refusal) = taken_back_for_click((state, tx), caller, row).await?
        {
            return Err(refusal);
        }
        return Ok(Some(sign_in));
    }
    if !sign_in.unattended {
        return Err(shared_relay_act_refusal((state, tx), caller, target, act).await);
    }
    let words = refusal_words_at((state, tx), caller, target, act).await?;
    let kind = if is_suggestion_act(act) {
        "suggestions"
    } else {
        "decisions"
    };
    Err(PersonRequestError::RelayNotAllowed(agent_only(format!(
        "{} An unattended run can't relay {}'s {kind}, so {} {}{}.",
        words.prefix,
        words.person,
        words.person,
        act.does(target),
        words.at()
    ))))
}

fn is_suggestion_act(act: RelayAct) -> bool {
    matches!(
        act,
        RelayAct::CorrectSuggestion
            | RelayAct::SuggestGoal
            | RelayAct::SuggestTask
            | RelayAct::WithdrawSuggestion
    )
}

async fn shared_relay_act_refusal(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    target: RelayTarget<'_>,
    act: RelayAct,
) -> PersonRequestError {
    let result = match act {
        RelayAct::SuggestGoal | RelayAct::SuggestTask => {
            suggest_shared_refusal((state, tx), caller, target, "Suggest").await
        }
        RelayAct::CorrectSuggestion => {
            suggest_shared_refusal((state, tx), caller, target, "Correct").await
        }
        RelayAct::WithdrawSuggestion => {
            suggest_shared_refusal((state, tx), caller, target, "Withdraw").await
        }
        _ => shared_relay_refusal((state, tx), caller, target.request()).await,
    };
    match result {
        Ok(refusal) | Err(refusal) => refusal,
    }
}

async fn suggest_shared_refusal(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    target: RelayTarget<'_>,
    lead: &str,
) -> Result<PersonRequestError, PersonRequestError> {
    let link = refusal_destination((state, tx), caller, target).await?;
    let mut detail = format!("{lead} in Lorebay; this sign-in cannot relay.");
    if let Some(link) = link {
        detail.push_str(&format!(" Open in Lorebay: {link}"));
    }
    Ok(PersonRequestError::RelayNotAllowed(agent_only(detail)))
}

pub(super) async fn shared_relay_refusal(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    request: Option<&space_person_request::Model>,
) -> Result<PersonRequestError, PersonRequestError> {
    let mut detail = "Decide in Lorebay; this sign-in cannot relay.".to_owned();
    if let Some(request) = request {
        let addresses = super::request_reads::request_id_addresses(
            tx,
            &state.settings().web_base,
            &caller.tenant_id,
            &[(request.id, request.space_id)],
        )
        .await?;
        let address = &addresses[0];
        detail.push_str(&format!(" Open in Lorebay: {address}"));
    }
    Ok(PersonRequestError::RelayNotAllowed(agent_only(detail)))
}

pub(super) async fn relay_words(
    write: &Write<'_>,
    caller: &Caller,
    target: RelayTarget<'_>,
    (sign_in, quote, act): (Option<RelaySignIn>, Option<String>, RelayAct),
) -> Result<Option<RelayContext>, PersonRequestError> {
    let Some(sign_in) = sign_in else {
        return Ok(None);
    };
    let location = target.quote_location()?;
    let mut cleaner = TextSanitizer::new();
    let mut quote = quote;
    cleaner.clean_optional(&mut quote, &location);
    let Some(mut quote) = quote.filter(|quote| !quote.trim().is_empty()) else {
        let words = refusal_words(write, caller, target, act).await?;
        let at = words.at();
        let or_at = if at.is_empty() {
            at
        } else {
            format!(" or{at}")
        };
        return Err(invalid(
            "quote",
            agent_only(format!(
                "{} A relay needs {}'s own words, quoted, so {} answers in their own words{or_at}.",
                words.prefix, words.person, words.person
            )),
        ));
    };
    clean_text(
        &mut cleaner,
        &mut quote,
        &location,
        "quote",
        write.state().settings().core.texts.note,
    )?;
    Ok(Some(RelayContext {
        sign_in,
        quote: Some(quote),
        channel: if caller.channel == Some(ActorChannel::Mcp) {
            "chat_relay"
        } else {
            "cli_relay"
        },
        removed: cleaner.into_removals(),
    }))
}

pub(super) async fn refusal_words(
    write: &Write<'_>,
    caller: &Caller,
    target: RelayTarget<'_>,
    act: RelayAct,
) -> Result<RelayWords, PersonRequestError> {
    refusal_words_at((write.state(), write.transaction()), caller, target, act).await
}

async fn refusal_words_at(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    target: RelayTarget<'_>,
    act: RelayAct,
) -> Result<RelayWords, PersonRequestError> {
    let space = target.space().ok();
    let parent = target.request();
    let names = relay_names(tx, caller, target, space).await?;
    // A Host request in no space has no number, so its words name no key.
    let key = parent
        .and_then(|row| row.number)
        .map_or_else(String::new, |number| {
            format!(" ({})", format_key(KeyKind::Request, number))
        });
    let verb = act.verb(target);
    let prefix = match target {
        RelayTarget::Entry(_, entry) => {
            format!(
                "{}'s change to {} isn't {verb} yet{key}.",
                names.asker, entry.path
            )
        }
        RelayTarget::Goal { goal, .. } => {
            let goal_key = format_key(KeyKind::Goal, goal.number);
            if act == RelayAct::SuggestGoal {
                format!("No suggestion was sent to {goal_key}.")
            } else {
                format!("{goal_key} isn't {verb} yet.")
            }
        }
        RelayTarget::Mark(entry) => format!("{} isn't {verb} yet.", entry.path),
        RelayTarget::Request(row) => {
            let subject = request_subject(tx, caller, row).await?;
            format!("{}'s {subject} isn't {verb} yet{key}.", names.asker)
        }
        RelayTarget::Result { task, version, .. } => {
            let task_key = format_key(KeyKind::Task, task.number);
            format!("{task_key}'s v{version} isn't {verb} yet.")
        }
        RelayTarget::GoalSuggestion(_, suggestion) | RelayTarget::Suggestion(_, suggestion) => {
            let suggestion_key = format_key(KeyKind::Suggestion, suggestion.number);
            format!("{suggestion_key} isn't {verb} yet.")
        }
        RelayTarget::Task(task) => {
            let task_key = format_key(KeyKind::Task, task.number);
            format!("No suggestion was sent to {task_key}.")
        }
    };
    let link = refusal_destination((state, tx), caller, target).await?;
    Ok(RelayWords {
        prefix,
        person: names.person,
        link,
        agent: names.agent,
    })
}

async fn refusal_destination(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    target: RelayTarget<'_>,
) -> Result<Option<String>, PersonRequestError> {
    let base = &state.settings().web_base;
    // Space pages can be off, so an Approval names only the page where it can be clicked.
    if let RelayTarget::Request(row) = target
        && row.kind == "approval"
    {
        return approval_page((tx, state), &caller.tenant_id, row).await;
    }
    let page = match target {
        RelayTarget::Mark(_) => return Ok(None),
        RelayTarget::Goal {
            goal,
            request: None,
        }
        | RelayTarget::GoalSuggestion(goal, _) => {
            space_goal_destination(tx, base, &caller.tenant_id, goal.space_id, goal.number).await
        }
        RelayTarget::Result {
            task,
            request: None,
            ..
        }
        | RelayTarget::Suggestion(task, _)
        | RelayTarget::Task(task) => {
            space_task_destination(tx, base, &caller.tenant_id, task.space_id, task.number).await
        }
        RelayTarget::Request(parent) if parent.space_id.is_none() => {
            let inbox = agent_join_destination(tx, base, &caller.tenant_id, &parent.id.to_string())
                .await
                .map_err(anyhow::Error::from)?;
            Ok(inbox_with_request(&inbox, parent.id))
        }
        RelayTarget::Entry(parent, _)
        | RelayTarget::Goal {
            request: Some(parent),
            ..
        }
        | RelayTarget::Request(parent)
        | RelayTarget::Result {
            request: Some(parent),
            ..
        } => {
            let space = target.space()?;
            let number = parent
                .number
                .ok_or_else(|| anyhow::anyhow!("Missing request number"))?;
            space_request_destination(tx, base, &caller.tenant_id, space, number).await
        }
    };
    page.map(Some)
}

struct RelayNames {
    agent: String,
    asker: String,
    person: String,
}

async fn relay_names(
    tx: &DatabaseTransaction,
    caller: &Caller,
    target: RelayTarget<'_>,
    space: Option<Uuid>,
) -> Result<RelayNames, PersonRequestError> {
    let parent_asker = match target {
        RelayTarget::Entry(parent, _) | RelayTarget::Request(parent) => Some(parent),
        RelayTarget::Goal { .. }
        | RelayTarget::GoalSuggestion(..)
        | RelayTarget::Mark(_)
        | RelayTarget::Result { .. }
        | RelayTarget::Suggestion(..)
        | RelayTarget::Task(_) => None,
    };
    let mut person_ids = vec![caller.person_id().to_owned()];
    if let Some(parent) = parent_asker {
        person_ids.push(parent.requested_by.to_string());
    }
    let people = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&caller.tenant_id, &person_ids)
        .await?;
    let name = |id| {
        people
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.name.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing relay person name"))
    };
    let mut agents = super::agent_names::agent_names_for_caller(
        tx,
        &space.into_iter().collect::<Vec<_>>(),
        caller,
    )
    .await?;
    // A request with no space has no member rows to name its asker, the only agent that reaches it.
    if let Some((id, agent)) = caller.agent_id().zip(caller.agent.as_ref()) {
        agents.entry(id).or_insert_with(|| agent.name.clone());
    }
    let asker = match parent_asker {
        Some(parent) if parent.reverses_decision.is_some() => "Lorebay".to_owned(),
        Some(parent) => match parent.requester_agent_id {
            Some(id) => super::agent_names::agent_name(&agents, id)?,
            None => name(parent.requested_by)?.to_owned(),
        },
        None => String::new(),
    };
    Ok(RelayNames {
        agent: super::agent_names::agent_name(
            &agents,
            caller.agent_id().ok_or(CallerError::AgentNotFound)?,
        )?,
        asker,
        person: name(require_stored_id(caller.person_id())?)?.to_owned(),
    })
}

/// Names a request by its space and, where it has one, the task it was asked from.
async fn request_subject(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<String, PersonRequestError> {
    let space = match row.space_id {
        Some(id) => SpaceRepository::builder()
            .connection(tx)
            .build()
            .names_in(&caller.tenant_id, &[id])
            .await?
            .into_iter()
            .next()
            .map(|(_, name)| name),
        None => None,
    };
    let noun = match row.kind.as_str() {
        "question" => "question",
        "approval" => "approval",
        "agent_join" => "request to work",
        _ => "request",
    };
    let Some(space) = space else {
        return Ok(noun.to_owned());
    };
    let joint = if row.kind == "agent_join" { "in" } else { "on" };
    let task = match row.from_task_id {
        Some(id) => TaskRepository::builder()
            .connection(tx)
            .build()
            .by_id(&id.to_string())
            .await?
            .map(|task| {
                format!(
                    " · {} {}",
                    format_key(KeyKind::Task, task.number),
                    task.title
                )
            }),
        None => None,
    };
    Ok(format!(
        "{noun} {joint} {space}{}",
        task.unwrap_or_default()
    ))
}

impl RelayContext {
    pub(super) fn active_model(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        target: RelayTarget<'_>,
        (proposal, decision, act, approved, mapped): RelayedDecision,
    ) -> Result<space_request_relay::ActiveModel, PersonRequestError> {
        let at = stored_time(write.now_millis()?)?;
        Ok(space_request_relay::ActiveModel {
            id: Set(decision),
            tenant_id: Set(target.tenant()),
            space_id: Set(target.space()?),
            request_id: Set(target.request().map(|row| row.id)),
            proposal_id: Set(proposal),
            operation: Set(act
                .operation()
                .ok_or_else(|| anyhow::anyhow!("Take back records no relay"))?
                .into()),
            knowledge_id: Set(approved.map(|(entry, _)| entry)),
            version: Set(approved.map(|(_, version)| version)),
            mapped_option_id: Set(mapped),
            person_id: Set(require_stored_id(caller.person_id())?),
            agent_id: Set(caller.agent_id().ok_or(CallerError::AgentNotFound)?),
            sign_in_id: Set(require_stored_id(
                caller
                    .agent_sign_in_id
                    .as_deref()
                    .ok_or(CallerError::AgentNotFound)?,
            )?),
            tool_name: Set(self.sign_in.tool_name.clone()),
            tool_version: Set(self.sign_in.tool_version.clone()),
            vendor_code: Set(self.sign_in.vendor.code.clone()),
            vendor_name: Set(self.sign_in.vendor.name.clone()),
            vendor_strength: Set(self.sign_in.vendor.strength.clone()),
            channel: Set(self.channel.to_owned()),
            quote: Set(self.quote.clone()),
            voided_by: Set(None),
            voided_at: Set(None),
            created_at: Set(at),
            updated_at: Set(at),
        })
    }

    pub async fn record(
        &self,
        write: &Write<'_>,
        caller: &Caller,
        target: RelayTarget<'_>,
        decision: RelayedDecision,
    ) -> Result<(), PersonRequestError> {
        let model = self.active_model(write, caller, target, decision)?;
        RequestRelayRepository::builder()
            .connection(write.transaction())
            .build()
            .insert(model)
            .await?;
        Ok(())
    }

    pub async fn record_many(
        &self,
        write: &Write<'_>,
        models: Vec<space_request_relay::ActiveModel>,
    ) -> Result<(), PersonRequestError> {
        let _ = self;
        RequestRelayRepository::builder()
            .connection(write.transaction())
            .build()
            .insert_many(models)
            .await?;
        Ok(())
    }
}

pub(super) async fn kept_from_relay(
    write: &Write<'_>,
    caller: &Caller,
    parent: &space_person_request::Model,
    entry: &space_knowledge::Model,
) -> Result<PersonRequestError, PersonRequestError> {
    let target = RelayTarget::Entry(parent, entry);
    let words = refusal_words(write, caller, target, RelayAct::Approve).await?;
    Ok(PersonRequestError::RelayNotAllowed(agent_only(format!(
        "{} {} raised it, so {} approves it{} or through another of their agents.",
        words.prefix,
        words.agent,
        words.person,
        words.at()
    ))))
}

/// Refuses a relay on a request only the web decides.
pub(super) async fn kept_for_web(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<PersonRequestError, PersonRequestError> {
    let target = RelayTarget::Request(row);
    let words = refusal_words(write, caller, target, RelayAct::Decide).await?;
    let waits_on = row.waits_on.map(|id| id.to_string());
    let names = people_names(write.transaction(), &caller.tenant_id, waits_on.as_slice()).await?;
    let person = waits_on
        .and_then(|id| names.get(&id))
        .map_or("its decider", String::as_str);
    let prefix = &words.prefix;
    let detail = match &words.link {
        Some(link) => format!(
            "{prefix} Only {person} can decide this, at {link}. Give {person} this link; a yes in chat doesn't count."
        ),
        None => format!("{prefix} Only {person} can decide this; a yes in chat doesn't count."),
    };
    let own_ask = row.operation.is_some() && is_asking_agent(caller, row);
    let detail = if own_ask {
        format!("{detail} Use withdraw_request to withdraw your own ask.")
    } else {
        detail
    };
    Ok(PersonRequestError::RelayNotAllowed(agent_only(detail)))
}

/// Refuses a decision on a request this person's own Not me reopened, unless they clicked.
pub(super) async fn taken_back_for_click(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<Option<PersonRequestError>, PersonRequestError> {
    if row.status != "pending" {
        return Ok(None);
    }
    let clicked = !caller.is_agent() && caller.channel == Some(ActorChannel::Web);
    let Some(person_id) = stored_id(caller.person_id()).filter(|_| !clicked) else {
        return Ok(None);
    };
    let voided = RequestRelayRepository::builder()
        .connection(tx)
        .build()
        .voided_by_person((row.tenant_id, row.id), person_id)
        .await?;
    if !voided {
        return Ok(None);
    }
    let page = approval_page((tx, state), &caller.tenant_id, row).await?;
    let caller_id = caller.person_id().to_owned();
    let names = people_names(tx, &caller.tenant_id, from_ref(&caller_id)).await?;
    let person = names
        .get(&caller_id)
        .map_or("its decider", String::as_str)
        .to_owned();
    let detail = match &page {
        Some(link) => message!(
            messages,
            "request-taken-back-click",
            person = Value::Text(person.clone()),
            link = Value::Text(link.clone())
        ),
        None => message!(
            messages,
            "request-taken-back-click-no-page",
            person = Value::Text(person.clone())
        ),
    };
    if caller.is_agent() {
        return Ok(Some(PersonRequestError::RelayNotAllowed(detail)));
    }
    let wait = StepUpWait::builder()
        .waiting_on(person)
        .request_id(row.id.to_string())
        .short_link(request_short_link(state.settings(), &row.link_token))
        .detail(detail)
        .destination(page)
        .build();
    Ok(Some(PersonRequestError::NeedsClick(Box::new(wait))))
}

/// Refuses an approval that no browser click made, saying where its person clicks.
pub(super) async fn needs_click(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<PersonRequestError, PersonRequestError> {
    if let Some(refusal) =
        taken_back_for_click((write.state(), write.transaction()), caller, row).await?
    {
        return Ok(refusal);
    }
    let at = (write.transaction(), write.state());
    let page = approval_page(at, &caller.tenant_id, row).await?;
    let decider = waiting_person_name(write.transaction(), &caller.tenant_id, row, caller).await?;
    if caller.is_agent() {
        let detail = match &page {
            Some(link) => {
                let target = RelayTarget::Request(row);
                let act = RelayAct::ApproveRequest;
                let RelayWords { prefix, .. } = refusal_words(write, caller, target, act).await?;
                agent_only(format!(
                    "{prefix} Only {decider} can approve it, with a click at {link}. Give {decider} this link and wait. A yes in chat doesn't count, and trying again won't help."
                ))
            }
            None => unapprovable(row),
        };
        return Ok(PersonRequestError::RelayNotAllowed(detail));
    }
    let step_up_page = is_step_up_page_only(write.state().settings(), row);
    let detail = match &page {
        Some(link) => {
            if step_up_page {
                step_up_page_click_detail(write, caller, row, link).await?
            } else {
                message!(
                    messages,
                    "core-caller-browser-only-request-click-refused",
                    request = named_request(row, "this"),
                    link = Value::Text(link.clone())
                )
            }
        }
        None => unapprovable(row),
    };
    let wait = StepUpWait::builder()
        .waiting_on(decider)
        .request_id(row.id.to_string())
        .short_link(request_short_link(
            write.state().settings(),
            &row.link_token,
        ))
        .detail(detail)
        .destination(page)
        .step_up_page(step_up_page)
        .build();
    Ok(PersonRequestError::NeedsClick(Box::new(wait)))
}

async fn step_up_page_click_detail(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    link: &str,
) -> Result<lorebay_messages::Message, PersonRequestError> {
    if let Some(control) = control_operation_of(write.state().settings(), row)? {
        let target = control
            .target(
                write.transaction(),
                Some(caller),
                &ControlRequest::from(row),
            )
            .await?;
        let arguments = row.arguments.clone().unwrap_or_default();
        if let Some(change) = control.step_up_clause(target.as_ref(), &arguments) {
            return Ok(message!(
                messages,
                "core-caller-step-up-page-only-request-click-refused",
                request = named_request(row, "this-start"),
                change = Value::Text(change),
                link = Value::Text(link.to_owned())
            ));
        }
    }
    Ok(message!(
        messages,
        "core-caller-browser-only-request-click-refused",
        request = named_request(row, "this"),
        link = Value::Text(link.to_owned())
    ))
}
