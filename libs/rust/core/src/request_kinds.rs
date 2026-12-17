use std::fmt;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::{ActorChannel, DecisionRequiredParts, Refusal, Write};

pub const CORE_REQUEST_KINDS: &[&str] = &[
    "question",
    "approval",
    "agent_join",
    "knowledge",
    "proposal",
    "result",
];

/// Callbacks run inside Core's decision transaction and may touch only the host's rows.
pub trait HostRequestKind: Send + Sync {
    fn name(&self) -> &'static str;
    fn form(&self) -> RequestForm;
    fn decisions(&self) -> Vec<KindDecision>;
    fn blocking(&self) -> bool {
        false
    }
    /// A refusal leaves the request open without recording a decision or running its effect.
    fn check<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>>;
    fn effect<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>>;
    fn route<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Uuid>>;
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RouteAsk {
    pub tenant_id: Uuid,
    pub agent: Uuid,
    pub sponsor: Uuid,
    pub space: Uuid,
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
    pub label: String,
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
