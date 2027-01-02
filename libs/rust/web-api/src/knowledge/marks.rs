use axum::Json;
use axum::extract::State;
use chrono::NaiveDate;
use lorebay_core::{
    CallTarget, KnowledgeEntry, KnowledgeError, KnowledgeFlagCode, KnowledgeInputError,
    KnowledgeMarkBatchResult, KnowledgeMarkCleared, KnowledgeMarkOutcome, KnowledgeMarkRefused,
    KnowledgeMarkTarget, KnowledgeTarget, WriteCall, WriteOperation, Written, authorize_repeat,
    mark_knowledge_up_to_date, read_knowledge_entry_review_date_by_id, read_knowledge_mark_run,
    read_space, resolve_knowledge_target_id, resolve_mark_target_ids, set_knowledge_review_date,
    write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome, present};
use lorebay_problem::ProblemDocument;
use lorebay_types::Reference;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{EntryPath, KnowledgeEntryResponse};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

/// Request body for setting or clearing a Knowledge entry's review date.
/// `on` must be present; explicit `null` clears the date.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviewDateRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, format = Date, example = "2026-11-01")]
    on: Option<Option<String>>,
}

/// Response for setting or clearing a review date.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReviewDateResponse {
    outcome: WriteOutcome,
    namespace_id: String,
    #[serde(flatten)]
    entry: KnowledgeEntryResponse,
}

/// One additional entry to mark up to date alongside the path entry.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct UpToDateExtraEntry {
    entry: String,
    #[schema(minimum = 1)]
    version: i64,
}

/// Request body for marking one or several Knowledge entries up to date.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct UpToDateRequest {
    #[schema(minimum = 1)]
    version: i64,
    #[serde(default)]
    #[builder(default = Vec::new())]
    entries: Vec<UpToDateExtraEntry>,
    #[serde(default)]
    #[builder(default = None)]
    quote: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiUpToDateOutcome {
    Done,
    PartlyDone,
}

