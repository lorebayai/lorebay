use std::collections::BTreeMap;

use lorebay_core::{
    ApprovePersonalContextProposalResult, DeclinePersonalContextProposalResult,
    DeletePersonalContextResult, GetPersonalContextResult, PersonalContextApprover,
    PersonalContextProposal, PersonalContextVendor, PersonalContextWriter,
    ProposePersonalContextResult, RemovedTextItem, RemovedTextKind, SetPersonalContextResult,
};
use lorebay_http::{ApiTime, WriteOutcome};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::knowledge::present_string;
use crate::person_requests::{present_bool, present_i64};

#[derive(Deserialize, ToSchema)]
pub(crate) struct SetRequest {
    pub(super) revision: Option<String>,
    pub(super) text: Option<String>,
    pub(super) proposal_id: Option<String>,
    #[serde(flatten)]
    #[schema(ignore)]
    pub(super) other: BTreeMap<String, Value>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct DeleteRequest {
    pub(super) revision: Option<String>,
    #[serde(default)]
    pub(super) confirm: bool,
    #[serde(flatten)]
    #[schema(ignore)]
    pub(super) other: BTreeMap<String, Value>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct ProposeRequest {
    pub(super) revision: Option<String>,
    pub(super) text: Option<String>,
    #[serde(flatten)]
    #[schema(ignore)]
    pub(super) other: BTreeMap<String, Value>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct DecideRequest {
    pub(super) revision: Option<String>,
    #[serde(flatten)]
    #[schema(ignore)]
    pub(super) other: BTreeMap<String, Value>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct ProposeKnowledgeRequest {
    #[serde(default)]
    pub(super) revision: Option<String>,
    #[serde(default, deserialize_with = "present_i64")]
    #[schema(nullable = false)]
    pub(super) first_line: Option<i64>,
    #[serde(default, deserialize_with = "present_i64")]
    #[schema(nullable = false)]
    pub(super) last_line: Option<i64>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    pub(super) path: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    pub(super) summary: Option<String>,
    #[serde(default, deserialize_with = "present_bool")]
    #[schema(nullable = false)]
    pub(super) confirm: Option<bool>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct VendorResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    code: Option<String>,
    name: String,
}

impl From<PersonalContextVendor> for VendorResponse {
    fn from(vendor: PersonalContextVendor) -> Self {
        Self {
            code: vendor.code,
            name: vendor.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum WriterResponse {
    Agent {
        id: String,
        name: String,
        sponsor_id: String,
        vendor: VendorResponse,
    },
    Person {
        id: String,
        name: String,
    },
}

impl From<PersonalContextWriter> for WriterResponse {
    fn from(writer: PersonalContextWriter) -> Self {
        match writer {
            PersonalContextWriter::Person { id, name } => Self::Person { id, name },
            PersonalContextWriter::Agent {
                id,
                name,
                sponsor_id,
                vendor,
            } => Self::Agent {
                id,
                name,
                sponsor_id,
                vendor: vendor.into(),
            },
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ApproverResponse {
    id: String,
    name: String,
}

impl From<PersonalContextApprover> for ApproverResponse {
    fn from(approver: PersonalContextApprover) -> Self {
        Self {
            id: approver.id,
            name: approver.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct RemovedResponse {
    field: String,
    kind: String,
    count: u64,
    line: u64,
}

impl From<RemovedTextItem> for RemovedResponse {
    fn from(item: RemovedTextItem) -> Self {
        Self {
            field: item.field.to_owned(),
            kind: match item.kind {
                RemovedTextKind::Hidden => "hidden",
                RemovedTextKind::Secret => "secret",
            }
            .to_owned(),
            count: item.count as u64,
            line: item.line as u64,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ProposalResponse {
    id: String,
    revision: String,
    text: String,
    writer: WriterResponse,
    created_at: ApiTime,
}

impl From<PersonalContextProposal> for ProposalResponse {
    fn from(proposal: PersonalContextProposal) -> Self {
        Self {
            id: proposal.id,
            revision: proposal.revision,
            text: proposal.text,
            writer: proposal.writer.into(),
            created_at: proposal.created_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PersonalContextResponse {
    revision: String,
    text: Option<String>,
    writer: Option<WriterResponse>,
    approved_by: Option<ApproverResponse>,
    updated_at: Option<ApiTime>,
    disclosure: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    proposals: Option<Vec<ProposalResponse>>,
}

impl From<GetPersonalContextResult> for PersonalContextResponse {
    fn from(result: GetPersonalContextResult) -> Self {
        Self {
            revision: result.revision,
            text: result.text,
            writer: result.writer.map(Into::into),
            approved_by: result.approved_by.map(Into::into),
            updated_at: result.updated_at,
            disclosure: result.disclosure.to_owned(),
            proposals: result
                .proposals
                .map(|items| items.into_iter().map(Into::into).collect()),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SetPersonalContextResponse {
    outcome: WriteOutcome,
    revision: String,
    changed: bool,
    writer: WriterResponse,
    approved_by: Option<ApproverResponse>,
    updated_at: ApiTime,
    removed: Vec<RemovedResponse>,
}

impl From<SetPersonalContextResult> for SetPersonalContextResponse {
    fn from(result: SetPersonalContextResult) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            revision: result.revision,
            changed: result.changed,
            writer: result.writer.into(),
            approved_by: result.approved_by.map(Into::into),
            updated_at: result.updated_at,
            removed: result.removed.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DeletePersonalContextResponse {
    outcome: WriteOutcome,
    revision: String,
}

impl From<DeletePersonalContextResult> for DeletePersonalContextResponse {
    fn from(result: DeletePersonalContextResult) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            revision: result.revision,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ProposePersonalContextResponse {
    outcome: WriteOutcome,
    revision: String,
    proposal: ProposalResponse,
    current_text: Option<String>,
    disclosure: String,
    removed: Vec<RemovedResponse>,
}

impl From<ProposePersonalContextResult> for ProposePersonalContextResponse {
    fn from(result: ProposePersonalContextResult) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            revision: result.revision,
            proposal: result.proposal.into(),
            current_text: result.current_text,
            disclosure: result.disclosure.to_owned(),
            removed: result.removed.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ApprovePersonalContextResponse {
    outcome: WriteOutcome,
    revision: String,
    writer: WriterResponse,
    approved_by: ApproverResponse,
    updated_at: ApiTime,
}

impl From<ApprovePersonalContextProposalResult> for ApprovePersonalContextResponse {
    fn from(result: ApprovePersonalContextProposalResult) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            revision: result.revision,
            writer: result.writer.into(),
            approved_by: result.approved_by.into(),
            updated_at: result.updated_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DeclinePersonalContextResponse {
    outcome: WriteOutcome,
    revision: String,
}

impl From<DeclinePersonalContextProposalResult> for DeclinePersonalContextResponse {
    fn from(result: DeclinePersonalContextProposalResult) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            revision: result.revision,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PrivateRepeatResponse {
    pub(super) outcome: WriteOutcome,
    pub(super) replayed: bool,
}
