use crate::repository::unique_uuids;
use lorebay_http::{ApiTime, KeyedWrite, find_outcome};
use lorebay_messages::{Message, TimeStyle, Value, message};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::Context as _;
use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseTransaction, DbBackend, IntoActiveModel, Set,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_members::AgentMembershipError;
use super::agent_names::{agent_name, agent_names};
use super::control_knowledge::keep_erase_receipt;
use super::control_operations::{
    self, ControlOperation, ControlRequest, OwnSubject, Prepared, Verdict,
};
use super::decision_channel::DecisionChannel;
use super::key::{ItemRef, KeyKind, format_key};
use super::people::people_names;
use super::person_request_apply::{StepUpWait, waiting_person_name};
use super::person_request_list::knowledge_decision_outcome;
use super::person_request_withdraw::PersonRequestTarget;
use super::person_request_withdraw::apply_withdrawal;
use super::person_requests::{
    is_asking_agent, is_party, person_request_result, project_request_result,
    reads_archive_approval, unknown_request, withhold_change_words,
};
use super::record_deletion::DeletedOfferOutcome;
use super::request_arrivals::queue_withdrawal;
use super::request_arrivals_format::request_name as quoted_name;
use super::request_ask::{
    approval_page, clean_optional, host_request_preview, invalid, person_in_cli, unapprovable,
};
use super::request_forms::{FormAnswer, FormOutcome, asker_name, words_removed_line};
use super::request_not_me::{record_hold, settle_void};
use super::request_reads::conceals_request_details;
use super::request_relays::{
    RelayAct, RelayContext, RelayTarget, kept_for_web, needs_click, refusal_words, relay_context,
    shared_relay_refusal,
};
use super::request_routing::{
    caller_error, lock_caller_account, lock_caller_for_people_change, lock_request_space,
};
use super::short_links::request_short_link;
use super::space_access::{
    READ_ROLES, SpaceAccessError, SpaceRole, WRITE_ROLES, check_active_person,
};
use super::space_state::{HeldRequest, carry_request, open_spaces, open_spaces_for};
use super::stored::{require_stored_id, stored_id, stored_time};
use super::stored_reason::{decode_host_target, decode_request_option};
use super::{
    PersonRequest, PersonRequestError, PersonRequestStatus, agent_only, lock_tenant_for_write,
};
use crate::StoredReason;
use crate::TextSettings;
use crate::entity::{
    agent_org_join, space_person_request, space_request_hold, space_request_relay, space_task,
};
use crate::events::{
    MEMBER_CHANGED, REQUEST_ANSWER_NOT_SENT, REQUEST_ASKER, REQUEST_ASKER_AGENT, REQUEST_STALE,
    REQUEST_WAITS_ON_AFTER, REQUEST_WITHDRAWN,
};
use crate::messages;
use crate::operation::{boxed, object_refs};
use crate::repository::sync_request_attachments;
use crate::repository::{
    AgentApprovalRepository, GoalRepository, KnowledgeRepository, MemberRepository,
    PersonRepository, PersonRequestRepository, RequestHoldRepository, RequestRelayRepository,
    ResolvedPick, SpaceRepository, TaskRepository,
};
use crate::{
    ActorChannel, CallContext, CallTarget, Caller, CallerError, FreshAction, FreshAsk, FreshNeed,
    HOLDER_ACCOUNT_ID, HostRequestKind, HostTarget, KindDecider, KindDecisionAsk, KindOperation,
    LibraryState, OperationHandle, Refs, Refusal, SpaceEntry, TargetKind, TextSanitizer, Write,
    WriteAsk, WriteOperation, space_of_target,
};

#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct RequestAnswer {
    #[builder(default = None)]
    pub option: Option<String>,
    #[builder(default = None)]
    pub text: Option<String>,
    #[builder(default = None)]
    pub version: Option<i64>,
    #[builder(default = None)]
    pub hold: Option<bool>,
    #[builder(default = None)]
    pub undo: Option<bool>,
    /// The person's own words, from their agent relaying their decision.
    #[builder(default = None)]
    pub quote: Option<String>,
    /// An approval's `preview`, which only an approval's body carries.
    #[serde(skip)]
    #[builder(default = None)]
    pub preview: Option<String>,
    /// The ID of the caller's held pick this call was made against; absent for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub held: Option<String>,
    #[serde(skip)]
    #[builder(default = false)]
    pub from_step_up_page: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct RequestApproval {
    #[builder(default = None)]
    pub version: Option<i64>,
    /// The confirmation value of the preview the person read; a change is approved only with one.
    #[builder(default = None)]
    pub preview: Option<String>,
    /// The person's own words, from their agent relaying their decision.
    #[builder(default = None)]
    pub quote: Option<String>,
    #[serde(skip)]
    #[builder(default = false)]
    pub from_step_up_page: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct RequestDecline {
    #[builder(default = None)]
    pub reason: Option<String>,
    #[builder(default = None)]
    pub version: Option<i64>,
    /// The person's own words, from their agent relaying their decision.
    #[builder(default = None)]
    pub quote: Option<String>,
    /// The ID of the caller's held pick this call was made against; absent for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub held: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ApproveRequestOutcome {
    Done(Box<DecidedRequest>),
    Waiting(StepUpWait),
    /// The change asked for cannot or need not be made, so the approval only withdrew the request.
    Withdrawn(Box<DecidedRequest>),
}

/// A request already withdrawn refuses an approval, so only this approval can have withdrawn it.
fn approved(decided: DecidedRequest) -> ApproveRequestOutcome {
    let status = decided.request.details.status;
    let decided = Box::new(decided);
    if status == PersonRequestStatus::Withdrawn {
        ApproveRequestOutcome::Withdrawn(decided)
    } else {
        ApproveRequestOutcome::Done(decided)
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecidedRequest {
    pub request: PersonRequest,
    pub removed: Vec<String>,
    #[serde(skip)]
    #[builder(default = None)]
    pub erasure_entry_id: Option<Uuid>,
    #[serde(skip)]
    #[builder(default = None)]
    pub yielded: Option<crate::YieldedSecret>,
}

/// What a hold waits to do at its deadline.
#[derive(Clone, Copy, Debug)]
pub(super) enum HoldKind {
    NotMe { decision: Uuid },
    Pick { option: Uuid },
}

type DecisionInput = (
    RequestAnswer,
    Option<space_request_hold::Model>,
    Option<RelayContext>,
);

enum AnswerSource {
    Form { note: Option<String> },
    Relay,
}

/// A reader's side write. Only a pickup settles a due Not me, so only it locks Knowledge entries.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ReaderWrite {
    Opening,
    Pickup,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum HoldAction {
    /// A held pick is taken back without its holder's Undo, naming why.
    Cancel(&'static str),
    /// The request stops waiting: a pick is taken back, and a held Not me still counts.
    End,
    /// Like `End`, naming why a held pick wasn't sent.
    EndFor(&'static str),
    /// The holder can't write anymore: a pick is taken back, and a held Not me counts now.
    Freeze,
    Keep,
    /// The holder's own Undo (or a Not me cancel): silent.
    TakeBack,
}

impl HoldAction {
    fn counts_now(
        self,
        row: &space_person_request::Model,
        hold: &space_request_hold::Model,
    ) -> bool {
        // A withdrawn batch has no countdown to finish, so its Not me counts before it closes.
        let ends = matches!(self, Self::End | Self::EndFor(_)) && row.status == "pending";
        hold.kind == "not_me" && (ends || matches!(self, Self::Freeze))
    }

    fn takes_back(self, hold: &space_request_hold::Model) -> bool {
        let pick =
            matches!(self, Self::End | Self::EndFor(_) | Self::Freeze) && hold.kind == "pick";
        pick || matches!(self, Self::TakeBack | Self::Cancel(_))
    }

    fn pick_reason(self) -> Option<&'static str> {
        match self {
            Self::TakeBack => None,
            Self::End => Some("withdrawn"),
            Self::EndFor(reason) | Self::Cancel(reason) => Some(reason),
            Self::Freeze => Some("space_archived"),
            Self::Keep => Some("no_longer_allowed"),
        }
    }
}

impl RequestAnswer {
    pub fn validate(&self, caller: &Caller) -> Result<(), PersonRequestError> {
        validate_answer_shape(caller, WriteOperation::AnswerRequest, self)
    }
}

pub async fn answer_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    request: &str,
    input: RequestAnswer,
) -> Result<DecidedRequest, PersonRequestError> {
    decide(
        write,
        caller,
        PersonRequestTarget::Space { space, request },
        WriteOperation::AnswerRequest,
        input,
    )
    .await
}

pub async fn answer_request_in_namespace(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    input: RequestAnswer,
) -> Result<DecidedRequest, PersonRequestError> {
    decide(
        write,
        caller,
        PersonRequestTarget::Id(request),
        WriteOperation::AnswerRequest,
        input,
    )
    .await
}

pub async fn approve_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    request: &str,
    input: RequestApproval,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let target = PersonRequestTarget::Space { space, request };
    if let Some(row) = peek_agent_join(write, caller, target, input.quote.is_some()).await? {
        return approve_join_request(write, caller, row.id, input.version).await;
    }
    decide(
        write,
        caller,
        target,
        WriteOperation::ApproveRequest,
        RequestAnswer {
            version: input.version,
            quote: input.quote,
            preview: input.preview,
            from_step_up_page: input.from_step_up_page,
            ..RequestAnswer::default()
        },
    )
    .await
    .map(approved)
}

pub async fn approve_request_in_namespace(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    input: RequestApproval,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let target = PersonRequestTarget::Id(request);
    if let Some(row) = peek_agent_join(write, caller, target, input.quote.is_some()).await? {
        return approve_join_request(write, caller, row.id, input.version).await;
    }
    decide(
        write,
        caller,
        target,
        WriteOperation::ApproveRequest,
        RequestAnswer {
            version: input.version,
            quote: input.quote,
            preview: input.preview,
            from_step_up_page: input.from_step_up_page,
            ..RequestAnswer::default()
        },
    )
    .await
    .map(approved)
}

/// Makes the write an approval needs ahead of its decision's write, such as a new person's account.
///
/// First judges, without locks, what the decision's write judges, and refuses as it would. It makes
/// nothing for a recorded key, or for a request that write answers without the change.
pub async fn prepare_control_approval(
    state: &LibraryState,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    keyed: Option<&KeyedWrite>,
    input: &RequestApproval,
) -> Result<(), PersonRequestError> {
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return Ok(());
    }
    let due = state
        .run_server_read(async |handle| {
            read_first_write(state, handle, caller, (target, keyed, input)).await
        })
        .await?;
    match due {
        Some((control, approver, row)) => control.before_write(state, &approver, &row).await,
        None => Ok(()),
    }
}

type FirstWrite = (Arc<dyn ControlOperation>, Caller, ControlRequest);

/// `None` leaves the whole answer to the decision's write, with nothing made first.
async fn read_first_write(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (target, keyed, input): (
        PersonRequestTarget<'_>,
        Option<&KeyedWrite>,
        &RequestApproval,
    ),
) -> Result<Option<FirstWrite>, PersonRequestError> {
    let tx = handle.transaction();
    if let Some(keyed) = keyed
        && !matches!(find_outcome(tx, keyed).await, Ok(None))
    {
        return Ok(None);
    }
    let Some(row) = control_operations::observe(tx, caller, target).await? else {
        return Ok(None);
    };
    let request = ControlRequest::from(&row);
    let Some(control) = control_operations::of(state.settings(), &row)?
        .filter(|control| control.needs_before_write(&request))
    else {
        return Ok(None);
    };
    if !may_approve(state, handle, caller, target).await?
        || !awaits(tx, caller, &row, input).await?
    {
        return Ok(None);
    }
    if super::step_ups::approval_requires_step_up(state.settings(), &row)
        && (!super::step_ups::step_up_served(state.settings())
            || !super::step_ups::has_step_up(
                tx,
                caller,
                super::step_ups::StepUpFor {
                    request: Some(row.id),
                    goal: None,
                    target: super::step_ups::StepUpTarget::Approval,
                },
            )
            .await?)
    {
        return Ok(None);
    }
    let approver = judge_first_write(state, tx, caller, (control.as_ref(), &request)).await?;
    Ok(approver.map(|approver| (control, approver, request)))
}

/// Whether the caller may approve this request at all; the decision's write words a refusal.
async fn may_approve(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<bool, PersonRequestError> {
    let call_target = decision_target(target);
    let named = space_of_target(handle.transaction(), caller, call_target).await?;
    let call = CallContext::builder()
        .caller(caller)
        .operation(WriteOperation::ApproveRequest)
        .target(call_target)
        .space(named.as_ref())
        .build();
    let allowed = state
        .allow_caller_policy(handle.transaction(), &call)
        .await?;
    Ok(allowed.is_ok() && check_active_person(handle, caller).await.is_ok())
}

/// Whether this click would decide the request now: no due Not me, pending, theirs and current.
async fn awaits(
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_person_request::Model,
    input: &RequestApproval,
) -> Result<bool, PersonRequestError> {
    let holds = RequestHoldRepository::builder().connection(tx).build();
    if let Some(hold) = holds.active(row.id).await?
        && hold.kind == "not_me"
    {
        let now = live_database_now(tx).await?;
        let picks = holds.resolve(vec![hold], now).await?;
        if picks
            .iter()
            .any(|pick| pick.effective.expired_at().is_some())
        {
            return Ok(false);
        }
    }
    Ok(row.status == "pending"
        && row.waits_on == stored_id(caller.person_id())
        && input.quote.is_none()
        && input
            .version
            .is_none_or(|version| version == row.target_version))
}

/// The approver as read now, if the change still has something to make; refuses as `prepare_change`.
async fn judge_first_write(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (control, request): (&dyn ControlOperation, &ControlRequest),
) -> Result<Option<Caller>, PersonRequestError> {
    let approver = state
        .read_caller(tx, caller)
        .await
        .map_err(caller_error)?
        .ok_or(PersonRequestError::NotFound)?;
    control.check_rights_read(tx, &approver, request).await?;
    let space = request.space_id.map(|id| id.to_string());
    let call_target = space.as_deref().map_or(CallTarget::None, CallTarget::Space);
    let named = space_of_target(tx, &approver, call_target).await?;
    let call = CallContext::builder()
        .caller(&approver)
        .operation(control.operation())
        .target(call_target)
        .space(named.as_ref())
        .person_add(control_operations::person_add_via(control))
        .build();
    state.allow_caller_policy(tx, &call).await??;
    let subject = match control.check(tx, request).await? {
        Verdict::Ready(subject) => subject,
        Verdict::AlreadyHolds(_) | Verdict::Gone { .. } => return Ok(None),
        Verdict::Refused(refusal) => return Err(refusal),
    };
    let ask = WriteAsk {
        operation: control.operation(),
        caller: Some(&approver),
        space_id: space.as_deref(),
        subject: subject.as_ref().map(OwnSubject::subject),
    };
    if let Some(refusal) = state.preview_entitlements(tx, &ask).await?.refusal {
        return Err(CallerError::Refused(refusal).into());
    }
    Ok(Some(approver))
}

pub async fn decline_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    request: &str,
    input: RequestDecline,
) -> Result<DecidedRequest, PersonRequestError> {
    let target = PersonRequestTarget::Space { space, request };
    if let Some(row) = peek_agent_join(write, caller, target, input.quote.is_some()).await? {
        return decline_join_request(write, caller, row.id, input).await;
    }
    decide(
        write,
        caller,
        target,
        WriteOperation::DeclineRequest,
        RequestAnswer {
            version: input.version,
            text: input.reason,
            quote: input.quote,
            held: input.held,
            ..RequestAnswer::default()
        },
    )
    .await
}

pub async fn decline_request_in_namespace(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    input: RequestDecline,
) -> Result<DecidedRequest, PersonRequestError> {
    let target = PersonRequestTarget::Id(request);
    if let Some(row) = peek_agent_join(write, caller, target, input.quote.is_some()).await? {
        return decline_join_request(write, caller, row.id, input).await;
    }
    decide(
        write,
        caller,
        target,
        WriteOperation::DeclineRequest,
        RequestAnswer {
            version: input.version,
            text: input.reason,
            quote: input.quote,
            held: input.held,
            ..RequestAnswer::default()
        },
    )
    .await
}

/// A person's own join decision. `decide()` refuses every relay and stray `quote` in its own order.
async fn peek_agent_join(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    quoted: bool,
) -> Result<Option<space_person_request::Model>, PersonRequestError> {
    if caller.is_agent() || quoted {
        return Ok(None);
    }
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let row = match target {
        PersonRequestTarget::Id(request) => repo.read_in_tenant(&caller.tenant_id, request).await?,
        PersonRequestTarget::Space { space, request } => {
            let Ok((space_model, _)) =
                super::space_access::tenant_space(write.transaction(), caller, space).await
            else {
                return Ok(None);
            };
            repo.read(
                &space_model.id.to_string(),
                ItemRef::parse(KeyKind::Request, request),
            )
            .await?
        }
    };
    Ok(row.filter(|row| row.kind == "agent_join"))
}

async fn approve_join_request(
    write: &mut Write<'_>,
    caller: &Caller,
    request_uuid: Uuid,
    version: Option<i64>,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let request_id = request_uuid.to_string();
    let prepared = super::agent_members::prepare_join_decision(write, caller, &request_id, true)
        .await
        .map_err(map_agent_membership_error)?;
    if version.is_some_and(|version| version < 1) {
        return Err(invalid("version", positive_version()));
    }
    if caller.channel != Some(ActorChannel::Web) {
        return non_web_join_approve(write, caller, &prepared, version).await;
    }
    if prepared.parent.status == "pending" {
        check_version(write, &prepared.parent, version).await?;
    }
    super::agent_members::finish_join_decision(write, caller, &prepared, true)
        .await
        .map_err(map_agent_membership_error)?;
    let request = rebuild_join_request(write, caller, &prepared.parent).await?;
    let approved_repeat = request.details.status == PersonRequestStatus::Resolved
        && request
            .details
            .resolution
            .as_ref()
            .is_some_and(|resolution| resolution.decision == "ok_agent");
    if !approved_repeat {
        return Err(PersonRequestError::AlreadyDecided(
            closed_join_message(write, &prepared.parent).await?,
        ));
    }
    Ok(ApproveRequestOutcome::Done(Box::new(DecidedRequest {
        request,
        removed: Vec::new(),
        erasure_entry_id: None,
        yielded: None,
    })))
}

async fn non_web_join_approve(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: &super::agent_members::PreparedJoinDecision,
    version: Option<i64>,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let parent = &prepared.parent;
    let target = prepared.target();
    if parent.status == "pending" && target.state == "pending" {
        check_version(write, parent, version).await?;
        let waiting_on = non_web_join_waiting_line(write, caller, parent, target.member_id).await?;
        write.finish_without_record();
        return Ok(ApproveRequestOutcome::Waiting(StepUpWait {
            review: None,
            waiting_on,
            request_id: Some(parent.id.to_string()),
            proposal_id: None,
            short_link: request_short_link(write.state().settings(), &parent.link_token),
            detail: message!(messages, "core-caller-browser-only-join-ok"),
            destination: None,
            removed: Vec::new(),
            step_up_page: false,
        }));
    }
    if parent.status == "resolved" && parent.resolution_decision.as_deref() == Some("ok_agent") {
        write.finish_without_record();
        let request = rebuild_join_request(write, caller, parent).await?;
        return Ok(ApproveRequestOutcome::Done(Box::new(DecidedRequest {
            request,
            removed: Vec::new(),
            erasure_entry_id: None,
            yielded: None,
        })));
    }
    Err(PersonRequestError::AlreadyDecided(
        closed_join_message(write, parent).await?,
    ))
}

async fn non_web_join_waiting_line(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    member_id: Uuid,
) -> Result<String, PersonRequestError> {
    let space_id = row.space_id.ok_or(PersonRequestError::NotFound)?;
    let space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .live_by_id(&space_id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let member = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(member_id)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let names =
        super::agent_names::agent_names_for_caller(write.transaction(), &[space_id], caller)
            .await?;
    let agent_name = match member.agent_id {
        Some(id) => super::agent_names::agent_name(&names, id)?,
        None => member.agent_name.clone().unwrap_or_default(),
    };
    super::agent_members::pending_waiting_line(
        (write.transaction(), write.handle().catalogs()),
        &caller.tenant_id,
        (&agent_name, &space.name),
        member.id,
    )
    .await
    .map(|line| line.english())
    .map_err(map_agent_membership_error)
}

async fn decline_join_request(
    write: &mut Write<'_>,
    caller: &Caller,
    request_uuid: Uuid,
    input: RequestDecline,
) -> Result<DecidedRequest, PersonRequestError> {
    let request_id = request_uuid.to_string();
    let prepared = super::agent_members::prepare_join_decision(write, caller, &request_id, false)
        .await
        .map_err(map_agent_membership_error)?;
    if input.version.is_some_and(|version| version < 1) {
        return Err(invalid("version", positive_version()));
    }
    if input
        .reason
        .as_deref()
        .is_some_and(|reason| !reason.trim().is_empty())
    {
        return Err(invalid(
            "reason",
            message!(messages, "core-validation-failed-join-decline-reason"),
        ));
    }
    if prepared.parent.status == "pending" {
        check_version(write, &prepared.parent, input.version).await?;
    }
    super::agent_members::finish_join_decision(write, caller, &prepared, false)
        .await
        .map_err(map_agent_membership_error)?;
    let request = rebuild_join_request(write, caller, &prepared.parent).await?;
    Ok(DecidedRequest {
        request,
        removed: Vec::new(),
        erasure_entry_id: None,
        yielded: None,
    })
}

async fn rebuild_join_request(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<PersonRequest, PersonRequestError> {
    person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        row.space_id.map(|id| id.to_string()).as_deref(),
        ItemRef::Id(&row.id.to_string()),
    )
    .await
}

async fn closed_join_message(
    write: &Write<'_>,
    row: &space_person_request::Model,
) -> Result<Message, PersonRequestError> {
    if row.status != "resolved" {
        return Ok(message!(
            messages,
            "request-already-decided-closed",
            request = named_request(row, "the")
        ));
    }
    let decision = if row.resolution_decision.as_deref() == Some("ok_agent") {
        "approve_request"
    } else {
        "decline_request"
    };
    let channel = DecisionChannel::of_request(row);
    decided_receipt(write, row, (decision, channel)).await
}

/// Says who decided a request, how, when and to what.
async fn decided_receipt(
    write: &Write<'_>,
    row: &space_person_request::Model,
    (decision, channel): (&str, DecisionChannel),
) -> Result<Message, PersonRequestError> {
    Ok(message!(
        messages,
        "request-already-decided-at",
        request = named_request(row, "the"),
        decision = Value::Text(receipt_decision(row, decision).to_owned()),
        decider = decision_name(write, row.decided_by).await?,
        channel = Value::Message(channel.message()),
        time = decided_time(write, row).await?,
        words = outcome_words(row, &write.state().settings().catalogs)
    ))
}

fn receipt_decision<'a>(row: &space_person_request::Model, decision: &'a str) -> &'a str {
    if decision == "decline_request" && row.kind == "question" {
        "dismiss_question"
    } else {
        decision
    }
}

