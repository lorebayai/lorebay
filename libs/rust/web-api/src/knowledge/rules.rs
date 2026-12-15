use axum::{Json, extract::State};
use lorebay_core::{KnowledgeRuleChange, RulesUsage, VersionedKnowledgeTarget, rule_knowledge};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::{EntryPath, KnowledgeEntryResponse};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RuleRequest {
    #[schema(minimum = 1)]
    version: i64,
    rule: bool,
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

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RuleAnswer {
    outcome: &'static str,
    #[serde(flatten)]
    entry: KnowledgeEntryResponse,
    rules_before: UsageResponse,
    rules_after: UsageResponse,
    effect: String,
}

impl TryFrom<KnowledgeRuleChange> for RuleAnswer {
    type Error = ApiProblem;

    fn try_from(change: KnowledgeRuleChange) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: "done",
            entry: change.entry.try_into()?,
            rules_before: change.rules_before.into(),
            rules_after: change.rules_after.into(),
            effect: change.effect,
        })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule",
    operation_id = "rule_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = RuleRequest,
    responses(
        (status = 200, body = RuleAnswer),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.version_changed; knowledge.rules_limit_reached", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn rule<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiJson(request): ApiJson<RuleRequest>,
) -> Result<Json<RuleAnswer>, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let change = state
        .library()
        .run_write(async |write| {
            rule_knowledge(write, &caller, &path.space, target, request.rule).await
        })
        .await?;
    Ok(Json(change.try_into()?))
}
