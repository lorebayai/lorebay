use axum::Json;
use axum::extract::State;
use lorebay_core::{
    KnowledgeProposalActor, KnowledgeProposalBefore, KnowledgeProposalBody,
    KnowledgeProposalChange, KnowledgeProposalDifference, KnowledgeProposalEntryAfter,
    KnowledgeProposalEntryFile, KnowledgeProposalEntryRef, KnowledgeProposalFilters,
    KnowledgeProposalGroup, KnowledgeProposalGroupKind, KnowledgeProposalLink,
    KnowledgeProposalProposer, KnowledgeProposalReview, KnowledgeProposalSection,
    KnowledgeProposalTooLarge, KnowledgeProposalVendor, KnowledgeProposalWaitBucket,
    KnowledgeProposalWaits, KnowledgeProposalsPage, RequestDecision, VendorStrength,
    list_knowledge_proposals,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::page_options;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalsQuery {
    by: Option<String>,
    batch: Option<String>,
    folder: Option<String>,
    /// Include the signed-in holder's unapproved Rule edit for step-up review.
    include_held_edits: Option<bool>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiKnowledgeProposalGroupKind {
    Batch,
    Folder,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiKnowledgeProposalSection {
    AlsoDecide,
    OwnParty,
    WaitingOnYou,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiVendorStrength {
    Declared,
    SelfDescribed,
    Verified,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalWaitBucketResponse {
    label: String,
    count: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct KnowledgeProposalWaitsResponse {
    total: u64,
    #[schema(required = true)]
    oldest_at: Option<ApiTime>,
    buckets: Vec<KnowledgeProposalWaitBucketResponse>,
    #[schema(required = true)]
    line: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalLinkResponse {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalEntryRefResponse {
    id: String,
    key: String,
    path: String,
    #[schema(required = true)]
    short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalActorResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalVendorResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    code: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    strength: Option<ApiVendorStrength>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum KnowledgeProposalProposerResponse {
    Agent {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        vendor: Option<KnowledgeProposalVendorResponse>,
        #[serde(rename = "for")]
        for_person: KnowledgeProposalActorResponse,
        at: ApiTime,
    },
    Lorebay {
        #[serde(rename = "for")]
        for_person: KnowledgeProposalActorResponse,
        at: ApiTime,
    },
    Person {
        id: String,
        name: String,
        #[serde(rename = "for")]
        for_person: KnowledgeProposalActorResponse,
        at: ApiTime,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalTooLargeResponse {
    size: usize,
    budget: usize,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum KnowledgeProposalBodyResponse {
    Text(String),
    TooLarge {
        too_large: KnowledgeProposalTooLargeResponse,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum KnowledgeProposalDifferenceResponse {
    Lines(Vec<String>),
    TooLarge {
        too_large: KnowledgeProposalTooLargeResponse,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalEntryFileResponse {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalEntryAfterResponse {
    path: String,
    name: String,
    summary: String,
    body: KnowledgeProposalBodyResponse,
    rule: bool,
    files: Vec<KnowledgeProposalEntryFileResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalChangeResponse {
    hash: String,
    #[schema(required = true)]
    entry: Option<KnowledgeProposalEntryAfterResponse>,
    difference: KnowledgeProposalDifferenceResponse,
    folder: Vec<String>,
    text_changed: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalBeforeResponse {
    name: String,
    path: String,
    summary: String,
    rule: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalReviewResponse {
    id: String,
    title: String,
    request: KnowledgeProposalLinkResponse,
    entry: KnowledgeProposalEntryRefResponse,
    proposed_by: KnowledgeProposalProposerResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    revised_at: Option<ApiTime>,
    #[schema(required = true)]
    rationale: Option<String>,
    #[schema(required = true)]
    written_for: Option<i64>,
    state: String,
    out_of_date: bool,
    rule_change: bool,
    viewed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    similar: Option<Vec<String>>,
    #[schema(required = true)]
    before: Option<KnowledgeProposalBeforeResponse>,
    placement: String,
    effects: Vec<String>,
    change: KnowledgeProposalChangeResponse,
    decisions: Vec<RequestDecision>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalGroupResponse {
    kind: ApiKnowledgeProposalGroupKind,
    section: ApiKnowledgeProposalSection,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    request: Option<KnowledgeProposalLinkResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    viewed_count: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    own_party_reason: Option<String>,
    hidden_rules: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    hidden_rules_line: Option<String>,
    proposals: Vec<KnowledgeProposalReviewResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalsResponse {
    waits: KnowledgeProposalWaitsResponse,
    other_people: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    other_people_line: Option<String>,
    hidden_rules: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    hidden_rules_line: Option<String>,
    #[serde(flatten)]
    page: Page<KnowledgeProposalGroupResponse>,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals",
    operation_id = "list_knowledge_proposals",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        KnowledgeProposalsQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = KnowledgeProposalsResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; agent_sign_in.ended; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; agent.no_space; agent.declined; agent.disconnected; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 405, description = "validation.method_not_allowed", body = ProblemDocument, content_type = "application/problem+json", headers(("Allow" = String, description = "GET, HEAD"))),
        (status = 409, description = "A refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list_proposals<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<KnowledgeProposalsQuery>,
    page: PageQuery,
) -> Result<Json<KnowledgeProposalsResponse>, ApiProblem> {
    let filters = KnowledgeProposalFilters::new(query.by, query.batch, query.folder)?
        .with_held_edits(query.include_held_edits == Some(true));
    let result = list_knowledge_proposals(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        filters,
    )
    .await?;
    Ok(Json(result.into()))
}

impl From<KnowledgeProposalGroupKind> for ApiKnowledgeProposalGroupKind {
    fn from(kind: KnowledgeProposalGroupKind) -> Self {
        match kind {
            KnowledgeProposalGroupKind::Batch => Self::Batch,
            KnowledgeProposalGroupKind::Folder => Self::Folder,
        }
    }
}

impl From<KnowledgeProposalSection> for ApiKnowledgeProposalSection {
    fn from(section: KnowledgeProposalSection) -> Self {
        match section {
            KnowledgeProposalSection::WaitingOnYou => Self::WaitingOnYou,
            KnowledgeProposalSection::AlsoDecide => Self::AlsoDecide,
            KnowledgeProposalSection::OwnParty => Self::OwnParty,
        }
    }
}

impl From<VendorStrength> for ApiVendorStrength {
    fn from(strength: VendorStrength) -> Self {
        match strength {
            VendorStrength::Declared => Self::Declared,
            VendorStrength::SelfDescribed => Self::SelfDescribed,
            VendorStrength::Verified => Self::Verified,
        }
    }
}

impl From<KnowledgeProposalWaitBucket> for KnowledgeProposalWaitBucketResponse {
    fn from(bucket: KnowledgeProposalWaitBucket) -> Self {
        Self {
            label: bucket.label,
            count: bucket.count,
        }
    }
}

impl From<KnowledgeProposalWaits> for KnowledgeProposalWaitsResponse {
    fn from(waits: KnowledgeProposalWaits) -> Self {
        Self {
            total: waits.total,
            oldest_at: waits.oldest_at,
            buckets: waits.buckets.into_iter().map(Into::into).collect(),
            line: waits.line,
        }
    }
}

impl From<KnowledgeProposalLink> for KnowledgeProposalLinkResponse {
    fn from(link: KnowledgeProposalLink) -> Self {
        Self {
            id: link.id,
            key: link.key,
            short_link: link.short_link,
        }
    }
}

impl From<KnowledgeProposalEntryRef> for KnowledgeProposalEntryRefResponse {
    fn from(entry: KnowledgeProposalEntryRef) -> Self {
        Self {
            id: entry.id,
            key: entry.key,
            path: entry.path,
            short_link: entry.short_link,
        }
    }
}

impl From<KnowledgeProposalActor> for KnowledgeProposalActorResponse {
    fn from(actor: KnowledgeProposalActor) -> Self {
        Self {
            id: actor.id,
            name: actor.name,
        }
    }
}

impl From<KnowledgeProposalVendor> for KnowledgeProposalVendorResponse {
    fn from(vendor: KnowledgeProposalVendor) -> Self {
        Self {
            code: vendor.code,
            name: vendor.name,
            strength: vendor.strength.map(Into::into),
        }
    }
}

impl From<KnowledgeProposalProposer> for KnowledgeProposalProposerResponse {
    fn from(proposer: KnowledgeProposalProposer) -> Self {
        match proposer {
            KnowledgeProposalProposer::Agent {
                id,
                name,
                vendor,
                for_person,
                at,
            } => Self::Agent {
                id,
                name,
                vendor: vendor.map(Into::into),
                for_person: for_person.into(),
                at,
            },
            KnowledgeProposalProposer::Lorebay { for_person, at } => Self::Lorebay {
                for_person: for_person.into(),
                at,
            },
            KnowledgeProposalProposer::Person {
                id,
                name,
                for_person,
                at,
            } => Self::Person {
                id,
                name,
                for_person: for_person.into(),
                at,
            },
        }
    }
}

impl From<KnowledgeProposalTooLarge> for KnowledgeProposalTooLargeResponse {
    fn from(value: KnowledgeProposalTooLarge) -> Self {
        Self {
            size: value.size,
            budget: value.budget,
        }
    }
}

impl From<KnowledgeProposalBody> for KnowledgeProposalBodyResponse {
    fn from(body: KnowledgeProposalBody) -> Self {
        match body {
            KnowledgeProposalBody::Text(text) => Self::Text(text),
            KnowledgeProposalBody::TooLarge { too_large } => Self::TooLarge {
                too_large: too_large.into(),
            },
        }
    }
}

impl From<KnowledgeProposalDifference> for KnowledgeProposalDifferenceResponse {
    fn from(difference: KnowledgeProposalDifference) -> Self {
        match difference {
            KnowledgeProposalDifference::Lines(lines) => Self::Lines(lines),
            KnowledgeProposalDifference::TooLarge { too_large } => Self::TooLarge {
                too_large: too_large.into(),
            },
        }
    }
}

impl From<KnowledgeProposalEntryFile> for KnowledgeProposalEntryFileResponse {
    fn from(file: KnowledgeProposalEntryFile) -> Self {
        Self {
            id: file.id,
            key: file.key,
            short_link: file.short_link,
            name: file.name,
        }
    }
}

impl From<KnowledgeProposalEntryAfter> for KnowledgeProposalEntryAfterResponse {
    fn from(entry: KnowledgeProposalEntryAfter) -> Self {
        Self {
            path: entry.path,
            name: entry.name,
            summary: entry.summary,
            body: entry.body.into(),
            rule: entry.rule,
            files: entry.files.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<KnowledgeProposalChange> for KnowledgeProposalChangeResponse {
    fn from(change: KnowledgeProposalChange) -> Self {
        Self {
            hash: change.hash,
            entry: change.entry.map(Into::into),
            difference: change.difference.into(),
            folder: change.folder,
            text_changed: change.text_changed,
        }
    }
}

impl From<KnowledgeProposalBefore> for KnowledgeProposalBeforeResponse {
    fn from(before: KnowledgeProposalBefore) -> Self {
        Self {
            name: before.name,
            path: before.path,
            summary: before.summary,
            rule: before.rule,
        }
    }
}

impl From<KnowledgeProposalReview> for KnowledgeProposalReviewResponse {
    fn from(review: KnowledgeProposalReview) -> Self {
        Self {
            id: review.id,
            title: review.title,
            request: review.request.into(),
            entry: review.entry.into(),
            proposed_by: review.proposed_by.into(),
            revised_at: review.revised_at,
            rationale: review.rationale,
            written_for: review.written_for,
            state: review.state,
            out_of_date: review.out_of_date,
            rule_change: review.rule_change,
            viewed: review.viewed,
            similar: review.similar,
            before: review.before.map(Into::into),
            placement: review.placement,
            effects: review.effects,
            change: review.change.into(),
            decisions: review.decisions,
        }
    }
}

impl From<KnowledgeProposalGroup> for KnowledgeProposalGroupResponse {
    fn from(group: KnowledgeProposalGroup) -> Self {
        Self {
            kind: group.kind.into(),
            section: group.section.into(),
            title: group.title,
            request: group.request.map(Into::into),
            folder: group.folder,
            viewed_count: group.viewed_count,
            own_party_reason: group.own_party_reason,
            hidden_rules: group.hidden_rules,
            hidden_rules_line: group.hidden_rules_line,
            proposals: group.proposals.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<KnowledgeProposalsPage> for KnowledgeProposalsResponse {
    fn from(result: KnowledgeProposalsPage) -> Self {
        Self {
            waits: result.waits.into(),
            other_people: result.other_people,
            other_people_line: result.other_people_line,
            hidden_rules: result.hidden_rules,
            hidden_rules_line: result.hidden_rules_line,
            page: Page::builder()
                .items(
                    result
                        .page
                        .items
                        .into_iter()
                        .map(Into::into)
                        .collect::<Vec<_>>(),
                )
                .next_cursor(result.page.next_cursor)
                .build(),
        }
    }
}