async fn decided_time(
    write: &Write<'_>,
    row: &space_person_request::Model,
) -> Result<Value, PersonRequestError> {
    let Some(at) = row.decided_at else {
        return Ok(Value::Text(String::new()));
    };
    let caller = write.caller().context("Missing request decision caller")?;
    Ok(write
        .state()
        .reader_time(write.transaction(), caller, at.to_utc(), TimeStyle::Time)
        .await?)
}

/// The decision's own words, or what a decision without any came to.
fn outcome_words(
    row: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Value {
    own_words(row, catalogs).map_or_else(
        || {
            let decision =
                receipt_decision(row, row.resolution_decision.as_deref().unwrap_or_default());
            Value::Message(message!(
                messages,
                "request-decision-outcome",
                decision = Value::Text(decision.to_owned())
            ))
        },
        Value::Text,
    )
}

pub(super) fn own_words(
    row: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<String> {
    row.resolution_option_id
        .and_then(|id| option_label(row, &id.to_string(), catalogs))
        .or_else(|| row.resolution_text.clone())
}

fn positive_version() -> Message {
    message!(messages, "core-validation-failed-positive-version")
}

fn map_agent_membership_error(error: AgentMembershipError) -> PersonRequestError {
    match error {
        err @ AgentMembershipError::NotWaiting { .. } => {
            PersonRequestError::AlreadyDecided(err.message())
        }
        AgentMembershipError::Withdrawn(detail) => PersonRequestError::Withdrawn(detail),
        AgentMembershipError::PermissionRequired => {
            PersonRequestError::Access(SpaceAccessError::PermissionRequired)
        }
        AgentMembershipError::NotFound => PersonRequestError::NotFound,
        AgentMembershipError::Caller(err) => PersonRequestError::Caller(err),
        AgentMembershipError::Space(err) => PersonRequestError::Access(err),
        AgentMembershipError::Database(err) => PersonRequestError::Database(err),
        AgentMembershipError::Internal(err) => PersonRequestError::Internal(err),
        AgentMembershipError::Idempotency(err) => PersonRequestError::Internal(err.into()),
        err @ (AgentMembershipError::AmbiguousAgent(_)
        | AgentMembershipError::InvalidCode
        | AgentMembershipError::InvalidTool
        | AgentMembershipError::NotJoined
        | AgentMembershipError::SeveralWaiting(_)
        | AgentMembershipError::SponsorNotMember) => {
            PersonRequestError::Internal(anyhow::Error::new(err))
        }
    }
}

/// Records a resolved request's first pickup only for its asking agent, after the read finishes.
pub async fn record_pickup_if_needed(
    state: &LibraryState,
    caller: &Caller,
    request: &mut PersonRequest,
) -> Result<(), PersonRequestError> {
    if !caller.is_agent()
        || request.details.requester_agent_id.as_deref()
            != caller.agent.as_ref().map(|agent| agent.id.as_str())
        || request.details.status != super::PersonRequestStatus::Resolved
        || request
            .details
            .receipts
            .as_ref()
            .is_none_or(|receipts| receipts.picked_up_at.is_some())
    {
        return Ok(());
    }
    let id = request.details.id.as_str();
    let at = match state
        .run_retrying_write(async move |write| record_request_pickup(write, caller, id).await)
        .await
    {
        Err(PersonRequestError::Access(SpaceAccessError::Held { .. })) => return Ok(()),
        result => result?,
    };
    if let Some(receipts) = &mut request.details.receipts {
        receipts.picked_up_at = at;
    }
    Ok(())
}

/// The asking agent's get_request records pickup in its own write, after the read has finished.
pub async fn record_request_pickup(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
) -> Result<Option<ApiTime>, PersonRequestError> {
    write.begin_server_operation_as(WriteOperation::RecordRequestPickup)?;
    let discovered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, request)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if reads_archive_approval(write.handle(), caller, &discovered).await? {
        open_request_spaces(write, &discovered, SpaceEntry::Other, None).await?;
        let mut row = lock_request_in_tenant(write, &caller.tenant_id, request).await?;
        let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
        return save_pickup(write, caller, &mut row, now).await;
    }
    let (mut row, role) =
        lock_for_reader(write, caller, (&discovered, request), ReaderWrite::Pickup).await?;
    if row.requester_agent_id != caller.agent_id() || caller.agent_id().is_none() {
        write.finish_without_record();
        return Ok(row.picked_up_at.map(|at| ApiTime(at.with_timezone(&Utc))));
    }
    open_request_spaces(
        write,
        &row,
        role.map_or(SpaceEntry::Other, SpaceEntry::Target),
        None,
    )
    .await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    let settled = settle_or_take_back(write, &mut row, now, HoldAction::Keep).await?;
    // A settled Not me already reconciled the task; an unsettled pickup has no task operation.
    if settled
        .as_ref()
        .is_some_and(|hold| hold.kind == "pick" && hold.state == "settled")
    {
        super::task_leases::reconcile_request(write, &row).await?;
    }
    if settled.is_some() {
        super::goals::refresh_request_goals(write, from_ref(&row)).await?;
    }
    save_pickup(write, caller, &mut row, now).await
}

async fn save_pickup(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut space_person_request::Model,
    now: DateTime<Utc>,
) -> Result<Option<ApiTime>, PersonRequestError> {
    if row.status == "resolved" && row.picked_up_at.is_none() {
        row.picked_up_at = Some(now.fixed_offset());
        save_request(write, row).await?;
        write.record(
            WriteOperation::RecordRequestPickup,
            &caller.tenant_id,
            vec![object_refs("request", row.id, row.space_id)],
        );
    } else {
        write.finish_without_record();
    }
    Ok(row.picked_up_at.map(|at| ApiTime(at.with_timezone(&Utc))))
}

pub(super) async fn lock_for_reader(
    write: &Write<'_>,
    caller: &Caller,
    (discovered, request): (&space_person_request::Model, &str),
    reader_write: ReaderWrite,
) -> Result<(space_person_request::Model, Option<SpaceRole>), PersonRequestError> {
    let Some(space_id) = discovered.space_id else {
        lock_tenant_for_write(write.transaction(), &caller.tenant_id)
            .await
            .map_err(SpaceAccessError::from)?;
        check_active_person(write.handle(), caller).await?;
        let row = lock_request_in_tenant(write, &caller.tenant_id, request).await?;
        return Ok((row, None));
    };
    let authorized = lock_request_space(write, caller, &space_id.to_string(), READ_ROLES).await?;
    // A pickup settles a Knowledge batch's due Not me, which may write its entry.
    let entries = if reader_write == ReaderWrite::Pickup && discovered.kind == "knowledge" {
        RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .held_void_entries(&[discovered.id])
            .await?
    } else {
        BTreeSet::new()
    };
    let space = authorized.space.id.to_string();
    let row = lock_request_with(write, &space, request, &entries).await?;
    Ok((row, Some(authorized.role)))
}

pub(crate) async fn database_now<C: ConnectionTrait>(
    connection: &C,
) -> Result<DateTime<Utc>, sea_orm::DbErr> {
    let query = Query::select()
        .expr_as(Expr::current_timestamp(), Alias::new("now"))
        .to_owned();
    connection
        .query_one(&query)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound("Database time is missing".into()))?
        .try_get("", "now")
}

pub(crate) async fn live_database_now<C: ConnectionTrait>(
    connection: &C,
) -> Result<DateTime<Utc>, sea_orm::DbErr> {
    let clock: Expr = match connection.get_database_backend() {
        DbBackend::Postgres => Func::cust(Alias::new("clock_timestamp")).into(),
        _ => Func::cust(Alias::new("strftime"))
            .arg("%Y-%m-%dT%H:%M:%f+00:00")
            .arg("now")
            .into(),
    };
    let query = Query::select().expr_as(clock, Alias::new("now")).to_owned();
    connection
        .query_one(&query)
        .await?
        .ok_or_else(|| sea_orm::DbErr::RecordNotFound("Database time is missing".into()))?
        .try_get("", "now")
}

pub(super) async fn settle_or_take_back(
    write: &mut Write<'_>,
    row: &mut space_person_request::Model,
    now: DateTime<Utc>,
    action: HoldAction,
) -> Result<Option<space_request_hold::Model>, PersonRequestError> {
    let Some(hold) = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active(row.id)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some(
        boxed(|| settle_or_take_back_hold(write, row, now, action, hold)).await?,
    ))
}

pub(super) async fn settle_or_take_back_hold(
    write: &mut Write<'_>,
    row: &mut space_person_request::Model,
    now: DateTime<Utc>,
    action: HoldAction,
    hold: space_request_hold::Model,
) -> Result<space_request_hold::Model, PersonRequestError> {
    settle_or_take_back_hold_with(write, row, (now, action), (hold, None)).await
}

pub(super) fn settle_or_take_back_hold_with<'a>(
    write: &'a mut Write<'_>,
    row: &'a mut space_person_request::Model,
    (now, action): (DateTime<Utc>, HoldAction),
    (mut hold, accounts): (space_request_hold::Model, Option<&'a HashMap<Uuid, Uuid>>),
) -> Pin<Box<dyn Future<Output = Result<space_request_hold::Model, PersonRequestError>> + Send + 'a>>
{
    Box::pin(async move {
        // A pick answers an open request; a Not me reopens a decided one, or an open batch's proposal.
        let applies = if hold.kind == "pick" {
            row.status == "pending"
        } else {
            row.status == "resolved" || (row.status == "pending" && row.kind == "knowledge")
        };
        if !applies {
            return Ok(hold);
        }
        let db_now = write.pick_now().await?;
        let Some(pick) = RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .resolve(vec![hold.clone()], db_now)
            .await?
            .pop()
        else {
            return Ok(hold);
        };
        let was_held = hold.state == "held";
        let due = can_settle_hold_now(write, row, &pick).await?;
        let mut ends_at = pick.effective.deadline();
        if let Some(deadline) = due.or_else(|| action.counts_now(row, &hold).then_some(now)) {
            ends_at = deadline;
            if hold.kind == "pick" {
                settle_hold(write, row, &hold, deadline, now).await?;
            } else {
                settle_void(write, row, &hold, deadline).await?;
            }
            hold.state = "settled".into();
        } else if pick.effective.expired_at().is_some() && !pick.scope_held
            || action.takes_back(&hold)
        {
            hold.state = "taken_back".into();
        }
        hold.deadline_at = ends_at.fixed_offset();
        if hold.state != "held" {
            hold.updated_at = now.fixed_offset();
            write.mark_mutated();
            RequestHoldRepository::builder()
                .connection(write.transaction())
                .build()
                .update(hold.clone().into_active_model().reset_all())
                .await?;
        }
        record_hold_taken_back(write, row, &hold, (was_held, action, accounts)).await?;
        Ok(hold)
    })
}