impl From<KnowledgeMarkOutcome> for ApiUpToDateOutcome {
    fn from(outcome: KnowledgeMarkOutcome) -> Self {
        match outcome {
            KnowledgeMarkOutcome::Done => Self::Done,
            KnowledgeMarkOutcome::PartlyDone => Self::PartlyDone,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UpToDateClearedEntryResponse {
    #[serde(flatten)]
    entry: KnowledgeEntryResponse,
    cleared: Vec<String>,
}

impl TryFrom<KnowledgeMarkCleared> for UpToDateClearedEntryResponse {
    type Error = ApiProblem;

    fn try_from(item: KnowledgeMarkCleared) -> Result<Self, Self::Error> {
        Ok(Self {
            entry: item.entry.try_into()?,
            cleared: item
                .cleared
                .into_iter()
                .map(KnowledgeFlagCode::as_str)
                .map(str::to_owned)
                .collect(),
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UpToDateRefusedEntryResponse {
    index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    entry_id: Option<String>,
    code: String,
    message: String,
}

impl From<KnowledgeMarkRefused> for UpToDateRefusedEntryResponse {
    fn from(item: KnowledgeMarkRefused) -> Self {
        Self {
            index: item.index,
            entry_id: item.entry_id,
            code: item.code,
            message: item.message,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UpToDateResponse {
    outcome: ApiUpToDateOutcome,
    namespace_id: String,
    entries: Vec<UpToDateClearedEntryResponse>,
    refused: Vec<UpToDateRefusedEntryResponse>,
}

fn to_up_to_date_response(
    namespace_id: String,
    result: KnowledgeMarkBatchResult,
) -> Result<UpToDateResponse, ApiProblem> {
    let outcome = result.outcome.into();
    let entries = result
        .entries
        .into_iter()
        .map(TryInto::try_into)
        .collect::<Result<Vec<_>, ApiProblem>>()?;
    let refused = result.refused.into_iter().map(Into::into).collect();
    Ok(UpToDateResponse {
        outcome,
        namespace_id,
        entries,
        refused,
    })
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/review-date",
    operation_id = "review_date_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's key, ID or path"),
    ),
    request_body = ReviewDateRequest,
    responses(
        (status = 200, body = ReviewDateResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; cli_sign_in.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn review_date<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<ReviewDateRequest>,
) -> Result<Json<ReviewDateResponse>, ApiProblem> {
    let Some(on) = body.on.as_ref() else {
        return Err(KnowledgeError::InvalidReviewDate.into());
    };
    let parsed_date = parse_review_date(on.as_deref())?;
    let space = read_space(state.library(), &caller, &path.space).await?.id;
    let original_target = path.target()?;
    let resolved_entry = resolve_knowledge_target_id(
        state.library(),
        &caller,
        &space,
        WriteOperation::ReviewDateKnowledge,
        &original_target,
    )
    .await?;
    let write_target = record_review_date_target(resolved_entry, original_target)?;
    let ids = review_date_key_ids(key.is_some(), &space, resolved_entry)?;
    let keyed = keyed_write(
        &caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/review-date",
            ids,
        ),
        Some(&body),
    )?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ReviewDateKnowledge,
        target: CallTarget::Space(&space),
    };
    let written = write_once(state.library(), call, async |write| {
        let entry =
            set_knowledge_review_date(write, &caller, &space, write_target, parsed_date).await?;
        let entry_id = Uuid::parse_str(&entry.id).map_err(anyhow::Error::from)?;
        let outcome = RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(vec![entry_id])
            .build();
        Ok::<_, ApiProblem>((entry, outcome))
    })
    .await?;
    let entry = match written {
        Written::First(entry) => entry,
        Written::Repeated(outcome) => {
            replay_review_date(&state, &caller, &space, outcome.result_ids[0]).await?
        }
    };
    Ok(Json(ReviewDateResponse {
        outcome: WriteOutcome::Done,
        namespace_id: caller.tenant_id.clone(),
        entry: entry.try_into()?,
    }))
}

fn record_review_date_target(
    resolved_entry: Option<Uuid>,
    original_target: KnowledgeTarget,
) -> Result<KnowledgeTarget, ApiProblem> {
    let Some(entry_id) = resolved_entry else {
        return Ok(original_target);
    };
    lorebay_http::record_write_target(Some(entry_id));
    Ok(KnowledgeTarget::from_reference(entry_id.to_string())?)
}

fn review_date_key_ids(
    keyed: bool,
    space: &str,
    entry_id: Option<Uuid>,
) -> Result<Vec<Uuid>, ApiProblem> {
    if !keyed {
        return Ok(Vec::new());
    }
    let mut bound = vec![Uuid::parse_str(space).map_err(anyhow::Error::from)?];
    if let Some(entry_id) = entry_id {
        bound.push(entry_id);
    }
    Ok(bound)
}

async fn replay_review_date<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    space: &str,
    entry_id: Uuid,
) -> Result<KnowledgeEntry, ApiProblem> {
    authorize_repeat(
        state.library(),
        caller,
        WriteOperation::ReviewDateKnowledge,
        CallTarget::Space(space),
    )
    .await?;
    Ok(
        read_knowledge_entry_review_date_by_id(state.library(), caller, &entry_id.to_string())
            .await?,
    )
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/up-to-date",
    operation_id = "up_to_date_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's key, ID or path"),
    ),
    request_body = UpToDateRequest,
    responses(
        (status = 200, body = UpToDateResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; cli_sign_in.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.version_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn up_to_date<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<UpToDateRequest>,
) -> Result<Json<UpToDateResponse>, ApiProblem> {
    if !body.entries.is_empty() {
        lorebay_http::mark_write_bulk();
    }
    let (space, items, keyed) = prepare_mark_batch(&state, &caller, (&path, &body, key)).await?;
    let quote = body.quote;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::UpToDateKnowledge,
        target: CallTarget::Space(&space),
    };
    let written = write_once(state.library(), call, async |write| {
        let result = mark_knowledge_up_to_date(write, &caller, &space, items, quote).await?;
        let outcome = RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(vec![result.run_id])
            .build();
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?;
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => {
            authorize_repeat(
                state.library(),
                &caller,
                WriteOperation::UpToDateKnowledge,
                CallTarget::Space(&space),
            )
            .await?;
            read_knowledge_mark_run(state.library(), &caller, &space, outcome.result_ids[0]).await?
        }
    };
    Ok(Json(to_up_to_date_response(
        caller.tenant_id.clone(),
        result,
    )?))
}

async fn prepare_mark_batch<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    (path, body, key): (&EntryPath, &UpToDateRequest, Option<IdempotencyKey>),
) -> Result<
    (
        String,
        Vec<KnowledgeMarkTarget>,
        Option<lorebay_http::KeyedWrite>,
    ),
    ApiProblem,
> {
    let (raw_refs, mut items) = build_mark_targets(&path.entry, body)?;
    let space = read_space(state.library(), caller, &path.space).await?.id;
    let targets: Vec<KnowledgeTarget> = items.iter().map(|item| item.target.clone()).collect();
    let resolved_ids = resolve_mark_target_ids(state.library(), caller, &space, &targets).await?;
    if items.len() == 1 {
        lorebay_http::record_write_target(resolved_ids.first().copied().flatten());
    }
    for (item, resolved) in items.iter_mut().zip(resolved_ids.iter().copied()) {
        item.resolved_id = Some(resolved);
    }
    let (ids, digest_items) =
        mark_key_binding(&space, &raw_refs, &resolved_ids, &items, key.is_some())?;
    let digest = BoundMarkBatch {
        quote: body.quote.as_deref(),
        items: digest_items,
    };
    let keyed = keyed_write(
        caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/up-to-date",
            ids,
        ),
        Some(&digest),
    )?;
    Ok((space, items, keyed))
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct BoundMarkBatch<'a> {
    quote: Option<&'a str>,
    items: Vec<BoundMarkItem>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct BoundMarkItem {
    entry_id: Option<String>,
    unresolved_ref: Option<String>,
    version: i64,
}

fn mark_key_binding(
    space: &str,
    raw_refs: &[String],
    resolved_ids: &[Option<Uuid>],
    items: &[KnowledgeMarkTarget],
    keyed: bool,
) -> Result<(Vec<Uuid>, Vec<BoundMarkItem>), ApiProblem> {
    if !keyed {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut ids = vec![Uuid::parse_str(space).map_err(anyhow::Error::from)?];
    let mut bound = Vec::with_capacity(items.len());
    for ((raw, resolved), item) in raw_refs
        .iter()
        .zip(resolved_ids.iter().copied())
        .zip(items.iter())
    {
        // Keep an explicitly supplied canonical ID in the binding even if visibility changes.
        let bound_id = match Reference::parse(raw) {
            Reference::Id(id) => Some(id),
            Reference::Name(_) => resolved,
        };
        if let Some(id) = bound_id {
            ids.push(id);
        }
        bound.push(
            BoundMarkItem::builder()
                .entry_id(bound_id.map(|id| id.to_string()))
                .unresolved_ref(bound_id.is_none().then(|| raw.clone()))
                .version(item.version)
                .build(),
        );
    }
    Ok((ids, bound))
}

fn parse_review_date(raw: Option<&str>) -> Result<Option<NaiveDate>, ApiProblem> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| KnowledgeError::InvalidReviewDate.into())
}

fn build_mark_targets(
    first_entry: &str,
    body: &UpToDateRequest,
) -> Result<(Vec<String>, Vec<KnowledgeMarkTarget>), ApiProblem> {
    if body.version < 1 || body.entries.iter().any(|extra| extra.version < 1) {
        return Err(KnowledgeInputError::Version.into());
    }
    let mut raw_refs = Vec::with_capacity(1 + body.entries.len());
    let mut items = Vec::with_capacity(1 + body.entries.len());
    raw_refs.push(first_entry.to_owned());
    items.push(KnowledgeMarkTarget::new(
        KnowledgeTarget::from_reference(first_entry.to_owned())?,
        body.version,
    ));
    for extra in &body.entries {
        raw_refs.push(extra.entry.clone());
        items.push(KnowledgeMarkTarget::new(
            KnowledgeTarget::from_reference(extra.entry.clone())?,
            extra.version,
        ));
    }
    Ok((raw_refs, items))
}
