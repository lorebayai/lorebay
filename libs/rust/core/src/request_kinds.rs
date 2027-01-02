use std::fmt;
use std::future::ready;
use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_messages::Message;
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{
    ActorChannel, Caller, DecisionRequiredParts, HostApprovalValue, Refusal, RequestText, Write,
};

pub const CORE_REQUEST_KINDS: &[&str] = &[
    "question",
    "approval",
    "agent_join",
    "knowledge",
    "proposal",
    "result",
    "goal_proposal",
    "goal_change",
    "achievement",
    "blocked_goal",
    "ownership",
];

/// Callbacks run inside Core's decision transaction and may touch only the host's rows.
pub trait HostRequestKind: Send + Sync {
    fn name(&self) -> &'static str;
    fn form(&self) -> RequestForm;
    fn decisions(&self) -> Vec<KindDecision>;
    fn blocking(&self) -> bool {
        false
    }
    /// Takes the tenant for a person change before the request row; only for an Approval asked outside a space.
    fn changes_people(&self) -> bool {
        false
    }
    /// A request of this kind may be asked and decided in a held space, to lift the hold.
    fn lifts_hold(&self) -> bool {
        false
    }
    /// A kind that changes people locks its rows here on a person's Approve: after the tenant, before the request.
    fn lock<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        ready(Ok(())).boxed()
    }
    /// What an open Approval shows only its parties on a read of it alone; takes no locks.
    /// Everyone who can read the request reads its stored words, so only what they all need goes there.
    fn details<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _read: &'a KindReadAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<KindDetails>>> {
        ready(Ok(None)).boxed()
    }
    /// Fresh sign-in required for an approval; takes no locks, runs only on Approve, and makes `Idempotency-Key` required (422 `validation.failed`) at every `sign_in.fresh_for` when `Some`.
    /// A `step` no registered catalog words fails the approval with an internal error when a challenge is issued (such as a stale sign-in with `sign_in.fresh_for` at `0s`).
    fn approval_fresh_sign_in<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<KindFreshSignIn>>> {
        ready(Ok(None)).boxed()
    }
    /// A refusal leaves the request open without recording a decision or running its effect.
    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>>;
    /// Must change nothing when nothing is left to change.
    fn effect<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>>;
    /// `None` names nobody: Core withdraws a request waiting to be routed again, and an opening fails.
    fn route<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Option<Uuid>>>;
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RouteAsk {
    pub tenant_id: Uuid,
    pub agent: Option<Uuid>,
    pub sponsor: Uuid,
    /// None for an organization join.
    pub space: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KindOperation {
    Answer,
    Approve,
    Decline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestForm {
    Approval,
    Question,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KindDecider {
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    pub channel: ActorChannel,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KindDecision {
    pub operation: KindOperation,
    /// Answers give its English.
    pub label: Message,
    pub required_parts: Vec<DecisionRequiredParts>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KindDecisionAsk<'a> {
    pub request_id: Uuid,
    pub operation: KindOperation,
    pub decider: &'a KindDecider,
    pub target: Option<&'a HostTarget>,
    pub option: Option<&'a str>,
    pub text: Option<&'a str>,
    pub asking_agent: Option<Uuid>,
}

/// One of an open request's parties reading it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KindReadAsk<'a> {
    pub request_id: Uuid,
    /// The decider, the sender or the asking agent; no one else is asked about.
    pub reader: &'a Caller,
    pub target: Option<&'a HostTarget>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KindDetails {
    /// Rows this reader gets after the request's own.
    #[builder(default = Vec::new())]
    pub values: Vec<HostApprovalValue>,
    /// Says nothing is left to change; only the decider gets it.
    #[builder(default = None)]
    pub already_holds: Option<RequestText>,
}

/// Fresh sign-in step and target shown to confirm a Host request approval.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KindFreshSignIn {
    /// Message ID of the step's question in the Host's catalog, paired with `<step>-action` and
    /// `<step>-confirmed` using `$device` and optional `$target`.
    pub step: &'static str,
    pub target: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostTarget {
    pub kind: String,
    pub id: String,
    pub title: String,
}

#[derive(Clone, Default)]
pub struct RequestKinds(Arc<[Arc<dyn HostRequestKind>]>);

impl RequestForm {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Question => "question",
        }
    }
}

impl KindOperation {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Answer => "answer_request",
            Self::Approve => "approve_request",
            Self::Decline => "decline_request",
        }
    }
}

impl From<Vec<Arc<dyn HostRequestKind>>> for RequestKinds {
    fn from(kinds: Vec<Arc<dyn HostRequestKind>>) -> Self {
        Self(kinds.into())
    }
}

impl fmt::Debug for RequestKinds {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(|kind| kind.name()))
            .finish()
    }
}

impl RequestKinds {
    pub(crate) fn get(&self, name: &str) -> Option<&Arc<dyn HostRequestKind>> {
        self.0.iter().find(|kind| kind.name() == name)
    }
}