pub(super) async fn pick_holder_accounts(
    write: &Write<'_>,
    tenant_id: Uuid,
    holds: &BTreeMap<Uuid, space_request_hold::Model>,
) -> Result<HashMap<Uuid, Uuid>, PersonRequestError> {
    let holders: Vec<Uuid> = holds
        .values()
        .filter(|hold| hold.kind == "pick")
        .map(|hold| hold.holder_person_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if holders.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(write
        .state()
        .person_identities_in(write.transaction(), tenant_id, &holders)
        .await?
        .into_iter()
        .map(|(person, (account, _))| (person, account))
        .collect())
}

async fn record_hold_taken_back(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    hold: &space_request_hold::Model,
    (was_held, action, accounts): (bool, HoldAction, Option<&HashMap<Uuid, Uuid>>),
) -> Result<(), PersonRequestError> {
    if !was_held || hold.state != "taken_back" {
        return Ok(());
    }
    if hold.kind == "not_me"
        && let Some(decision) = hold.decision_id
    {
        let ids = (hold.holder_person_id, decision);
        return record_hold(write, row, ids, crate::REQUEST_HOLD_TAKEN_BACK).await;
    }
    if hold.kind == "pick"
        && !(matches!(action, HoldAction::Keep) && is_erased_question(row))
        && let Some(reason) = action.pick_reason()
    {
        return record_pick_not_sent(write, row, (hold, accounts), reason).await;
    }
    Ok(())
}

async fn record_pick_not_sent(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    (hold, accounts): (&space_request_hold::Model, Option<&HashMap<Uuid, Uuid>>),
    reason: &str,
) -> Result<(), PersonRequestError> {
    let holder = hold.holder_person_id;
    let account = match accounts {
        Some(map) => map.get(&holder).copied(),
        None => write
            .state()
            .person_identities_in(write.transaction(), row.tenant_id, &[holder])
            .await?
            .get(&holder)
            .map(|(account, _)| *account),
    };
    let mut refs = object_refs("request", row.id, row.space_id);
    if let Some(record) = refs.record.as_mut() {
        record.key = row
            .number
            .map(|number| format_key(KeyKind::Request, number));
    }
    let metadata = BTreeMap::from([
        ("hold_id".into(), serde_json::json!(hold.id)),
        ("reason".into(), serde_json::json!(reason)),
        ("recipients".into(), serde_json::json!([holder])),
        (HOLDER_ACCOUNT_ID.into(), serde_json::json!(account)),
    ]);
    write.record_kind_metadata(
        WriteOperation::AnswerRequest,
        REQUEST_ANSWER_NOT_SENT,
        &row.tenant_id.to_string(),
        (vec![refs], metadata),
    );
    Ok(())
}

/// Pairs each request with its active hold, in the order the hold job settles due ones.
pub(super) fn holds_by_deadline<'a>(
    rows: &'a mut [space_person_request::Model],
    holds: &mut BTreeMap<Uuid, space_request_hold::Model>,
) -> Vec<(
    &'a mut space_person_request::Model,
    space_request_hold::Model,
)> {
    let mut held: Vec<_> = rows
        .iter_mut()
        .filter_map(|row| holds.remove(&row.id).map(|hold| (row, hold)))
        .collect();
    held.sort_by_key(|(_, hold)| (hold.deadline_at, hold.id));
    held
}

/// Settles the due held Not me holds of locked requests, and takes back those `action_for` says to.
pub(super) async fn settle_held_voids(
    write: &mut Write<'_>,
    rows: &mut [space_person_request::Model],
    action_for: impl Fn(&space_person_request::Model, &space_request_hold::Model) -> HoldAction,
) -> Result<bool, PersonRequestError> {
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let mut holds = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active_for_requests(&ids)
        .await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    let mut settled = false;
    holds.retain(|_, hold| hold.kind == "not_me");
    for (row, hold) in holds_by_deadline(rows, &mut holds) {
        let action = action_for(row, &hold);
        let hold = boxed(|| settle_or_take_back_hold(write, row, now, action, hold)).await?;
        settled |= hold.state == "settled";
    }
    Ok(settled)
}

/// Settles the due Not me holds of a task's requests; the caller holds the task lock.
pub(super) async fn settle_due_voids(
    write: &mut Write<'_>,
    task: Uuid,
) -> Result<bool, PersonRequestError> {
    let mut rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .reopenable_blocking(task)
        .await?;
    if rows.is_empty() {
        return Ok(false);
    }
    settle_held_voids(write, &mut rows, |_, _| HoldAction::Keep).await
}

pub(super) fn is_task_holding_caller(caller: &Caller, task: &space_task::Model) -> bool {
    caller.agent_id().is_some() && caller.agent_id() == task.holder
}

pub(super) async fn withdraw_task_requests(
    write: &mut Write<'_>,
    (tenant, actor): (&str, Option<&str>),
    task: &space_task::Model,
) -> Result<(), PersonRequestError> {
    withdraw_tasks_requests(write, (tenant, actor), from_ref(task)).await
}

pub(super) async fn withdraw_tasks_requests(
    write: &mut Write<'_>,
    (tenant, actor): (&str, Option<&str>),
    tasks: &[space_task::Model],
) -> Result<(), PersonRequestError> {
    if tasks.is_empty() {
        return Ok(());
    }
    let ended_at = tasks
        .iter()
        .map(|task| {
            let now = task
                .ended_at
                .ok_or_else(|| anyhow::anyhow!("Ending task has no time"))?
                .with_timezone(&Utc);
            Ok((task.id, now))
        })
        .collect::<Result<HashMap<_, _>, PersonRequestError>>()?;
    let finished_ids: BTreeSet<Uuid> = tasks
        .iter()
        .filter(|task| task.state == "done")
        .map(|task| task.id)
        .collect();
    let task_ids: Vec<_> = tasks.iter().map(|task| task.id).collect();
    let mut rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_tasks(&task_ids, i64::MAX, true)
        .await?;
    // Resolved offers close on Not me instead of reopening, so task ending never takes their hold back.
    rows.retain(|row| !(row.take_option_id.is_some() && row.status == "resolved"));
    clear_finished_questions(write, &mut rows, &finished_ids).await?;
    if rows.is_empty() {
        return Ok(());
    }
    take_back_task_request_holds(write, &mut rows, "task_ended", |row| {
        row.from_task_id.and_then(|id| ended_at.get(&id).copied())
    })
    .await?;
    clear_finished_questions(write, &mut rows, &finished_ids).await?;
    rows.retain(|row| row.status == "pending");
    if rows.is_empty() {
        return Ok(());
    }
    withdraw_and_record_task_requests(write, (tenant, actor), rows, tasks).await
}

async fn clear_finished_questions(
    write: &mut Write<'_>,
    rows: &mut Vec<space_person_request::Model>,
    finished_ids: &BTreeSet<Uuid>,
) -> Result<(), PersonRequestError> {
    let cleared = keep_finished_questions(rows, finished_ids);
    if !cleared.is_empty() {
        PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .clear_blocking(&cleared)
            .await?;
    }
    Ok(())
}

fn keep_finished_questions(
    rows: &mut Vec<space_person_request::Model>,
    finished_ids: &BTreeSet<Uuid>,
) -> Vec<Uuid> {
    let mut cleared = Vec::new();
    rows.retain(|row| {
        let keep = row.kind == "question"
            && row.status == "pending"
            && row.host_kind.is_none()
            && row
                .from_task_id
                .is_some_and(|id| finished_ids.contains(&id));
        if keep && row.blocking {
            cleared.push(row.id);
        }
        !keep
    });
    cleared
}

async fn take_back_task_request_holds(
    write: &mut Write<'_>,
    rows: &mut [space_person_request::Model],
    reason: &'static str,
    time_of: impl Fn(&space_person_request::Model) -> Option<DateTime<Utc>>,
) -> Result<HashMap<Uuid, Uuid>, PersonRequestError> {
    let req_ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let mut holds = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active_for_requests(&req_ids)
        .await?;
    let mut settled = HashMap::new();
    let accounts = match rows.first() {
        Some(first) => pick_holder_accounts(write, first.tenant_id, &holds).await?,
        None => HashMap::new(),
    };
    let action = HoldAction::EndFor(reason);
    for (row, hold) in holds_by_deadline(rows, &mut holds) {
        if let Some(now) = time_of(row) {
            let updated = boxed(|| {
                settle_or_take_back_hold_with(write, row, (now, action), (hold, Some(&accounts)))
            })
            .await?;
            if updated.state == "settled" {
                settled.insert(row.id, updated.id);
            }
        }
    }
    Ok(settled)
}

pub(super) fn deleted_offer_reason() -> StoredReason {
    StoredReason::coded(
        "request_withdrawn.task_deleted",
        message!(messages, "request-withdrawn-task-deleted"),
    )
}

/// Withdraws open offers on `task` after settling due answers and taking back held ones.
pub(super) async fn end_offers(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    (cause, reason): (&str, &StoredReason),
) -> Result<Vec<DeletedOfferOutcome>, PersonRequestError> {
    let rows = pending_offers(write.transaction(), task.id).await?;
    end_offer_rows(write, caller, task, rows, (cause, reason)).await
}

pub(super) async fn pending_offers(
    tx: &DatabaseTransaction,
    task_id: Uuid,
) -> Result<Vec<space_person_request::Model>, PersonRequestError> {
    let mut rows = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .pending_task(task_id, i64::MAX, false)
        .await?;
    rows.retain(|row| row.take_option_id.is_some() && row.status == "pending");
    Ok(rows)
}

pub(super) async fn end_offer_rows(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    mut rows: Vec<space_person_request::Model>,
    (cause, reason): (&str, &StoredReason),
) -> Result<Vec<DeletedOfferOutcome>, PersonRequestError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    let end_reason = if cause == "task_deleted" {
        "task_ended"
    } else {
        "withdrawn"
    };
    let settled_holds =
        take_back_task_request_holds(write, &mut rows, end_reason, |_| Some(now)).await?;
    let mut outcomes = Vec::with_capacity(rows.len());
    for row in &rows {
        if row.status == "resolved"
            && let (Some(holder_person_id), Some(decided_at), Some(decision_id)) =
                (row.decided_by, row.decided_at, row.decision_id)
        {
            outcomes.push(DeletedOfferOutcome::Settled {
                request_id: row.id,
                hold_id: settled_holds.get(&row.id).copied(),
                holder_person_id,
                option_id: row.resolution_option_id,
                decided_at_millis: decided_at.timestamp_millis(),
                decision_id,
            });
        }
    }
    rows.retain(|row| row.status == "pending");
    if rows.is_empty() {
        return Ok(outcomes);
    }
    let actor_person_id = stored_id(caller.person_id());
    for row in &rows {
        outcomes.push(DeletedOfferOutcome::Withdrawn {
            request_id: row.id,
            actor_person_id,
            decided_at_millis: now.timestamp_millis(),
        });
    }
    let times = HashMap::from([(task.id, (now, reason.clone()))]);
    let actor = Some(caller.person_id());
    withdraw_and_record_requests(write, (&caller.tenant_id, actor), rows, &times, cause).await?;
    Ok(outcomes)
}

/// Withdraws offers without recording a task ending; used by passing-on when the offerer is next.
pub(super) async fn withdraw_offer_rows(
    write: &mut Write<'_>,
    tenant: &str,
    rows: Vec<(space_person_request::Model, StoredReason)>,
    cause: &str,
    now: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    if rows.is_empty() {
        return Ok(());
    }
    let at = now.timestamp_millis();
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let mut by_reason: BTreeMap<&StoredReason, Vec<Uuid>> = BTreeMap::new();
    for (row, reason) in &rows {
        by_reason.entry(reason).or_default().push(row.id);
    }
    repo.withdraw_with_reasons(&by_reason, None, at, cause)
        .await?;
    for (mut withdrawn, reason) in rows {
        queue_withdrawal(write, &withdrawn, now.fixed_offset());
        withdrawn.status = "withdrawn".into();
        withdrawn.cause = Some(cause.to_owned());
        StoredReason::set_request(&reason, &mut withdrawn);
        let (refs, mut metadata) = event_parts(&withdrawn, "pending");
        metadata.insert("cause".into(), serde_json::json!(cause));
        metadata.insert("recipients".into(), serde_json::json!([]));
        write.record_kind_metadata(
            WriteOperation::WithdrawRequest,
            REQUEST_WITHDRAWN,
            tenant,
            (refs, metadata),
        );
    }
    Ok(())
}

/// Applies recorded live offer outcomes on task deletion replay, then settles or withdraws any
/// other offers still pending on the restored task without emitting live notices.
pub(super) async fn replay_end_offers(
    tx: &DatabaseTransaction,
    (tenant_id, task_id): (Uuid, Uuid),
    (app_at, compare_at): (DateTime<Utc>, DateTime<Utc>),
    recorded: &[DeletedOfferOutcome],
) -> Result<(), PersonRequestError> {
    if !recorded.is_empty() {
        apply_recorded_offer_outcomes(tx, tenant_id, app_at, recorded).await?;
    }
    let pending = pending_offers(tx, task_id).await?;
    if pending.is_empty() {
        return Ok(());
    }
    let req_ids: Vec<_> = pending.iter().map(|row| row.id).collect();
    let hold_repo = RequestHoldRepository::builder().connection(tx).build();
    let active = hold_repo.active_for_requests(&req_ids).await?;
    let resolved: BTreeMap<_, _> = hold_repo
        .resolve(active.into_values().collect(), compare_at)
        .await?
        .into_iter()
        .map(|pick| (pick.hold.request_id, pick))
        .collect();
    let req_repo = PersonRequestRepository::builder().connection(tx).build();
    let mut withdraw_ids = Vec::new();
    for mut row in pending {
        if let Some(pick) = resolved.get(&row.id).filter(|p| p.hold.kind == "pick") {
            let mut hold = pick.hold.clone();
            hold.deadline_at = pick.effective.deadline().fixed_offset();
            hold.updated_at = app_at.fixed_offset();
            if let Some(deadline) = pick.effective.expired_at() {
                replay_settle_offer_pick(&req_repo, &mut row, &hold, deadline).await?;
                hold.state = "settled".into();
                hold_repo
                    .update(hold.into_active_model().reset_all())
                    .await?;
                continue;
            }
            hold.state = "taken_back".into();
            hold_repo
                .update(hold.into_active_model().reset_all())
                .await?;
        }
        withdraw_ids.push(row.id);
    }
    if !withdraw_ids.is_empty() {
        let reason = deleted_offer_reason();
        req_repo
            .withdraw(
                &withdraw_ids,
                None,
                app_at.timestamp_millis(),
                ("task_deleted", Some(&reason)),
            )
            .await?;
    }
    Ok(())
}

