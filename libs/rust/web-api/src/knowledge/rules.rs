use axum::http::StatusCode;
use axum::response::Response;
use axum::{Json, extract::State};
use lorebay_core::{
    CallTarget, KnowledgeRuleChange, KnowledgeRuleListItem, KnowledgeTarget, RulesUsage,
    VersionedKnowledgeTarget, WriteCall, WriteOperation, Written, authorize_repeat,
    list_knowledge_rules, read_knowledge_rule_change, read_space, rule_knowledge, write_once,
};
use lorebay_http::WriteOutcome;
use lorebay_http::{IdempotencyKey, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    EntryPath, KnowledgeEntryResponse, KnowledgeOutcome, record_write_outcome, repeat_proposal,
};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::pagination::page_options;
use crate::person_requests::SubmittedBatchResponse;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RuleRequest {
    #[schema(minimum = 1)]
    version: i64,
    rule: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RuleAnswer {
    outcome: WriteOutcome,
    #[serde(flatten)]
    entry: KnowledgeEntryResponse,
    rules_before: UsageResponse,
    rules_after: UsageResponse,
    effect: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RulesAnswer {
    usage: UsageResponse,
    notice: String,
    #[serde(flatten)]
    page: Page<RuleListItem>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RuleListItem {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    path: String,
    name: String,
    share: u64,
}

impl From<KnowledgeRuleListItem> for RuleListItem {
    fn from(item: KnowledgeRuleListItem) -> Self {
        Self {
            id: item.id,
            key: item.key,
            short_link: item.short_link,
            path: item.path,
            name: item.name,
            share: item.share,
        }
    }
}

impl TryFrom<KnowledgeRuleChange> for RuleAnswer {
    type Error = ApiProblem;

    fn try_from(change: KnowledgeRuleChange) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            entry: change.entry.try_into()?,
            rules_before: change.rules_before.into(),
            rules_after: change.rules_after.into(),
            effect: change.effect,
        })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/rules",
    operation_id = "list_knowledge_rules",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = RulesAnswer),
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
pub(crate) async fn list_rules<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
) -> Result<Json<RulesAnswer>, ApiProblem> {
    let result =
        list_knowledge_rules(state.library(), &caller, &path.space, page_options(&page)).await?;
    Ok(Json(RulesAnswer {
        usage: result.usage.into(),
        notice: result.notice,
        page: Page::builder()
            .items(
                result
                    .page
                    .items
                    .into_iter()
                    .map(RuleListItem::from)
                    .collect::<Vec<_>>(),
            )
            .next_cursor(result.page.next_cursor)
            .build(),
    }))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule",
    operation_id = "rule_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = RuleRequest,
    responses(
        (status = 200, body = RuleAnswer),
        (status = 201, description = "Proposal opened for a Contributor", body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.rules_limit_reached; knowledge.version_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn rule<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<RuleRequest>,
) -> Result<Response, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let space = if key.is_some() {
        read_space(state.library(), &caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let ids = if key.is_some() {
        vec![
            Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
            Uuid::parse_str(&path.entry).map_err(anyhow::Error::from)?,
        ]
    } else {
        Vec::new()
    };
    let keyed = keyed_write(&caller, key, ("POST", RULE_ROUTE, ids), Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RuleKnowledge,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        authorize_repeat(state.library(), &caller, call.operation, call.target).await?;
    }
    let outcome = match write_once(state.library(), call, async |write| {
        let outcome = rule_knowledge(write, &caller, &space, target, request.rule).await?;
        record_write_outcome(
            outcome,
            200_u16,
            |change| &change.entry.id,
            RuleAnswer::try_from,
        )
    })
    .await?
    {
        Written::First(outcome) => outcome,
        Written::Repeated(outcome) => {
            // POST .../rule returns 200 for leads and 201 for Contributors; [request_id, proposal_id] marks a proposal replay without a schema change.
            if outcome.result_ids.len() == 2 {
                KnowledgeOutcome::Proposal(
                    repeat_proposal(state.library(), &caller, &outcome).await?,
                )
            } else {
                let target = KnowledgeTarget::new(None, Some(outcome.result_ids[0].to_string()))?;
                KnowledgeOutcome::Direct(
                    read_knowledge_rule_change(state.library(), &caller, &space, target)
                        .await?
                        .try_into()?,
                )
            }
        }
    };
    Ok(outcome.into_response_with(StatusCode::OK))
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct UsageResponse {
    count: u64,
    share: u64,
    line: String,
}

impl From<RulesUsage> for UsageResponse {
    fn from(usage: RulesUsage) -> Self {
        Self {
            count: usage.count,
            share: usage.share,
            line: usage.line,
        }
    }
}

const RULE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule";