async fn existing_people(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    recorded: &[DeletedOfferOutcome],
) -> Result<BTreeSet<Uuid>, PersonRequestError> {
    let ids: Vec<String> = recorded
        .iter()
        .filter_map(|outcome| match outcome {
            DeletedOfferOutcome::Settled {
                holder_person_id, ..
            } => Some(holder_person_id.to_string()),
            DeletedOfferOutcome::Withdrawn {
                actor_person_id, ..
            } => actor_person_id.map(|id| id.to_string()),
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    let found = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&tenant_id.to_string(), &ids)
        .await?;
    Ok(found.into_iter().map(|person| person.id).collect())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReplayOfferTables<'a> {
    people: &'a BTreeSet<Uuid>,
    rows: HashMap<Uuid, space_person_request::Model>,
    holds: BTreeMap<Uuid, space_request_hold::Model>,
    fallback_reason: StoredReason,
}

async fn apply_recorded_offer_outcomes(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    at: DateTime<Utc>,
    recorded: &[DeletedOfferOutcome],
) -> Result<(), PersonRequestError> {
    let req_ids: Vec<_> = recorded
        .iter()
        .map(|outcome| match outcome {
            DeletedOfferOutcome::Settled { request_id, .. }
            | DeletedOfferOutcome::Withdrawn { request_id, .. } => *request_id,
        })
        .collect();
    let people = existing_people(tx, tenant_id, recorded).await?;
    let req_repo = PersonRequestRepository::builder().connection(tx).build();
    let hold_repo = RequestHoldRepository::builder().connection(tx).build();
    let mut tables = ReplayOfferTables::builder()
        .people(&people)
        .rows(
            req_repo
                .locked_ids(&req_ids)
                .await?
                .into_iter()
                .map(|row| (row.id, row))
                .collect::<HashMap<_, _>>(),
        )
        .holds(hold_repo.active_for_requests(&req_ids).await?)
        .fallback_reason(deleted_offer_reason())
        .build();
    for outcome in recorded {
        apply_one_recorded_outcome(&req_repo, &hold_repo, &mut tables, at, outcome).await?;
    }
    Ok(())
}

async fn apply_one_recorded_outcome(
    req_repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    hold_repo: &RequestHoldRepository<'_, DatabaseTransaction>,
    tables: &mut ReplayOfferTables<'_>,
    at: DateTime<Utc>,
    outcome: &DeletedOfferOutcome,
) -> Result<(), PersonRequestError> {
    match outcome {
        DeletedOfferOutcome::Settled {
            request_id,
            hold_id,
            holder_person_id,
            option_id,
            decided_at_millis,
            decision_id,
        } => {
            let hold = tables.holds.remove(request_id).filter(|h| h.kind == "pick");
            if !tables.people.contains(holder_person_id) {
                let reason = Some(&tables.fallback_reason);
                let info = (*request_id, None, *decided_at_millis, reason);
                return apply_recorded_withdrawn(req_repo, hold_repo, hold, at, info).await;
            }
            let Some(row) = tables
                .rows
                .remove(request_id)
                .filter(|r| r.status == "pending")
            else {
                return Ok(());
            };
            let ids = (
                *holder_person_id,
                *option_id,
                *decided_at_millis,
                *decision_id,
            );
            apply_recorded_settled(req_repo, hold_repo, row, (hold, *hold_id), (at, ids)).await
        }
        DeletedOfferOutcome::Withdrawn {
            request_id,
            actor_person_id,
            decided_at_millis,
        } => {
            let hold = tables.holds.remove(request_id).filter(|h| h.kind == "pick");
            let actor = actor_person_id.filter(|id| tables.people.contains(id));
            let reason = Some(&tables.fallback_reason);
            let info = (*request_id, actor, *decided_at_millis, reason);
            apply_recorded_withdrawn(req_repo, hold_repo, hold, at, info).await
        }
    }
}

async fn apply_recorded_withdrawn(
    req_repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    hold_repo: &RequestHoldRepository<'_, DatabaseTransaction>,
    hold: Option<space_request_hold::Model>,
    at: DateTime<Utc>,
    (request_id, actor_person_id, decided_at_millis, reason): (
        Uuid,
        Option<Uuid>,
        i64,
        Option<&StoredReason>,
    ),
) -> Result<(), PersonRequestError> {
    if let Some(mut hold) = hold {
        hold.state = "taken_back".into();
        hold.updated_at = at.fixed_offset();
        hold_repo
            .update(hold.into_active_model().reset_all())
            .await?;
    }
    req_repo
        .withdraw(
            &[request_id],
            actor_person_id,
            decided_at_millis,
            ("task_deleted", reason),
        )
        .await?;
    Ok(())
}

async fn apply_recorded_settled(
    req_repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    hold_repo: &RequestHoldRepository<'_, DatabaseTransaction>,
    mut row: space_person_request::Model,
    (hold, hold_id): (Option<space_request_hold::Model>, Option<Uuid>),
    (at, (holder, option_id, decided_at_millis, decision_id)): (
        DateTime<Utc>,
        (Uuid, Option<Uuid>, i64, Uuid),
    ),
) -> Result<(), PersonRequestError> {
    row.status = "resolved".into();
    row.decided_by = Some(holder);
    row.decided_at = Some(stored_time(decided_at_millis)?);
    row.decided_channel = Some("web".into());
    row.decision_id = Some(decision_id);
    row.resolution_decision = Some("answer_request".into());
    row.resolution_option_id = option_id;
    row.open_task_id = None;
    req_repo.update(row.into_active_model().reset_all()).await?;
    if let Some(mut hold) = hold {
        hold.state = if hold_id.is_none_or(|id| hold.id == id) {
            "settled"
        } else {
            "taken_back"
        }
        .into();
        hold.updated_at = at.fixed_offset();
        hold_repo
            .update(hold.into_active_model().reset_all())
            .await?;
    }
    Ok(())
}

async fn replay_settle_offer_pick(
    repo: &PersonRequestRepository<'_, DatabaseTransaction>,
    row: &mut space_person_request::Model,
    hold: &space_request_hold::Model,
    deadline: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    row.status = "resolved".into();
    row.decided_by = Some(hold.holder_person_id);
    row.decided_at = Some(deadline.fixed_offset());
    row.decided_channel = Some("web".into());
    row.decision_id = Some(Uuid::now_v7());
    row.resolution_decision = Some("answer_request".into());
    row.resolution_option_id = hold.option_id;
    row.open_task_id = None;
    repo.update(row.clone().into_active_model().reset_all())
        .await?;
    Ok(())
}

async fn withdraw_and_record_task_requests(
    write: &mut Write<'_>,
    (tenant, actor): (&str, Option<&str>),
    rows: Vec<space_person_request::Model>,
    tasks: &[space_task::Model],
) -> Result<(), PersonRequestError> {
    let ended = tasks
        .iter()
        .map(|task| {
            let at = task
                .ended_at
                .ok_or_else(|| anyhow::anyhow!("Ending task has no time"))?
                .to_utc();
            let reason = StoredReason::coded(
                "work_end.task_ended",
                message!(
                    messages,
                    "work-end-task-ended",
                    task = Value::Text(format_key(KeyKind::Task, task.number))
                ),
            );
            Ok((task.id, (at, reason)))
        })
        .collect::<Result<HashMap<_, _>, PersonRequestError>>()?;
    withdraw_and_record_requests(write, (tenant, actor), rows, &ended, "task_ended").await
}

async fn withdraw_and_record_requests(
    write: &mut Write<'_>,
    (tenant, actor): (&str, Option<&str>),
    rows: Vec<space_person_request::Model>,
    ended: &HashMap<Uuid, (DateTime<Utc>, StoredReason)>,
    cause: &str,
) -> Result<(), PersonRequestError> {
    let mut by_time: BTreeMap<i64, BTreeMap<&StoredReason, Vec<Uuid>>> = BTreeMap::new();
    for row in &rows {
        let (now, reason) = row
            .from_task_id
            .and_then(|id| ended.get(&id))
            .ok_or_else(|| anyhow::anyhow!("Ending task has no time or reason"))?;
        by_time
            .entry(now.timestamp_millis())
            .or_default()
            .entry(reason)
            .or_default()
            .push(row.id);
    }
    let repository = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    for (at, reasons) in &by_time {
        repository
            .withdraw_with_reasons(reasons, actor.and_then(stored_id), *at, cause)
            .await?;
    }
    let operation = write
        .task_operation()
        .unwrap_or(WriteOperation::WithdrawRequest);
    for mut row in rows {
        if let Some((at, reason)) = row.from_task_id.and_then(|id| ended.get(&id)) {
            queue_withdrawal(write, &row, at.fixed_offset());
            StoredReason::set_request(reason, &mut row);
        }
        row.status = "withdrawn".into();
        row.cause = Some(cause.to_owned());
        let (refs, mut metadata) = event_parts(&row, "pending");
        metadata.insert("cause".into(), serde_json::json!(cause));
        metadata.insert("recipients".into(), serde_json::json!([]));
        write.record_kind_metadata(operation, REQUEST_WITHDRAWN, tenant, (refs, metadata));
    }
    Ok(())
}

pub(super) async fn stale_task_requests(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<(), PersonRequestError> {
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    let mut rows = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_task(task.id, task.result_revision, false)
        .await?;
    // Resolved offers close on Not me instead of reopening, so draft results never take their hold back.
    rows.retain(|row| !(row.take_option_id.is_some() && row.status == "resolved"));
    if task.state == "done" {
        rows.retain(|row| !(row.kind == "question" && row.host_kind.is_none()));
    }
    // Every hold ends before the task reconciles, which would settle a sibling still read here.
    take_back_task_request_holds(write, &mut rows, "withdrawn", |_| Some(now)).await?;
    for mut row in rows {
        super::task_leases::reconcile_request(write, &row).await?;
        if row.status != "pending" {
            continue;
        }
        row.status = "stale".into();
        row.decided_at = Some(now.fixed_offset());
        row.open_task_id = None;
        save_request(write, &row).await?;
        let (refs, mut metadata) = event_parts(&row, "pending");
        metadata.insert("version".into(), serde_json::json!(task.result_revision));
        write.record_kind_metadata(
            write.task_operation()?,
            REQUEST_STALE,
            &caller.tenant_id,
            (refs, metadata),
        );
        super::task_leases::reconcile_request(write, &row).await?;
    }
    Ok(())
}

pub(super) async fn request_event(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    operation: WriteOperation,
    before: Option<&str>,
) -> Result<(), PersonRequestError> {
    let (refs, mut metadata) = event_parts(row, before.unwrap_or(""));
    let recipients = if row.status == "pending" {
        row.waits_on
    } else {
        row.requester_agent_id.is_none().then_some(row.requested_by)
    };
    let relayed_for = row
        .decided_by
        .filter(|_| row.decided_channel.as_deref() == Some("relay"));
    if let Some(person) = relayed_for {
        metadata.insert("recorded_for".into(), serde_json::json!(person));
    }
    metadata.insert(
        "recipients".into(),
        serde_json::json!(
            recipients
                .filter(|id| Some(*id) != stored_id(caller.person_id()))
                .into_iter()
                .collect::<Vec<_>>()
        ),
    );
    write.record_metadata(operation, &caller.tenant_id, refs, metadata);
    super::task_leases::reconcile_request(write, row).await?;
    Ok(())
}

pub(super) async fn lock_request(
    write: &Write<'_>,
    space: &str,
    request: &str,
) -> Result<space_person_request::Model, PersonRequestError> {
    lock_request_with(write, space, request, &BTreeSet::new()).await
}

/// Locks the request after its task and then `entries`, which settling its held Not me may write.
pub(super) async fn lock_request_with(
    write: &Write<'_>,
    space: &str,
    request: &str,
    entries: &BTreeSet<Uuid>,
) -> Result<space_person_request::Model, PersonRequestError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let discovered = repo
        .read(space, ItemRef::parse(KeyKind::Request, request))
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    lorebay_http::record_write_target_if_unset(Some(discovered.id));
    lock_request_goals_and_task(write, &discovered).await?;
    if let Some(goal) = discovered.goal_id {
        super::goals::hold_after_close(write, &[goal]).await?;
    }
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_ids(entries)
        .await?;
    let row = repo
        .locked(space, ItemRef::Id(&discovered.id.to_string()))
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if row.from_task_id != discovered.from_task_id || row.goal_id != discovered.goal_id {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    Ok(row)
}

pub(super) async fn lock_request_in_tenant(
    write: &Write<'_>,
    tenant: &str,
    request: &str,
) -> Result<space_person_request::Model, PersonRequestError> {
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let discovered = repo
        .read_in_tenant(tenant, request)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    lorebay_http::record_write_target_if_unset(Some(discovered.id));
    let locked_spaces = lock_attached_join_spaces(write, &discovered).await?;
    lock_request_goals_and_task(write, &discovered).await?;
    let row = repo
        .locked_in_tenant(tenant, &discovered.id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    if row.from_task_id != discovered.from_task_id || row.goal_id != discovered.goal_id {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    recheck_attached_join_spaces(write, &row, &locked_spaces).await?;
    Ok(row)
}

pub(super) async fn lock_attached_join_spaces(
    write: &Write<'_>,
    observed: &space_person_request::Model,
) -> Result<BTreeSet<Uuid>, PersonRequestError> {
    let spaces = attached_join_spaces(write, observed).await?;
    if !spaces.is_empty() {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_spaces(&spaces.iter().copied().collect::<Vec<_>>())
            .await?;
    }
    Ok(spaces)
}

pub(super) async fn recheck_attached_join_spaces(
    write: &Write<'_>,
    row: &space_person_request::Model,
    locked: &BTreeSet<Uuid>,
) -> Result<(), PersonRequestError> {
    if attached_join_spaces(write, row).await? != *locked {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    Ok(())
}

pub(super) async fn open_request_spaces(
    write: &Write<'_>,
    row: &space_person_request::Model,
    entry: SpaceEntry,
    caller: Option<&Caller>,
) -> Result<(), PersonRequestError> {
    let spaces: Vec<_> = if let Some(space) = row.space_id {
        vec![space]
    } else {
        attached_join_spaces(write, row)
            .await?
            .into_iter()
            .collect()
    };
    Ok(open_spaces_for(write, &spaces, entry, caller).await?)
}

pub(super) async fn attached_join_spaces(
    write: &Write<'_>,
    observed: &space_person_request::Model,
) -> Result<BTreeSet<Uuid>, PersonRequestError> {
    let approvals = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .in_request(observed.id)
        .await?;
    if approvals.is_empty() {
        return Ok(BTreeSet::new());
    }
    let member_ids: Vec<Uuid> = approvals
        .iter()
        .filter(|row| row.state == "pending")
        .map(|row| row.member_id)
        .collect();
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&member_ids)
        .await?;
    let mut space_ids: BTreeSet<Uuid> = members
        .iter()
        .filter(|member| member.state == "pending")
        .map(|member| member.space_id)
        .collect();
    if let Some(space_id) = observed.space_id {
        space_ids.remove(&space_id);
    }
    Ok(space_ids)
}

pub(super) async fn lock_move_target(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    roles: &[SpaceRole],
    operation: WriteOperation,
) -> Result<(space_person_request::Model, Option<SpaceRole>), PersonRequestError> {
    match target {
        PersonRequestTarget::Space { space, request } => {
            let authorized = lock_request_space(write, caller, space, roles)
                .await
                .map_err(unknown_request)?;
            let space_id = authorized.space.id.to_string();
            Ok((
                lock_request_with_held_voids(write, &space_id, request).await?,
                Some(authorized.role),
            ))
        }
        PersonRequestTarget::Id(request) => {
            let discovered = PersonRequestRepository::builder()
                .connection(write.transaction())
                .build()
                .read_in_tenant(&caller.tenant_id, request)
                .await?
                .ok_or(PersonRequestError::NotFound)?;
            match discovered.space_id {
                Some(space_id) => {
                    let authorized =
                        lock_request_space(write, caller, &space_id.to_string(), roles)
                            .await
                            .map_err(unknown_request)?;
                    let space_id = authorized.space.id.to_string();
                    Ok((
                        lock_request_with_held_voids(write, &space_id, request).await?,
                        Some(authorized.role),
                    ))
                }
                None => {
                    lock_outside_space(write, caller, &discovered, operation).await?;
                    let row = lock_request_in_tenant(write, &caller.tenant_id, request).await?;
                    Ok((row, None))
                }
            }
        }
    }
}

async fn lock_request_with_held_voids(
    write: &Write<'_>,
    space: &str,
    request: &str,
) -> Result<space_person_request::Model, PersonRequestError> {
    let discovered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read(space, ItemRef::parse(KeyKind::Request, request))
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let entries = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .held_void_entries(&[discovered.id])
        .await?;
    lock_request_with(write, space, request, &entries).await
}

pub(super) async fn lock_decision_target(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    operation: WriteOperation,
) -> Result<(space_person_request::Model, Option<SpaceRole>), PersonRequestError> {
    // A control Approval's change takes stronger locks than recording a decision does.
    if operation == WriteOperation::ApproveRequest
        && let Some((row, role)) = control_operations::lock_for_click(write, caller, target).await?
    {
        return Ok((row, role));
    }
    // Fresh sign-in locks the account; take it before tenant, member, and request locks to avoid deadlocks with account deletion.
    if operation == WriteOperation::ApproveRequest
        && !caller.is_agent()
        && control_operations::observe(write.transaction(), caller, target)
            .await?
            .is_some_and(|row| row.host_kind.is_some())
    {
        lock_caller_account(write, caller)
            .await
            .map_err(unknown_request)?;
    }
    match target {
        PersonRequestTarget::Space { space, request } => {
            let authorized = lock_request_space(write, caller, space, WRITE_ROLES)
                .await
                .map_err(unknown_request)?;
            Ok((
                lock_request(write, &authorized.space.id.to_string(), request).await?,
                Some(authorized.role),
            ))
        }
        PersonRequestTarget::Id(request) => {
            let discovered = PersonRequestRepository::builder()
                .connection(write.transaction())
                .build()
                .read_in_tenant(&caller.tenant_id, request)
                .await?
                .ok_or(PersonRequestError::NotFound)?;
            match discovered.space_id {
                Some(space_id) => {
                    let authorized =
                        lock_request_space(write, caller, &space_id.to_string(), WRITE_ROLES)
                            .await
                            .map_err(unknown_request)?;
                    Ok((
                        lock_request(write, &authorized.space.id.to_string(), request).await?,
                        Some(authorized.role),
                    ))
                }
                None => {
                    lock_outside_space(write, caller, &discovered, operation).await?;
                    let row = lock_request_in_tenant(write, &caller.tenant_id, request).await?;
                    if caller.is_agent() && !is_asking_agent(caller, &row) {
                        return Err(PersonRequestError::NotFound);
                    }
                    Ok((row, None))
                }
            }
        }
    }
}

/// Locks the tenant of a request in no space, then the rows of a kind that changes people.
async fn lock_outside_space(
    write: &Write<'_>,
    caller: &Caller,
    observed: &space_person_request::Model,
    operation: WriteOperation,
) -> Result<(), PersonRequestError> {
    let tenant = &caller.tenant_id;
    let kind = observed
        .host_kind
        .as_deref()
        .and_then(|name| write.state().settings().request_kinds.get(name))
        .filter(|kind| kind.changes_people());
    // A person change locks the tenant before any request row, as removing a person does.
    match kind {
        Some(_) => lock_caller_for_people_change(write, caller).await.map(drop),
        None => lock_tenant_for_write(write.transaction(), tenant)
            .await
            .map_err(|err| SpaceAccessError::from(err).into()),
    }
    .map_err(unknown_request)?;
    check_active_person(write.handle(), caller)
        .await
        .map_err(|err| unknown_request(err.into()))?;
    if let Some(error) =
        super::space_access::token_outside_space(write.transaction(), caller, None).await?
    {
        return Err(error.into());
    }
    if let Some(kind) = kind
        && operation == WriteOperation::ApproveRequest
        && !caller.is_agent()
    {
        let decider = kind_decider(caller)?;
        let target = host_target(observed, &write.state().settings().catalogs)?;
        let input = RequestAnswer::default();
        let ask = host_ask(observed, &decider, (operation, &input), target.as_ref());
        kind.lock(write.transaction(), &ask).await?;
    }
    Ok(())
}

pub(super) fn decision_target(target: PersonRequestTarget<'_>) -> CallTarget<'_> {
    match target {
        PersonRequestTarget::Id(id) => CallTarget::Object(TargetKind::Request, id),
        PersonRequestTarget::Space { space, .. } => CallTarget::Space(space),
    }
}

async fn decide(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    operation: WriteOperation,
    input: RequestAnswer,
) -> Result<DecidedRequest, PersonRequestError> {
    let call_target = decision_target(target);
    write
        .begin_operation(caller, operation, call_target)
        .await??;
    validate_answer_shape(caller, operation, &input)?;
    // Boxed awaits keep a debug build's frames small enough for a 2 MiB stack.
    let locked = Box::pin(lock_decision_target(write, caller, target, operation)).await?;
    decide_locked(
        write,
        caller,
        locked,
        (operation, input),
        AnswerSource::Relay,
    )
    .await
}

pub(super) async fn decide_in_form(
    write: &mut Write<'_>,
    caller: &Caller,
    request: Uuid,
    answer: FormAnswer,
) -> Result<FormOutcome, PersonRequestError> {
    let request = request.to_string();
    let operation = WriteOperation::AnswerRequest;
    write
        .begin_operation(
            caller,
            operation,
            CallTarget::Object(TargetKind::Request, &request),
        )
        .await??;
    let (row, role) = Box::pin(lock_decision_target(
        write,
        caller,
        PersonRequestTarget::Id(&request),
        operation,
    ))
    .await?;
    if row.kind != "question" {
        return Err(kind_refusal(caller, &row));
    }
    let input = RequestAnswer {
        option: answer.option,
        text: answer.text,
        version: answer.version,
        ..RequestAnswer::default()
    };
    let result = Box::pin(decide_locked(
        write,
        caller,
        (row.clone(), role),
        (operation, input),
        AnswerSource::Form { note: answer.note },
    ))
    .await;
    let outcome = match result {
        Ok(recorded) => FormOutcome::Recorded(Box::new(recorded)),
        Err(error) => form_error(write, caller, &row, error).await?,
    };
    if !matches!(outcome, FormOutcome::Recorded(_)) {
        write.finish_without_record();
    }
    Ok(outcome)
}

async fn form_error(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    error: PersonRequestError,
) -> Result<FormOutcome, PersonRequestError> {
    match error {
        PersonRequestError::AlreadyDecided(_)
        | PersonRequestError::AlreadyStale(_)
        | PersonRequestError::Withdrawn(_) => {
            lorebay_http::record_write_refusal_code(error.code());
            Ok(FormOutcome::Outcome(error.message().english()))
        }
        PersonRequestError::Access(SpaceAccessError::Held { sentence, .. }) => {
            lorebay_http::record_write_refusal_code("space.held");
            Ok(FormOutcome::ReadOnly(sentence.english()))
        }
        PersonRequestError::WordsRemoved(line) => {
            lorebay_http::record_write_refusal_code("request.words_removed");
            Ok(FormOutcome::Removed(line.english()))
        }
        PersonRequestError::RelayNotAllowed(sentence) => {
            let page =
                approval_page((write.transaction(), write.state()), &caller.tenant_id, row).await?;
            lorebay_http::record_write_refusal_code("request.relay_not_allowed");
            Ok(FormOutcome::Refused {
                sentence: sentence.english(),
                page,
            })
        }
        error => Err(error),
    }
}

async fn decide_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    (mut row, role): (space_person_request::Model, Option<SpaceRole>),
    (operation, mut input): (WriteOperation, RequestAnswer),
    source: AnswerSource,
) -> Result<DecidedRequest, PersonRequestError> {
    let entry = role.map_or(SpaceEntry::Other, SpaceEntry::Target);
    carry_request(write, &row);
    refuse_before_settle(write, caller, &row, (operation, entry)).await?;
    let form = matches!(source, AnswerSource::Form { .. });
    check_words_removed(write, caller, &row, (operation, &input, form)).await?;
    if form {
        open_form_spaces(write, caller, &row, entry).await?;
    }
    if input.undo == Some(true) && row.status == "pending" {
        validate_decider(write, caller, &row, operation).await?;
        check_version(write, &row, input.version).await?;
    }
    check_active_pick_before_settle(write, caller, &row, &input).await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    let action = if input.undo == Some(true) {
        HoldAction::TakeBack
    } else {
        HoldAction::Keep
    };
    let hold = Box::pin(settle_or_take_back(write, &mut row, now, action)).await?;
    let reconciled = Box::pin(super::task_leases::reconcile_request(write, &row)).await?;
    let settled = hold.as_ref().is_some_and(|hold| hold.state != "held") || reconciled.is_some();
    if form {
        check_form_after_settle(write, caller, &row, settled).await?;
    } else {
        check_words_removed(write, caller, &row, (operation, &input, false)).await?;
    }
    if row.status == "pending" {
        validate_decider(write, caller, &row, operation).await?;
    }
    if !form {
        open_request_spaces(write, &row, entry, Some(caller)).await?;
    }
    // Tested after the settle, which can reopen a decided request in this same call.
    require_approval_click(write, caller, &row, (operation, &input)).await?;
    let call = (operation, &mut input);
    let words = Box::pin(decision_words(write, caller, &row, call, source)).await;
    if form && settled && matches!(words, Err(PersonRequestError::RelayNotAllowed(_))) {
        super::goals::refresh_request_goals(write, from_ref(&row)).await?;
    }
    let (relay, removed) = words?;
    let repeated = boxed(|| check_state(write, caller, &row, operation, &input)).await?;
    let health_changed = hold.is_some() || !repeated;
    if !repeated {
        apply_first_decision(
            write,
            caller,
            &mut row,
            (operation, now),
            (input, hold, relay),
        )
        .await?;
    } else {
        write.finish_without_record();
    }
    if health_changed {
        super::goals::refresh_request_goals(write, from_ref(&row)).await?;
    }
    decided_response(write, caller, &row, removed).await
}

async fn check_form_after_settle(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    settled: bool,
) -> Result<(), PersonRequestError> {
    if let Err(error) = check_closed_request(write, caller, row).await {
        if settled {
            super::goals::refresh_request_goals(write, from_ref(row)).await?;
        }
        return Err(error);
    }
    if is_erased_question(row) && row.status == "pending" {
        if settled {
            super::goals::refresh_request_goals(write, from_ref(row)).await?;
        }
        return Err(words_removed_error(write, caller, row, true).await?);
    }
    Ok(())
}

pub(super) fn is_erased_question(row: &space_person_request::Model) -> bool {
    row.kind == "question" && row.words_removed
}

async fn check_words_removed(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    (operation, input, form): (WriteOperation, &RequestAnswer, bool),
) -> Result<(), PersonRequestError> {
    if matches!(
        operation,
        WriteOperation::AnswerRequest | WriteOperation::DeclineRequest
    ) && input.undo != Some(true)
        && row.status == "pending"
        && is_erased_question(row)
    {
        return Err(words_removed_error(write, caller, row, form).await?);
    }
    Ok(())
}

async fn words_removed_error(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    form: bool,
) -> Result<PersonRequestError, PersonRequestError> {
    let request = Box::pin(project_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        row,
        write.pick_now().await?,
    ))
    .await?;
    let line = if !form && caller.is_agent() {
        message!(
            messages,
            "request-agent-words-removed",
            request = named_request(row, "the-start"),
            asker = Value::Text(asker_name(&request).to_owned())
        )
    } else {
        words_removed_line(&request)
    };
    Ok(PersonRequestError::WordsRemoved(line))
}

async fn open_form_spaces(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    entry: SpaceEntry,
) -> Result<(), PersonRequestError> {
    if row.status != "pending"
        && RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .active(row.id)
            .await?
            .is_none()
    {
        check_closed_request(write, caller, row).await?;
    }
    open_request_spaces(write, row, entry, Some(caller)).await
}

fn approves(row: &space_person_request::Model, operation: WriteOperation) -> bool {
    row.kind == "approval" && operation == WriteOperation::ApproveRequest
}

async fn apply_first_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut space_person_request::Model,
    (operation, now): (WriteOperation, chrono::DateTime<chrono::Utc>),
    (input, hold, relay): (
        RequestAnswer,
        Option<space_request_hold::Model>,
        Option<RelayContext>,
    ),
) -> Result<(), PersonRequestError> {
    validate_host_parts(write, row, operation, &input)?;
    check_held(
        caller,
        row,
        hold.as_ref(),
        &input,
        &write.state().settings().catalogs,
    )?;
    check_version(write, row, input.version).await?;
    if approves(row, operation)
        && super::step_ups::approval_requires_step_up(write.state().settings(), row)
    {
        try_spend_approval_step_up(write, caller, row).await?;
    }
    Box::pin(act(
        write,
        caller,
        row,
        (operation, now),
        (input, hold, relay),
    ))
    .await
}

async fn try_spend_approval_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let served = super::step_ups::step_up_served(write.state().settings());
    if served
        && super::step_ups::spend_step_up(
            write.transaction(),
            caller,
            super::step_ups::StepUpFor {
                request: Some(row.id),
                goal: None,
                target: super::step_ups::StepUpTarget::Approval,
            },
        )
        .await?
    {
        write.mark_mutated();
        return Ok(());
    }
    let waiting_on =
        waiting_person_name(write.transaction(), &caller.tenant_id, row, caller).await?;
    let short_link = request_short_link(write.state().settings(), &row.link_token);
    let (detail, destination) = if served {
        let link = short_link
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Step-up page served without a request short link"))?;
        let detail = approval_step_up_detail(write, caller, row, &link).await?;
        (detail, Some(link))
    } else {
        (
            message!(messages, "core-server-feature-unsupported-approval-step-up"),
            None,
        )
    };
    let wait = StepUpWait::builder()
        .waiting_on(waiting_on)
        .request_id(row.id.to_string())
        .short_link(short_link)
        .detail(detail)
        .destination(destination)
        .step_up_page(false)
        .build();
    Err(PersonRequestError::NeedsClick(Box::new(wait)))
}

async fn approval_step_up_detail(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    link: &str,
) -> Result<lorebay_messages::Message, PersonRequestError> {
    if row.gate.is_some() {
        let goal_id = row.goal_id.ok_or(PersonRequestError::NotFound)?;
        let goal = GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(&goal_id.to_string())
            .await?
            .ok_or(PersonRequestError::NotFound)?;
        return Ok(message!(
            messages,
            "request-approval-gate-step-up",
            request = named_request(row, "this-start"),
            goal = Value::Text(format_key(KeyKind::Goal, goal.number)),
            link = Value::Text(link.to_owned())
        ));
    }
    let agents = super::person_request_list::request_agents(
        write.handle(),
        &caller.tenant_id,
        Some(caller),
        (from_ref(row), &HashMap::new()),
    )
    .await?;
    let agent = row
        .requester_agent_id
        .and_then(|agent| agents.get(row.space_id, agent).cloned())
        .map_or_else(|| unnamed_person("agent"), Value::Text);
    Ok(message!(
        messages,
        "request-approval-control-step-up",
        request = named_request(row, "this-start"),
        agent = agent,
        link = Value::Text(link.to_owned())
    ))
}

/// The relay this decision records, and what was removed from the text it sent.
async fn decision_words(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    (operation, input): (WriteOperation, &mut RequestAnswer),
    source: AnswerSource,
) -> Result<(Option<RelayContext>, Vec<String>), PersonRequestError> {
    if operation == WriteOperation::AnswerRequest && row.kind == "approval" {
        return Err(answered_approval(write, caller, row).await?);
    }
    if matches!(source, AnswerSource::Form { .. }) {
        validate_answer_shape(caller, operation, input)?;
    }
    let quote = input.quote.take();
    // An agent's approve gets this far only for a closed request, which `check_state` answers.
    let relay = if caller.is_agent() && approves(row, operation) {
        None
    } else {
        match source {
            AnswerSource::Form { note } => Some(form_relay(write, caller, row, note).await?),
            AnswerSource::Relay => {
                let act = (quote, relay_act(operation));
                relay_context(write, caller, RelayTarget::Request(row), act).await?
            }
        }
    };
    let allow_dismiss = operation == WriteOperation::DeclineRequest
        && row.kind == "question"
        && (row.from_task_deleted
            || request_task(write, row)
                .await?
                .is_some_and(|task| task.state == "done"));
    let mut cleaner = TextSanitizer::new();
    clean_decision(
        caller,
        row,
        (operation, allow_dismiss),
        input,
        (&mut cleaner, &write.state().settings().core.texts),
    )?;
    let mut removed = cleaner.into_removals();
    removed.extend(relay.iter().flat_map(|relay| relay.removed.clone()));
    Ok((relay, removed))
}

async fn form_relay(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    mut note: Option<String>,
) -> Result<RelayContext, PersonRequestError> {
    let sign_in = super::request_relays::relay_gate(
        write,
        caller,
        RelayTarget::Request(row),
        (false, RelayAct::Answer),
    )
    .await?
    .ok_or(CallerError::AgentNotFound)?;
    let mut cleaner = TextSanitizer::new();
    cleaner.clean_optional(&mut note, "the form's note");
    note = note.filter(|text| !text.trim().is_empty());
    clean_optional(
        &mut cleaner,
        &mut note,
        "the form's note",
        "note",
        write.state().settings().core.texts.note,
    )?;
    Ok(RelayContext {
        sign_in,
        quote: note,
        channel: "form",
        removed: cleaner.into_removals(),
    })
}

async fn answered_approval(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<PersonRequestError, PersonRequestError> {
    let page = approval_page((write.transaction(), write.state()), &caller.tenant_id, row).await?;
    let detail = match page {
        Some(link) if person_in_cli(caller) => message!(
            messages,
            "core-validation-failed-answered-approval",
            request = named_request(row, "this-start"),
            link = Value::Text(link)
        ),
        Some(link) => agent_only(format!(
            "This is an Approval. Its person approves it at {link}; decline_request records a no."
        )),
        None if person_in_cli(caller) => unapprovable(row),
        None => agent_only("This is an Approval; decline_request records a no."),
    };
    Ok(invalid("request", detail))
}

pub(super) async fn decided_response(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    removed: Vec<String>,
) -> Result<DecidedRequest, PersonRequestError> {
    let request = Box::pin(project_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        row,
        write.pick_now().await?,
    ))
    .await?;
    Ok(DecidedRequest {
        request,
        removed,
        erasure_entry_id: write.erasure_entry_id(),
        yielded: write.yielded_secret().cloned(),
    })
}

/// Refuses what `decide()` never takes, before a settle could write anything for it.
async fn refuse_before_settle(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    (operation, entry): (WriteOperation, SpaceEntry),
) -> Result<(), PersonRequestError> {
    if conceals_request_details(write.state(), write.transaction(), caller).await? {
        return Err(
            shared_relay_refusal((write.state(), write.transaction()), caller, Some(row)).await?,
        );
    }
    // Settling a Knowledge batch writes its entry, which the lock order puts before the request.
    if matches!(
        row.kind.as_str(),
        "achievement"
            | "blocked_goal"
            | "ownership"
            | "goal_proposal"
            | "goal_change"
            | "knowledge"
            | "result"
    ) {
        caller.person()?;
        if row.status == "pending" {
            validate_decider(write, caller, row, operation).await?;
        }
        open_request_spaces(write, row, entry, Some(caller)).await?;
        return Err(kind_refusal(caller, row));
    }
    // The asker of another person's server kind hears only the web rule, not that it isn't theirs.
    let asks_another =
        is_asking_agent(caller, row) && row.waits_on != stored_id(caller.person_id());
    if caller.is_agent()
        && (row.kind == "agent_join" || row.host_kind.is_some() || row.operation.is_some())
        && (asks_another || !approves(row, operation))
    {
        return Err(kept_for_web(write, caller, row).await?);
    }
    Ok(())
}

fn validate_answer_shape(
    caller: &Caller,
    operation: WriteOperation,
    input: &RequestAnswer,
) -> Result<(), PersonRequestError> {
    // An unnamed agent is refused before any lookup, so it learns nothing about the target.
    if caller.is_agent() {
        caller.agent()?;
    }
    if input.version.is_some_and(|version| version < 1) {
        return Err(invalid("version", positive_version()));
    }
    if (input.hold == Some(true) || input.undo == Some(true))
        && caller.channel != Some(ActorChannel::Web)
    {
        return Err(PersonRequestError::BrowserOnly);
    }
    if !caller.is_agent() && input.quote.is_some() {
        return Err(invalid(
            "quote",
            message!(messages, "core-validation-failed-quote-not-relaying"),
        ));
    }
    validate_held_field(input)?;
    if operation != WriteOperation::AnswerRequest {
        return Ok(());
    }
    if input
        .option
        .as_deref()
        .is_some_and(|id| stored_id(id).is_none())
    {
        return Err(invalid(
            "option",
            message!(messages, "core-validation-failed-option-id"),
        ));
    }
    if input.undo == Some(true) {
        if input.hold == Some(true) || input.option.is_some() || input.text.is_some() {
            return Err(invalid(
                "undo",
                message!(messages, "core-validation-failed-undo-alone"),
            ));
        }
    } else if input.option.is_some() == input.text.is_some()
        || (input.hold == Some(true) && input.option.is_none())
    {
        return Err(invalid(
            "option",
            message!(messages, "core-validation-failed-one-answer"),
        ));
    }
    Ok(())
}

fn validate_held_field(input: &RequestAnswer) -> Result<(), PersonRequestError> {
    if input
        .held
        .as_deref()
        .is_some_and(|id| stored_id(id).is_none())
    {
        return Err(invalid(
            "held",
            message!(messages, "core-validation-failed-held-id"),
        ));
    }
    if input.hold == Some(true) && input.held.is_some() {
        return Err(invalid(
            "held",
            message!(messages, "core-validation-failed-hold-and-held"),
        ));
    }
    Ok(())
}

pub(super) async fn validate_decider(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    operation: WriteOperation,
) -> Result<(), PersonRequestError> {
    if row.waits_on != stored_id(caller.person_id()) {
        let names = people_names(
            write.transaction(),
            &caller.tenant_id,
            &row.waits_on
                .map(|id| id.to_string())
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .await?;
        let decider = row.waits_on.and_then(|id| names.get(&id.to_string()));
        if caller.is_agent() {
            let name = decider.map_or("its decider", String::as_str);
            let act = relay_act(operation);
            let target = RelayTarget::Request(row);
            let words = refusal_words(write, caller, target, act).await?;
            let prefix = &words.prefix;
            let detail = match &words.link {
                Some(link) => format!(
                    "{prefix} It waits on {name}, so {name} {} at {link}.",
                    act.does(target)
                ),
                None => format!("{prefix} It waits on {name}."),
            };
            return Err(PersonRequestError::NotDecider(agent_only(detail)));
        }
        let detail = decider.map_or_else(
            || message!(messages, "request-not-decider-waits-unnamed"),
            |name| {
                message!(
                    messages,
                    "request-not-decider-waits",
                    decider = Value::Text(name.clone())
                )
            },
        );
        return Err(PersonRequestError::NotDecider(detail));
    }
    Ok(())
}

fn clean_decision(
    caller: &Caller,
    row: &space_person_request::Model,
    (operation, allow_dismiss): (WriteOperation, bool),
    input: &mut RequestAnswer,
    (cleaner, limits): (&mut TextSanitizer, &TextSettings),
) -> Result<(), PersonRequestError> {
    let answer = operation == WriteOperation::AnswerRequest;
    if (answer && row.kind != "question") || (!answer && row.kind != "approval" && !allow_dismiss) {
        return Err(kind_refusal(caller, row));
    }
    if answer && row.take_option_id.is_some() && input.text.is_some() {
        return Err(invalid(
            "text",
            message!(messages, "core-validation-failed-offer-text"),
        ));
    }
    let key = request_label(row);
    let (location, field, limit) = if answer {
        (format!("{key}'s answer"), "text", limits.note)
    } else {
        (format!("{key}'s decline reason"), "reason", limits.reason)
    };
    clean_optional(cleaner, &mut input.text, &location, field, limit)?;
    if let Some(option) = &input.option
        && !has_option(row, option)
    {
        return Err(invalid(
            "option",
            message!(messages, "core-validation-failed-option-unknown"),
        ));
    }
    Ok(())
}

fn kind_refusal(caller: &Caller, row: &space_person_request::Model) -> PersonRequestError {
    // A proposal that reverses a change can't be declined, only dismissed.
    let no = if row.reverses_decision.is_some() {
        "dismiss"
    } else {
        "decline"
    };
    let command = person_in_cli(caller)
        .then(|| command_words(row, no))
        .flatten();
    invalid("request", command.unwrap_or_else(|| tool_words(row, no)))
}

/// Which commands of a person's CLI decide this request.
fn command_words(row: &space_person_request::Model, no: &str) -> Option<Message> {
    let request = named_request(row, "this-start");
    Some(match row.kind.as_str() {
        "ownership" => message!(messages, "goal-offer-decide-as-goal"),
        "blocked_goal" => message!(
            messages,
            "core-validation-failed-kind-blocked-goal",
            request = request
        ),
        "goal_proposal" | "goal_change" => {
            message!(messages, "core-validation-failed-kind-goal-proposal")
        }
        "achievement" => message!(
            messages,
            "core-validation-failed-kind-achievement",
            request = request
        ),
        "agent_join" => message!(
            messages,
            "core-validation-failed-kind-agent-join",
            request = request
        ),
        "knowledge" => message!(
            messages,
            "core-validation-failed-kind-knowledge",
            request = request,
            no = Value::Text(no.to_owned())
        ),
        "question" => message!(
            messages,
            "core-validation-failed-kind-question",
            request = request
        ),
        "result" => message!(
            messages,
            "core-validation-failed-kind-result",
            request = request
        ),
        _ => return None,
    })
}

/// Which tools of an agent decide this request.
fn tool_words(row: &space_person_request::Model, no: &str) -> Message {
    agent_only(match row.kind.as_str() {
        "ownership" => "Use accept_goal or decline_goal to decide an ownership offer.".to_owned(),
        "blocked_goal" => "Use answer_goal to answer a Blocked goal request.".to_owned(),
        "goal_proposal" | "goal_change" => {
            "Use approve_goal or decline_goal with the proposal version to decide a goal proposal."
                .to_owned()
        }
        "achievement" => {
            "Use confirm_goal or not_yet_goal to decide an Achievement request.".to_owned()
        }
        "agent_join" => {
            "Use approve_request or decline_request to decide an agent's request to join."
                .to_owned()
        }
        "knowledge" => {
            format!("Use approve_knowledge or {no}_knowledge to decide a Knowledge proposal.")
        }
        "question" => "Use answer_request to decide a Question.".to_owned(),
        "result" => {
            "Use accept_task, return_task or decline_task to decide a Result request.".to_owned()
        }
        _ => "Use approve_request or decline_request to decide an Approval.".to_owned(),
    })
}

async fn check_active_pick_before_settle(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    input: &RequestAnswer,
) -> Result<(), PersonRequestError> {
    if caller.is_agent() || row.status != "pending" {
        return Ok(());
    }
    let repo = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build();
    let Some(active) = repo.active(row.id).await? else {
        return Ok(());
    };
    if active.kind != "pick" || Some(active.holder_person_id) != stored_id(caller.person_id()) {
        return Ok(());
    }
    let db_now = write.pick_now().await?;
    let Some(pick) = repo.resolve(vec![active.clone()], db_now).await?.pop() else {
        return Ok(());
    };
    if pick.effective.expired_at().is_some()
        || can_settle_hold_now(write, row, &pick).await?.is_some()
    {
        return Ok(());
    }
    let sent = input.held.as_deref().and_then(stored_id);
    if input.undo == Some(true) && sent.is_none() {
        return Err(invalid(
            "held",
            message!(messages, "core-validation-failed-held-id"),
        ));
    }
    let catalogs = &write.state().settings().catalogs;
    if sent != Some(active.id) {
        return Err(held_changed_pick(row, &active, catalogs));
    }
    Ok(())
}

fn check_held(
    caller: &Caller,
    row: &space_person_request::Model,
    hold: Option<&space_request_hold::Model>,
    input: &RequestAnswer,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<(), PersonRequestError> {
    if caller.is_agent() {
        return Ok(());
    }
    let sent = input.held.as_deref().and_then(stored_id);
    let own = hold.filter(|hold| {
        hold.kind == "pick" && Some(hold.holder_person_id) == stored_id(caller.person_id())
    });
    if input.undo == Some(true) {
        let Some(id) = sent else {
            return Err(invalid(
                "held",
                message!(messages, "core-validation-failed-held-id"),
            ));
        };
        return match own {
            Some(hold) if hold.id == id && hold.state == "taken_back" => Ok(()),
            Some(hold) if hold.id != id && matches!(hold.state.as_str(), "held" | "taken_back") => {
                Err(held_changed_pick(row, hold, catalogs))
            }
            _ => Err(held_changed_none(row)),
        };
    }
    let current = own.filter(|hold| hold.state == "held");
    if sent == current.map(|hold| hold.id) {
        return Ok(());
    }
    Err(match current {
        Some(hold) => held_changed_pick(row, hold, catalogs),
        None => held_changed_none(row),
    })
}

fn held_changed_pick(
    row: &space_person_request::Model,
    hold: &space_request_hold::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> PersonRequestError {
    let option = hold
        .option_id
        .and_then(|id| option_label(row, &id.to_string(), catalogs))
        .unwrap_or_default();
    PersonRequestError::HeldChanged(message!(
        messages,
        "request-held-changed-pick",
        request = named_request(row, "the"),
        option = Value::Text(option)
    ))
}

fn held_changed_none(row: &space_person_request::Model) -> PersonRequestError {
    PersonRequestError::HeldChanged(message!(
        messages,
        "request-held-changed-none",
        request = named_request(row, "the")
    ))
}

async fn check_version(
    write: &Write<'_>,
    row: &space_person_request::Model,
    version: Option<i64>,
) -> Result<(), PersonRequestError> {
    let Some(sent) = version else {
        return Ok(());
    };
    if sent < row.target_version {
        let latest = Value::Count(row.target_version);
        let given = Value::Count(sent);
        let detail = match request_task(write, row).await? {
            Some(task) => message!(
                messages,
                "task-result-changed",
                task = Value::Text(format_key(KeyKind::Task, task.number)),
                latest = latest,
                given = given
            ),
            None => message!(
                messages,
                "request-version-changed-answer",
                request = named_request(row, "the"),
                latest = latest,
                given = given
            ),
        };
        return Err(PersonRequestError::VersionChanged(detail));
    }
    if sent > row.target_version {
        return Err(invalid(
            "version",
            message!(messages, "core-validation-failed-future-version"),
        ));
    }
    Ok(())
}

async fn check_state(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    operation: WriteOperation,
    input: &RequestAnswer,
) -> Result<bool, PersonRequestError> {
    if row.status == "resolved"
        && input.undo != Some(true)
        && input.hold != Some(true)
        && row.decided_by == stored_id(caller.person_id())
        && row.resolution_decision.as_deref() == Some(decision_operation(operation))
        && row.resolution_text == input.text
        && row.resolution_option_id == input.option.as_deref().and_then(stored_id)
    {
        return Ok(true);
    }
    check_closed_request(write, caller, row).await?;
    Ok(false)
}

pub(super) async fn check_closed_request(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    if row.status == "stale" {
        return Err(stale_receipt(write, row).await?);
    }
    if row.status == "withdrawn" {
        return Err(super::person_request_withdraw::withdrawn_error(
            write,
            caller,
            row,
            row.decided_at,
        )
        .await?);
    }
    if row.status == "resolved" {
        let mut read = row.clone();
        withhold_change_words(&mut read, is_party(caller, row));
        if row.decided_by.is_none() {
            let time = decided_time(write, &read).await?;
            let detail = server_approved_words(&read, time, &write.state().settings().catalogs);
            return Err(PersonRequestError::AlreadyDecided(detail));
        }
        let decision = row.resolution_decision.as_deref().unwrap_or_default();
        let channel = row_channel(write, row).await?;
        let detail = decided_receipt(write, &read, (decision, channel)).await?;
        return Err(PersonRequestError::AlreadyDecided(detail));
    }
    Ok(())
}

/// A server's approval has no person or channel to name.
fn server_approved_words(
    row: &space_person_request::Model,
    time: Value,
    catalogs: &lorebay_messages::Catalogs,
) -> Message {
    let request = quoted_name(row, catalogs).map_or_else(
        || {
            Value::Message(message!(
                messages,
                "request-unnamed",
                place = Value::Text("the-start".to_owned())
            ))
        },
        Value::Text,
    );
    message!(
        messages,
        "core-request-approved-without-decider",
        request = request,
        time = time,
        words = outcome_words(row, catalogs)
    )
}

/// The row's decision channel, naming the agent that relayed it.
async fn row_channel(
    write: &Write<'_>,
    row: &space_person_request::Model,
) -> Result<DecisionChannel, PersonRequestError> {
    let Some(decision) = row
        .decision_id
        .filter(|_| row.decided_channel.as_deref() == Some("relay"))
    else {
        return Ok(DecisionChannel::of_request(row));
    };
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .peek(row.id, decision)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing decision relay"))?;
    let agents = agent_names(write.transaction(), &[relay.space_id]).await?;
    Ok(DecisionChannel::relayed(
        &relay,
        &agent_name(&agents, relay.agent_id)?,
    ))
}

fn relay_act(operation: WriteOperation) -> RelayAct {
    match operation {
        WriteOperation::AnswerRequest => RelayAct::Answer,
        WriteOperation::ApproveRequest => RelayAct::ApproveRequest,
        _ => RelayAct::DeclineRequest,
    }
}

pub(super) fn decision_outcome(
    row: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> String {
    own_words(row, catalogs).unwrap_or_else(|| decision_label(row).to_owned())
}

pub(super) fn decision_label(row: &space_person_request::Model) -> &'static str {
    match row.resolution_decision.as_deref() {
        Some("approve_goal" | "approve_request" | "ok_agent") => "Approved",
        Some("accept_goal" | "accept_task") => "Accepted",
        Some("answer_goal") => "Answered",
        Some("confirm_goal") => "Confirmed",
        Some("not_yet_goal") => "Not yet",
        Some("return_task") => "Returned",
        Some("decline_goal") if row.reverses_decision.is_some() => "Dismissed",
        Some("decline_request") if row.kind == "question" => "Dismissed",
        _ => "Declined",
    }
}

/// Words a relayed decision from its relay, which outlives the request's own outcome.
pub(super) fn relay_outcome(
    request: &space_person_request::Model,
    relay: &space_request_relay::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> String {
    match relay.operation.as_str() {
        "accept_goal" | "accept_task" => "Accepted".into(),
        "ack_goal" => message!(messages, "request-relayed-acknowledgment").english(),
        "answer_goal" => "Answered".into(),
        "answer_request"
            if relay.mapped_option_id.is_none()
                && request.kind == "question"
                && relay.channel != "form"
                && relay.quote.is_some() =>
        {
            message!(
                messages,
                "request-relayed-answer-quote",
                quote = Value::Text(relay.quote.clone().unwrap_or_default())
            )
            .english()
        }
        "answer_request" => relay
            .mapped_option_id
            .and_then(|id| option_label(request, &id.to_string(), catalogs))
            .unwrap_or_else(|| "Answered".into()),
        "approve_knowledge" => knowledge_decision_outcome("approved", None).1,
        "approve_request" | "approve_goal" => "Approved".into(),
        "confirm_goal" => "Confirmed".into(),
        "decline_knowledge" => knowledge_decision_outcome("rejected", None).1,
        "not_yet_goal" => "Not yet".into(),
        "offer_goal" => "Offered".into(),
        "return_task" => "Returned".into(),
        "decline_goal" if request.reverses_decision.is_some() => "Dismissed".into(),
        "decline_request" if request.kind == "question" => "Dismissed".into(),
        _ => "Declined".into(),
    }
}

fn has_option(row: &space_person_request::Model, option: &str) -> bool {
    row.options
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|value| value["id"].as_str() == Some(option))
        })
}

pub(super) fn option_label(
    row: &space_person_request::Model,
    option: &str,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<String> {
    decode_request_option(row, option, catalogs).map(|decoded| decoded.text)
}

/// The decider's name, or what stands for one this workspace can't name.
pub(super) async fn decision_name(
    write: &Write<'_>,
    decided_by: Option<Uuid>,
) -> Result<Value, PersonRequestError> {
    let Some(decider) = decided_by.map(|id| id.to_string()) else {
        return Ok(unnamed_person("person"));
    };
    let tenant = write
        .caller()
        .map_or_else(String::new, |caller| caller.tenant_id.clone());
    let mut names = people_names(write.transaction(), &tenant, from_ref(&decider)).await?;
    Ok(names
        .remove(&decider)
        .map_or_else(|| unnamed_person("former"), Value::Text))
}

fn decision_operation(operation: WriteOperation) -> &'static str {
    match operation {
        WriteOperation::AnswerRequest => "answer_request",
        WriteOperation::ApproveRequest => "approve_request",
        _ => "decline_request",
    }
}

async fn act(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut space_person_request::Model,
    (operation, now): (WriteOperation, DateTime<Utc>),
    (input, hold, relay): DecisionInput,
) -> Result<(), PersonRequestError> {
    if input.undo == Some(true) {
        if hold.is_none_or(|hold| {
            hold.holder_person_id != stored_id(caller.person_id()).unwrap_or_default()
                || hold.state != "taken_back"
        }) {
            return Err(invalid(
                "undo",
                message!(messages, "core-validation-failed-no-pick"),
            ));
        }
        write.finish_without_record();
        return Ok(());
    }
    if input.hold == Some(true) {
        return hold_pick(write, caller, row, input.option.as_deref()).await;
    }
    resolve_immediate(write, caller, row, (operation, now), (input, hold, relay)).await
}

fn check_host_preview(
    row: &space_person_request::Model,
    preview: Option<&str>,
) -> Result<(), PersonRequestError> {
    if row.host_kind.is_some()
        && let Some(preview) = preview
        && host_request_preview(row).as_deref() != Some(preview)
    {
        return Err(PersonRequestError::LeavePreviewChanged {
            detail: message!(messages, "core-preview-changed"),
            preview: Vec::new(),
        });
    }
    Ok(())
}

fn apply_resolved_fields(
    row: &mut space_person_request::Model,
    (caller, operation, now, decision): (&Caller, WriteOperation, DateTime<Utc>, Uuid),
    (channel, device, tool): (&str, Option<String>, Option<String>),
    input: &RequestAnswer,
) {
    row.status = "resolved".into();
    row.decided_by = stored_id(caller.person_id());
    row.decided_at = Some(now.fixed_offset());
    row.decided_channel = Some(channel.into());
    row.decided_device = device;
    row.decided_tool = tool;
    row.decision_id = Some(decision);
    row.resolution_decision = Some(decision_operation(operation).into());
    row.resolution_option_id = input.option.as_deref().and_then(stored_id);
    row.resolution_text = input.text.clone();
    row.open_task_id = None;
}

async fn resolve_immediate(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &mut space_person_request::Model,
    (operation, now): (WriteOperation, DateTime<Utc>),
    (input, hold, relay): DecisionInput,
) -> Result<(), PersonRequestError> {
    let change = if operation == WriteOperation::ApproveRequest {
        ask_policy_about_kind(write, caller, row).await?;
        check_host_preview(row, input.preview.as_deref())?;
        control_operations::prepare_change(write, caller, row, input.preview.as_deref()).await?
    } else {
        Prepared::Nothing
    };
    if let Prepared::Withdraw { cause, words } = &change {
        let end = (*cause, words, stored_id(caller.person_id()));
        *row = apply_withdrawal(write, &caller.tenant_id, row.clone(), end, now).await?;
        return Ok(());
    }
    let decider = kind_decider(caller)?;
    host_fresh_sign_in(write, caller, row, &decider, (operation, &input)).await?;
    if let Some(refusal) = host_check(write, row, &decider, (operation, &input)).await? {
        return Err(CallerError::Refused(refusal).into());
    }
    let (decided_channel, decided_device, decided_tool) =
        super::person_request_apply::resolution_channel_and_tool(
            write.transaction(),
            caller,
            row.id,
            (relay.is_some(), input.from_step_up_page),
        )
        .await?;
    let decision = Uuid::now_v7();
    mark_beaten_hold(
        write,
        caller,
        hold,
        (decision, decided_channel, relay.is_some(), now),
    )
    .await?;
    apply_resolved_fields(
        row,
        (caller, operation, now, decision),
        (decided_channel, decided_device, decided_tool),
        &input,
    );
    apply_resolution_change(
        (write, caller, row),
        (change, relay, &decider),
        (operation, &input),
    )
    .await?;
    let by = (caller.tenant_id.as_str(), stored_id(caller.person_id()));
    settle_attached_joins(write, by, row, operation, now).await?;
    queue_answer_arrival(write, row, (now, None));
    Ok(())
}

async fn require_approval_click(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    (operation, input): (WriteOperation, &RequestAnswer),
) -> Result<(), PersonRequestError> {
    if approves(row, operation)
        && row.status == "pending"
        && !can_click_approval(write.state().settings(), caller, row, input)
    {
        return Err(needs_click(write, caller, row).await?);
    }
    Ok(())
}

fn can_click_approval(
    settings: &crate::LibrarySettings,
    caller: &Caller,
    row: &space_person_request::Model,
    input: &RequestAnswer,
) -> bool {
    // A shell agent can use its person's CLI sign-in, so only a browser session proves a click.
    if caller.is_agent() || caller.channel != Some(ActorChannel::Web) {
        return false;
    }
    if !super::request_ask::is_step_up_page_only(settings, row) {
        return true;
    }
    input.from_step_up_page && super::step_ups::step_up_served(settings)
}

async fn apply_resolution_change(
    (write, caller, row): (&mut Write<'_>, &Caller, &mut space_person_request::Model),
    (change, relay, decider): (Prepared, Option<RelayContext>, &KindDecider),
    (operation, input): (WriteOperation, &RequestAnswer),
) -> Result<(), PersonRequestError> {
    if matches!(&change, Prepared::Change(..)) {
        keep_erase_receipt(write, row).await?;
    }
    save_request(write, row).await?;
    if let Some(relay) = relay {
        let mapped = row.resolution_option_id;
        let recorded = (
            None,
            row.decision_id.unwrap_or_else(Uuid::now_v7),
            relay_act(operation),
            None,
            mapped,
        );
        relay
            .record(write, caller, RelayTarget::Request(row), recorded)
            .await?;
    }
    host_effect(write, row, decider, (operation, input)).await?;
    if let Prepared::Change(control, approver) = change {
        control_operations::make_change(write, (control.as_ref(), *approver), row).await?;
        reload_control_row(write, row).await?;
    }
    request_event(write, caller, row, operation, Some("pending")).await
}

// Control changes can store outcome words that the decision response must also carry.
async fn reload_control_row(
    write: &Write<'_>,
    row: &mut space_person_request::Model,
) -> Result<(), PersonRequestError> {
    if !matches!(
        row.operation.as_deref(),
        Some("erase_knowledge" | "leave_space")
    ) {
        return Ok(());
    }
    let repo = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    if let Some(updated) = repo.by_id(&row.id.to_string()).await? {
        *row = updated;
    }
    Ok(())
}

/// Asks the caller policy again, naming the server's kind, so a lost right leaves the request open.
async fn ask_policy_about_kind(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let Some(kind) = row.host_kind.as_deref() else {
        return Ok(());
    };
    // The call's caller was read before any lock, so a role lost since then is read again.
    let current = write
        .state()
        .read_caller(write.transaction(), caller)
        .await
        .map_err(caller_error)?
        .ok_or(PersonRequestError::NotFound)?;
    let id = row.id.to_string();
    let target = CallTarget::Object(TargetKind::Request, &id);
    let space = space_of_target(write.transaction(), &current, target).await?;
    let call = CallContext {
        caller: &current,
        operation: WriteOperation::ApproveRequest.into(),
        target,
        space: space.as_ref(),
        person_add: None,
        new_agent: false,
        host_kind: Some(kind),
    };
    write
        .state()
        .allow_caller_policy(write.transaction(), &call)
        .await??;
    Ok(())
}

async fn mark_beaten_hold(
    write: &mut Write<'_>,
    caller: &Caller,
    hold: Option<space_request_hold::Model>,
    (decision, decided_channel, has_relay, now): (Uuid, &str, bool, DateTime<Utc>),
) -> Result<(), PersonRequestError> {
    let Some(mut hold) = hold.filter(|row| row.state == "held") else {
        return Ok(());
    };
    hold.state = "beaten".into();
    hold.beaten_by = stored_id(caller.person_id());
    hold.beaten_channel = Some(decided_channel.into());
    // Names the relay whose words the beaten pick reads, even once that decision is voided.
    hold.decision_id = has_relay.then_some(decision);
    hold.beaten_at = Some(now.fixed_offset());
    hold.updated_at = now.fixed_offset();
    RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .update(hold.into_active_model().reset_all())
        .await?;
    Ok(())
}

pub(super) async fn settle_attached_joins(
    write: &mut Write<'_>,
    (tenant, decider): (&str, Option<Uuid>),
    row: &space_person_request::Model,
    operation: WriteOperation,
    now: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    if operation == WriteOperation::AnswerRequest {
        return Ok(());
    }
    let approvals = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .live_in_request(row.id)
        .await?;
    settle_org_joins(write, (tenant, decider), row, operation, now).await?;
    if approvals.is_empty() {
        return Ok(());
    }
    let fixed_now = now.fixed_offset();
    let approved = operation == WriteOperation::ApproveRequest;
    let new_state = if approved { "approved" } else { "declined" };
    let approval_repo = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build();
    let mut pending_member_ids = Vec::new();
    for approval in approvals {
        if approval.state == "pending" {
            let member_id = approval.member_id;
            let mut active = approval.clone().into_active_model();
            active.state = Set(new_state.into());
            active.decided_by = Set(decider);
            active.decided_at = Set(Some(fixed_now));
            active.updated_at = Set(fixed_now);
            approval_repo.update(active).await?;
            if !pending_member_ids.contains(&member_id) {
                pending_member_ids.push(member_id);
            }
        }
    }
    if row.space_id.is_none() {
        sync_request_attachments(write, &[row.id]).await?;
    }
    if approved {
        admit_unblocked_members(write, tenant, &pending_member_ids).await?;
    } else {
        let decider = decider.ok_or_else(|| anyhow::anyhow!("A decline needs a decider"))?;
        decline_attached_members(write, tenant, &pending_member_ids, (decider, row.id, now))
            .await?;
    }
    Ok(())
}

pub(super) async fn admit_unblocked_members(
    write: &mut Write<'_>,
    tenant: &str,
    member_ids: &[Uuid],
) -> Result<(), PersonRequestError> {
    if member_ids.is_empty() {
        return Ok(());
    }
    let fixed_now = stored_time(super::time::now_millis()?)?;
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(member_ids)
        .await?;
    for member in members {
        if member.state != "pending" {
            continue;
        }
        let all_approvals = AgentApprovalRepository::builder()
            .connection(write.transaction())
            .build()
            .for_members(&[member.id])
            .await?;
        if all_approvals.iter().any(|row| row.state == "pending") {
            continue;
        }
        super::agent_members::apply_agent_join_outcome(
            write.transaction(),
            &member,
            true,
            fixed_now,
        )
        .await?;
        if let Some(agent) = member.agent_id {
            write.record_kind_metadata(
                WriteOperation::ChangeMember,
                MEMBER_CHANGED,
                tenant,
                (
                    vec![object_refs("agent", agent, Some(member.space_id))],
                    BTreeMap::from([
                        ("before".into(), serde_json::json!({"state": "pending"})),
                        ("after".into(), serde_json::json!({"state": "active"})),
                    ]),
                ),
            );
        }
    }
    Ok(())
}

async fn decline_attached_members(
    write: &mut Write<'_>,
    tenant: &str,
    member_ids: &[Uuid],
    (decider, declined_request_id, now): (Uuid, Uuid, DateTime<Utc>),
) -> Result<(), PersonRequestError> {
    if member_ids.is_empty() {
        return Ok(());
    }
    let fixed_now = now.fixed_offset();
    let mut declined_ids = Vec::new();
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(member_ids)
        .await?;
    for member in members {
        if member.state != "pending" {
            continue;
        }
        super::agent_members::apply_agent_join_outcome(
            write.transaction(),
            &member,
            false,
            fixed_now,
        )
        .await?;
        declined_ids.push(member.id);
        if let Some(agent) = member.agent_id {
            write.record_metadata(
                WriteOperation::DeclineAgent,
                tenant,
                vec![object_refs("agent", agent, Some(member.space_id))],
                BTreeMap::from([
                    ("member_state".into(), serde_json::json!("declined")),
                    ("membership_changed".into(), serde_json::json!(true)),
                    ("server_ok".into(), serde_json::json!(true)),
                ]),
            );
        }
    }
    close_sibling_join_requests(
        write,
        (tenant, Some(decider), Some("agent_declined")),
        declined_request_id,
        &declined_ids,
        now,
    )
    .await
}

pub(super) async fn sibling_join_request_ids(
    transaction: &DatabaseTransaction,
    parent_request_id: Uuid,
    member_ids: &[Uuid],
) -> Result<Vec<Uuid>, PersonRequestError> {
    let all_rows = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .for_members(member_ids)
        .await?;
    Ok(all_rows
        .iter()
        .filter(|row| row.request_id != parent_request_id && row.state == "pending")
        .map(|row| row.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

pub(super) async fn close_sibling_join_requests(
    write: &mut Write<'_>,
    (tenant, actor, cause): (&str, Option<Uuid>, Option<&str>),
    parent_request_id: Uuid,
    member_ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    if member_ids.is_empty() {
        return Ok(());
    }
    let sibling_ids =
        sibling_join_request_ids(write.transaction(), parent_request_id, member_ids).await?;
    if sibling_ids.is_empty() {
        return Ok(());
    }
    let siblings = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&sibling_ids)
        .await?;
    let spaces: BTreeSet<_> = siblings
        .iter()
        .filter(|sibling| sibling.status == "pending" && sibling.kind == "agent_join")
        .filter_map(|sibling| sibling.space_id)
        .collect();
    open_spaces(
        write,
        &spaces.into_iter().collect::<Vec<_>>(),
        SpaceEntry::Other,
    )
    .await?;
    for sibling in siblings {
        close_single_sibling_join(write, sibling, (tenant, actor, cause), now).await?;
    }
    Ok(())
}

async fn close_single_sibling_join(
    write: &mut Write<'_>,
    mut sibling: space_person_request::Model,
    (tenant, actor, cause): (&str, Option<Uuid>, Option<&str>),
    now: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    if sibling.status != "pending" || sibling.kind != "agent_join" {
        return Ok(());
    }
    let fixed_now = now.fixed_offset();
    let rows = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .live_in_request(sibling.id)
        .await?;
    for row in rows {
        if row.state == "pending" {
            let mut active = row.into_active_model();
            active.state = Set("withdrawn".into());
            active.decided_by = Set(actor);
            active.decided_at = Set(Some(fixed_now));
            active.updated_at = Set(fixed_now);
            AgentApprovalRepository::builder()
                .connection(write.transaction())
                .build()
                .update(active)
                .await?;
        }
    }
    let prior_waits_on = sibling.waits_on;
    sibling.status = "withdrawn".into();
    sibling.cause = cause.map(str::to_owned);
    sibling.open_task_id = None;
    sibling.waits_on = None;
    sibling.decided_by = actor;
    sibling.decided_at = Some(fixed_now);
    save_request(write, &sibling).await?;
    sibling.waits_on = prior_waits_on;
    let (refs, mut metadata) = event_parts(&sibling, "pending");
    if let Some(cause) = cause {
        metadata.insert("cause".into(), serde_json::json!(cause));
    }
    metadata.insert("recipients".into(), serde_json::json!([]));
    write.record_kind_metadata(
        WriteOperation::WithdrawRequest,
        REQUEST_WITHDRAWN,
        tenant,
        (refs, metadata),
    );
    Ok(())
}

pub(super) fn decided_channel_and_device(caller: &Caller) -> (&'static str, Option<String>) {
    if let Some(token) = &caller.token {
        return ("cli_token", Some(token.name.clone()));
    }
    // A person's agent decides only by relaying.
    if caller.is_agent() {
        return ("relay", None);
    }
    let decided = channel(caller);
    let device = (decided == "cli")
        .then(|| caller.sign_in_device.clone())
        .flatten();
    (decided, device)
}

pub(crate) fn channel(caller: &Caller) -> &'static str {
    if caller.channel == Some(ActorChannel::Web) {
        "web"
    } else {
        "cli"
    }
}

async fn hold_pick(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    option: Option<&str>,
) -> Result<(), PersonRequestError> {
    let repo = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build();
    if repo.active(row.id).await?.is_some() {
        return Err(invalid(
            "hold",
            message!(messages, "core-validation-failed-pick-held"),
        ));
    }
    let option = option.and_then(stored_id).ok_or_else(|| {
        invalid(
            "option",
            message!(messages, "core-validation-failed-pick-option"),
        )
    })?;
    insert_hold(write, caller, row, HoldKind::Pick { option }).await?;
    write.finish_without_record();
    Ok(())
}

/// Starts the caller's hold on a request that has none, for as long as it can be undone.
pub(super) async fn insert_hold(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    held: HoldKind,
) -> Result<(), PersonRequestError> {
    let now = stored_time(write.now_millis()?)?;
    let (db_now, app_now) = write.pick_clock().await?;
    // The hold's space is whose pauses freeze it: none for a pick that may lift the pause.
    let lifts = matches!(held, HoldKind::Pick { .. })
        && HeldRequest::of_row(write.state().settings(), row).is_some();
    let (kind, option_id, decision_id) = match held {
        HoldKind::NotMe { decision } => ("not_me", None, Some(decision)),
        HoldKind::Pick { option } => ("pick", Some(option), None),
    };
    let hold = space_request_hold::Model {
        id: Uuid::now_v7(),
        tenant_id: require_stored_id(&caller.tenant_id)?,
        space_id: row.space_id.filter(|_| !lifts),
        request_id: row.id,
        kind: kind.into(),
        holder_person_id: require_stored_id(caller.person_id())?,
        option_id,
        decision_id,
        channel: "web".into(),
        deadline_at: (db_now + write.request_settings().undo).fixed_offset(),
        state: "held".into(),
        beaten_by: None,
        beaten_channel: None,
        beaten_at: None,
        created_at: db_now.fixed_offset(),
        app_created_at: stored_time(app_now)?,
        resume_lease_ms: i64::try_from(write.task_settings().claim_lease.as_millis())
            .map_err(anyhow::Error::from)?,
        updated_at: now,
    };
    RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(hold.into_active_model())
        .await?;
    Ok(())
}

pub(super) async fn can_settle_hold_now(
    write: &Write<'_>,
    row: &space_person_request::Model,
    pick: &ResolvedPick,
) -> Result<Option<DateTime<Utc>>, PersonRequestError> {
    can_settle_hold_read(write.state(), write.transaction(), row, pick).await
}

async fn can_settle_hold_read(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    row: &space_person_request::Model,
    pick: &ResolvedPick,
) -> Result<Option<DateTime<Utc>>, PersonRequestError> {
    let Some(deadline) = pick.effective.expired_at() else {
        return Ok(None);
    };
    if pick.hold.kind == "pick" && is_erased_question(row) {
        return Ok(None);
    }
    let kind = match host_kind(state, row) {
        Ok(Some(kind)) if !pick.scope_held => kind,
        Ok(None) => return Ok(Some(deadline)),
        _ => return Ok(None),
    };
    let (decider, input) = held_decision(&pick.hold);
    let target = host_target(row, &state.settings().catalogs)?;
    let ask = host_ask(
        row,
        &decider,
        (WriteOperation::AnswerRequest, &input),
        target.as_ref(),
    );
    Ok(kind
        .check(transaction, &ask)
        .await?
        .is_none()
        .then_some(deadline))
}

pub(crate) async fn effectively_pending_ids(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    rows: &[space_person_request::Model],
    now: DateTime<Utc>,
) -> Result<BTreeSet<Uuid>, PersonRequestError> {
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let repo = RequestHoldRepository::builder()
        .connection(transaction)
        .build();
    let holds = repo.active_for_requests(&ids).await?;
    let picks: BTreeMap<_, _> = repo
        .resolve(holds.into_values().collect(), now)
        .await?
        .into_iter()
        .map(|pick| (pick.hold.request_id, pick))
        .collect();
    let mut pending = BTreeSet::new();
    for row in rows {
        let due = match picks.get(&row.id) {
            Some(pick) => can_settle_hold_read(state, transaction, row, pick)
                .await?
                .map(|_| pick.hold.kind.as_str()),
            None => None,
        };
        // A due pick has answered its request; a due Not me reopens one (or closes an offer).
        let open = match due {
            Some(kind) => kind == "not_me" && row.take_option_id.is_none(),
            None => row.status == "pending",
        };
        if open {
            pending.insert(row.id);
        }
    }
    Ok(pending)
}

fn held_decision(hold: &space_request_hold::Model) -> (KindDecider, RequestAnswer) {
    let decider = KindDecider {
        tenant_id: hold.tenant_id,
        person_id: hold.holder_person_id,
        channel: ActorChannel::Web,
    };
    let input = RequestAnswer {
        option: hold.option_id.map(|id| id.to_string()),
        ..RequestAnswer::default()
    };
    (decider, input)
}

async fn settle_hold(
    write: &mut Write<'_>,
    row: &mut space_person_request::Model,
    hold: &space_request_hold::Model,
    deadline: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    let (decider, input) = held_decision(hold);
    let decision = (WriteOperation::AnswerRequest, &input);
    row.status = "resolved".into();
    row.decided_by = Some(hold.holder_person_id);
    row.decided_at = Some(deadline.fixed_offset());
    row.decided_channel = Some("web".into());
    row.decision_id = Some(Uuid::now_v7());
    row.resolution_decision = Some("answer_request".into());
    row.resolution_option_id = hold.option_id;
    row.open_task_id = None;
    save_request(write, row).await?;
    host_effect(write, row, &decider, decision).await?;
    let (refs, mut metadata) = event_parts(row, "pending");
    metadata.insert(
        "recipients".into(),
        serde_json::json!(
            row.requester_agent_id
                .is_none()
                .then_some(row.requested_by)
                .filter(|id| *id != hold.holder_person_id)
                .into_iter()
                .collect::<Vec<_>>()
        ),
    );
    write.record_settled_hold(
        (WriteOperation::AnswerRequest, &hold.tenant_id.to_string()),
        hold.holder_person_id,
        deadline,
        (refs, metadata),
    );
    queue_answer_arrival(write, row, (now, None));
    Ok(())
}

pub(super) fn queue_answer_arrival(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    (now, version): (DateTime<Utc>, Option<i64>),
) {
    if let Some(agent_id) = row.requester_agent_id {
        // Offer answers reach the asking agent directly instead of parking on the Planned task.
        let task_id = row
            .take_option_id
            .is_none()
            .then_some(row.from_task_id)
            .flatten();
        let arrival = super::request_arrivals::NewArrival::answer(
            (row.space_id, agent_id),
            (row.id, task_id),
            row.decision_id,
            row.decided_by,
            (now.fixed_offset(), version),
        );
        write.queue_arrival(row.tenant_id, arrival);
    }
}

pub(super) fn request_label(row: &space_person_request::Model) -> String {
    row.number.map_or_else(
        || "the request".to_owned(),
        |number| format_key(KeyKind::Request, number),
    )
}

/// The request's key, or what stands for one that has none, at its `place` in a sentence.
pub(super) fn named_request(row: &space_person_request::Model, place: &str) -> Value {
    row.number.map_or_else(
        || {
            let place = Value::Text(place.to_owned());
            Value::Message(message!(messages, "request-unnamed", place = place))
        },
        |number| Value::Text(format_key(KeyKind::Request, number)),
    )
}

/// What stands in a sentence for a person with no name here.
pub(super) fn unnamed_person(who: &str) -> Value {
    let who = Value::Text(who.to_owned());
    Value::Message(message!(messages, "request-unnamed-person", who = who))
}

pub(super) async fn save_request(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.clone().into_active_model().reset_all())
        .await?;
    Ok(())
}

pub(super) fn event_parts(
    row: &space_person_request::Model,
    before: &str,
) -> (Vec<Refs>, BTreeMap<String, serde_json::Value>) {
    let mut refs = object_refs("request", row.id, row.space_id);
    if let Some(record) = refs.record.as_mut() {
        record.key = row
            .number
            .map(|number| format_key(KeyKind::Request, number));
    }
    let metadata = serde_json::json!({"kind": super::person_request_list::request_wire_kind(row), "blocking": row.blocking, "task_id": row.from_task_id, "decision": row.decision_id, "waits_on_before": if before.is_empty() { None } else { row.waits_on }, REQUEST_WAITS_ON_AFTER: if row.status == "pending" { row.waits_on } else { None }, REQUEST_ASKER: if row.requester_agent_id.is_none() { Some(row.requested_by) } else { None }, REQUEST_ASKER_AGENT: row.requester_agent_id, "asker_sponsor": row.requester_agent_id.map(|_| row.requested_by), "before": before, "after": row.status});
    (
        vec![refs],
        metadata
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .chain(
                        row.goal_id
                            .map(|id| ("goal_id".into(), serde_json::json!(id))),
                    )
                    .collect()
            })
            .unwrap_or_default(),
    )
}

async fn stale_receipt(
    write: &Write<'_>,
    row: &space_person_request::Model,
) -> Result<PersonRequestError, PersonRequestError> {
    let request = named_request(row, "the");
    if let Some(reason) = crate::StoredReason::request(row) {
        return Ok(PersonRequestError::AlreadyStale(message!(
            messages,
            "core-request-already-stale-reason",
            request = request,
            reason = Value::Message(reason.message(&write.state().settings().catalogs))
        )));
    }
    let task = request_task(write, row).await?;
    Ok(PersonRequestError::AlreadyStale(match task {
        Some(task) => message!(
            messages,
            "request-already-stale-result",
            request = request,
            task = Value::Text(format_key(KeyKind::Task, task.number)),
            latest = Value::Count(task.result_revision)
        ),
        None => message!(messages, "request-already-stale-gone", request = request),
    }))
}

async fn request_task(
    write: &Write<'_>,
    row: &space_person_request::Model,
) -> Result<Option<space_task::Model>, PersonRequestError> {
    Ok(if let Some(id) = row.from_task_id {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .by_id(&id.to_string())
            .await?
    } else {
        None
    })
}

fn kind_operation(operation: WriteOperation) -> KindOperation {
    match operation {
        WriteOperation::AnswerRequest => KindOperation::Answer,
        WriteOperation::ApproveRequest => KindOperation::Approve,
        _ => KindOperation::Decline,
    }
}

fn host_kind(
    state: &LibraryState,
    row: &space_person_request::Model,
) -> Result<Option<Arc<dyn HostRequestKind>>, PersonRequestError> {
    row.host_kind
        .as_deref()
        .map(|name| {
            state
                .settings()
                .request_kinds
                .get(name)
                .cloned()
                .ok_or_else(|| {
                    invalid(
                        "kind",
                        message!(messages, "core-validation-failed-kind-unserved"),
                    )
                })
        })
        .transpose()
}

fn validate_host_parts(
    write: &Write<'_>,
    row: &space_person_request::Model,
    operation: WriteOperation,
    input: &RequestAnswer,
) -> Result<(), PersonRequestError> {
    if input.undo == Some(true) {
        return Ok(());
    }
    let Some(kind) = host_kind(write.state(), row)? else {
        return Ok(());
    };
    let decision = kind
        .decisions()
        .into_iter()
        .find(|decision| decision.operation == kind_operation(operation))
        .ok_or_else(|| {
            invalid(
                "request",
                message!(messages, "core-validation-failed-kind-decision"),
            )
        })?;
    for group in decision.required_parts {
        let parts = group.parts();
        if !parts.iter().any(|part| match part.as_str() {
            "option" => input.option.is_some(),
            "text" | "reason" => input.text.is_some(),
            "version" => input.version.is_some(),
            _ => false,
        }) {
            let field = match parts.first().map(String::as_str) {
                Some("option") => "option",
                Some("text") => "text",
                Some("reason") => "reason",
                Some("version") => "version",
                _ => "request",
            };
            return Err(invalid(field, required_part(parts)));
        }
    }
    Ok(())
}

fn required_part(parts: &[String]) -> Message {
    let mut words = parts.iter().rev().cloned().map(Value::Text);
    let last = words.next().unwrap_or_else(|| Value::Text(String::new()));
    let part = words.fold(last, |second, first| {
        Value::Message(message!(
            messages,
            "core-validation-failed-either-part",
            first = first,
            second = second
        ))
    });
    message!(
        messages,
        "core-validation-failed-required-part",
        part = part
    )
}

fn kind_decider(caller: &Caller) -> Result<KindDecider, PersonRequestError> {
    Ok(KindDecider {
        tenant_id: require_stored_id(&caller.tenant_id)?,
        person_id: require_stored_id(caller.person_id())?,
        channel: caller.channel.unwrap_or(ActorChannel::Cli),
    })
}

fn host_ask<'a>(
    row: &space_person_request::Model,
    decider: &'a KindDecider,
    (operation, input): (WriteOperation, &'a RequestAnswer),
    target: Option<&'a HostTarget>,
) -> KindDecisionAsk<'a> {
    KindDecisionAsk {
        request_id: row.id,
        operation: kind_operation(operation),
        decider,
        target,
        option: input.option.as_deref(),
        text: input.text.as_deref(),
        asking_agent: row.requester_agent_id,
    }
}

async fn host_fresh_sign_in(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    decider: &KindDecider,
    decision: (WriteOperation, &RequestAnswer),
) -> Result<(), PersonRequestError> {
    if decision.0 != WriteOperation::ApproveRequest {
        return Ok(());
    }
    let Some(kind) = host_kind(write.state(), row)? else {
        return Ok(());
    };
    let target = host_target(row, &write.state().settings().catalogs)?;
    let Some(fresh) = kind
        .approval_fresh_sign_in(
            write.transaction(),
            &host_ask(row, decider, decision, target.as_ref()),
        )
        .await?
    else {
        return Ok(());
    };
    let Some(keyed) = write.keyed_write() else {
        return Err(invalid(
            "Idempotency-Key",
            message!(messages, "core-export-idempotency-key-required"),
        ));
    };
    write
        .state()
        .require_fresh_sign_in(
            write.transaction(),
            caller,
            FreshAsk {
                need: FreshNeed::Write(keyed),
                action: FreshAction {
                    operation: "approve_request",
                    step: fresh.step,
                    target: &fresh.target,
                },
            },
        )
        .await
        .map_err(caller_error)?;
    Ok(())
}

async fn host_check(
    write: &Write<'_>,
    row: &space_person_request::Model,
    decider: &KindDecider,
    decision: (WriteOperation, &RequestAnswer),
) -> Result<Option<Refusal>, PersonRequestError> {
    let Some(kind) = host_kind(write.state(), row)? else {
        return Ok(None);
    };
    let target = host_target(row, &write.state().settings().catalogs)?;
    Ok(kind
        .check(
            write.transaction(),
            &host_ask(row, decider, decision, target.as_ref()),
        )
        .await?)
}

async fn host_effect(
    write: &mut Write<'_>,
    row: &space_person_request::Model,
    decider: &KindDecider,
    decision: (WriteOperation, &RequestAnswer),
) -> Result<(), PersonRequestError> {
    let Some(kind) = host_kind(write.state(), row)? else {
        return Ok(());
    };
    let target = host_target(row, &write.state().settings().catalogs)?;
    let ask = host_ask(row, decider, decision, target.as_ref());
    let before = write.record_count();
    let adds_people = kind.changes_people() && decision.0 == WriteOperation::ApproveRequest;
    // A decision in a space holds the tenant too weakly for a change to people.
    if adds_people && row.space_id.is_some() {
        return Err(invalid(
            "kind",
            message!(messages, "core-validation-failed-people-kind-space"),
        ));
    }
    write.setup_link_tenant = adds_people.then(|| decider.tenant_id.to_string());
    let effect = kind.effect(write, &ask).await;
    write.setup_link_tenant = None;
    effect?;
    write.add_record_metadata(before, &approval_metadata(row));
    Ok(())
}

/// Names the request and its asking agent on the events of what an approval changes.
pub(super) fn approval_metadata(
    row: &space_person_request::Model,
) -> BTreeMap<String, serde_json::Value> {
    let mut approval = BTreeMap::from([("request".into(), serde_json::json!(row.id))]);
    if let Some(agent) = row.requester_agent_id {
        approval.insert("asked_by".into(), serde_json::json!(agent));
    }
    approval
}

pub(super) fn host_target(
    row: &space_person_request::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Result<Option<HostTarget>, PersonRequestError> {
    Ok(row
        .host_target
        .as_ref()
        .and_then(|value| decode_host_target(value, catalogs)))
}

async fn settle_org_joins(
    write: &mut Write<'_>,
    (tenant, decider): (&str, Option<Uuid>),
    request: &space_person_request::Model,
    operation: WriteOperation,
    now: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    let rows = crate::repository::AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_for_requests(&[request.id])
        .await?;
    let approved = operation == WriteOperation::ApproveRequest;
    let mut changes = agent_org_join::ActiveModel {
        state: Set(if approved { "admitted" } else { "declined" }.into()),
        updated_at: Set(now.fixed_offset()),
        ..Default::default()
    };
    if approved {
        changes.reason_code = Set(None);
        changes.reason_values = Set(None);
    }
    crate::repository::AgentOrgJoinRepository::builder()
        .connection(write.transaction())
        .build()
        .update_pending(&[request.id], changes)
        .await?;
    for row in rows {
        let agent = row.agent_id;
        if approved {
            write.record_kind_metadata(
                WriteOperation::ApproveRequest,
                crate::AGENT_JOINED,
                tenant,
                (
                    vec![object_refs("agent", agent, None)],
                    BTreeMap::from([("state".into(), serde_json::json!("admitted"))]),
                ),
            );
        } else {
            let decider =
                decider.ok_or_else(|| anyhow::anyhow!("An org join decline needs a decider"))?;
            let recipients: Vec<_> = (request.requested_by != decider)
                .then_some(request.requested_by)
                .into_iter()
                .collect();
            write.record_metadata(
                WriteOperation::DeclineAgent,
                tenant,
                vec![object_refs("agent", agent, None)],
                BTreeMap::from([
                    ("member_state".into(), serde_json::json!("declined")),
                    ("server_ok".into(), serde_json::json!(true)),
                    ("recipients".into(), serde_json::json!(recipients)),
                ]),
            );
        }
    }
    Ok(())
}

pub(super) async fn lock_request_goals_and_task(
    write: &Write<'_>,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let tx = write.transaction();
    let tasks = TaskRepository::builder().connection(tx).build();
    let observed = match row.from_task_id {
        Some(id) => tasks.by_id(&id.to_string()).await?,
        None => None,
    };
    let ids = unique_uuids(
        &row.goal_id
            .into_iter()
            .chain(observed.as_ref().and_then(|t| t.goal_id))
            .collect::<Vec<_>>(),
    );
    GoalRepository::builder()
        .connection(tx)
        .build()
        .lock_by_ids(&ids)
        .await?;
    if row.kind == "ownership"
        && let Some(goal) = row.goal_id
    {
        super::goals::lock_gate_approval_tasks(tx, goal).await?;
    }
    if let Some(observed) = observed {
        let task = tasks
            .lock_by_id(&observed.id.to_string())
            .await?
            .ok_or(PersonRequestError::NotFound)?;
        if task.goal_id != observed.goal_id {
            write.mark_stale_plan();
            return Err(PersonRequestError::StalePlan);
        }
    }
    Ok(())
}
