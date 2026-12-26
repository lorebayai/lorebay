use std::collections::BTreeMap;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::map_response;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use lorebay_core::{
    ApprovePersonalContextProposalResult, DecidePersonalContextProposalInput,
    DeclinePersonalContextProposalResult, DeletePersonalContextInput, DeletePersonalContextResult,
    ProposeKnowledgeFromPersonalContextInput, ProposePersonalContextInput,
    ProposePersonalContextResult, SetPersonalContextInput, SetPersonalContextResult, WriteCall,
    WriteOperation, Written, approve_personal_context_proposal,
    authorize_personal_context_propose_repeat, decline_personal_context_proposal,
    delete_personal_context, get_personal_context_with_selectors, personal_context_disclosure,
    personal_context_summary_warnings_in, propose_knowledge_from_personal_context,
    propose_personal_context, read_space, read_submitted_person_requests, set_personal_context,
    validate_propose_knowledge_selectors, write_once,
};
use lorebay_http::{
    IdempotencyItem, IdempotencyKey, RecordedOutcome, RequestLanguage, WriteOutcome,
    idempotency_layer, malformed,
};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::idempotency::{keyed_write, resolve_write_space};
use crate::messages;
use crate::person_requests::SubmittedBatchResponse;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;

use records::{
    ApprovePersonalContextResponse, DecideRequest, DeclinePersonalContextResponse,
    DeletePersonalContextResponse, DeleteRequest, PersonalContextResponse, PrivateRepeatResponse,
    ProposeKnowledgeRequest, ProposePersonalContextResponse, ProposeRequest,
    SetPersonalContextResponse, SetRequest,
};

mod records;

const PERSONAL_CONTEXT_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/personal-context";
const PROPOSE_KNOWLEDGE_ROUTE: &str =
    "/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose";
const PROPOSALS_ROUTE: &str =
    "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals";
const APPROVE_ROUTE: &str =
    "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve";
const DECLINE_ROUTE: &str =
    "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline";
const PERSONAL_CONTEXT_BODY_MAX_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
pub(crate) struct ProposalPath {
    space: String,
    proposal: String,
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/personal-context",
            get(read::<S>).post(set::<S>).delete(delete::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/personal-context/propose",
            post(propose_knowledge::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/personal-context/proposals",
            post(propose::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve",
            post(approve::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline",
            post(decline::<S>),
        )
        .layer(idempotency_layer())
        .layer(map_response(private_no_store))
}

async fn private_no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().remove(header::ETAG);
    response
}

fn disclosure_words(language: Option<Extension<RequestLanguage>>) -> (HeaderMap, String) {
    let language = language.map_or_else(
        || RequestLanguage::builder().asked(None).build(),
        |Extension(language)| language,
    );
    let mut headers = HeaderMap::new();
    language.apply(&mut headers);
    (headers, personal_context_disclosure(language.locale()))
}

fn selectors(query: &BTreeMap<String, String>, other: &BTreeMap<String, Value>) -> Vec<String> {
    query.keys().chain(other.keys()).cloned().collect()
}

fn refuse_item(item: Option<IdempotencyItem>) -> Result<(), ApiProblem> {
    match item {
        Some(_) => Err(ApiProblem::invalid(
            "Idempotency-Item",
            "not_allowed",
            message!(
                messages,
                "web-api-validation-failed-personal-context-idempotency-item"
            ),
        )),
        None => Ok(()),
    }
}

fn receipt(outcome: RecordedOutcome) -> Response {
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::OK);
    (
        status,
        Json(PrivateRepeatResponse {
            outcome: WriteOutcome::Done,
            replayed: true,
        }),
    )
        .into_response()
}

fn recorded(status: u16, erasure_entry_id: Option<Uuid>) -> RecordedOutcome {
    RecordedOutcome {
        status,
        result_ids: Vec::new(),
        erasure_entry_id,
    }
}

fn keyed_ids(space: &str, proposal: Option<Uuid>, keyed: bool) -> Result<Vec<Uuid>, ApiProblem> {
    if !keyed {
        return Ok(Vec::new());
    }
    let space = Uuid::parse_str(space).map_err(anyhow::Error::from)?;
    Ok([Some(space), proposal].into_iter().flatten().collect())
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
    operation_id = "get_personal_context",
    description = "Query keys are free-form; owner selectors are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    responses(
        (status = 200, body = PersonalContextResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; knowledge.agent_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.context_proposal_pending", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    language: Option<Extension<RequestLanguage>>,
) -> Result<(HeaderMap, Json<PersonalContextResponse>), ApiProblem> {
    let selectors: Vec<String> = query.keys().cloned().collect();
    let mut result =
        get_personal_context_with_selectors(state.library(), &caller, &path.space, &selectors)
            .await?;
    let (headers, disclosure) = disclosure_words(language);
    result.disclosure = disclosure;
    Ok((headers, Json(PersonalContextResponse::from(result))))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
    operation_id = "set_personal_context",
    description = "Query keys are free-form; owner selectors are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Refused; send each Personal context change on its own"),
    ),
    request_body = SetRequest,
    responses(
        (status = 200, description = "Saved Personal context. A repeat with the same Idempotency-Key answers `{\"outcome\":\"done\",\"replayed\":true}`.", body = SetPersonalContextResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; knowledge.agent_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.context_proposal_pending", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with removed or preview, or a refused Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    clippy::too_many_arguments,
    reason = "HTTP extractors keep the documented authentication, path, key, and body order"
)]
pub(crate) async fn set<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    ApiJson(request): ApiJson<SetRequest, PERSONAL_CONTEXT_BODY_MAX_BYTES>,
) -> Result<Response, ApiProblem> {
    refuse_item(item)?;
    let selectors = selectors(&query, &request.other);
    let proposal_id = request.proposal_id;
    let proposal = proposal_id
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok());
    let space = match key {
        Some(_) => {
            resolve_write_space(
                state.library(),
                &caller,
                &path.space,
                WriteOperation::SetPersonalContext,
            )
            .await?
        }
        None => path.space.clone(),
    };
    let ids = keyed_ids(&space, proposal, key.is_some())?;
    let keyed = keyed_write(
        &caller,
        key,
        ("POST", PERSONAL_CONTEXT_ROUTE, ids),
        None::<&()>,
    )?;
    let input = SetPersonalContextInput::builder()
        .revision(request.revision)
        .text(request.text.unwrap_or_default())
        .proposal_id(proposal_id)
        .selectors(selectors)
        .build();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::SetPersonalContext,
        target: lorebay_core::CallTarget::Space(&space),
    };
    match write_once(state.library(), call, async |write| {
        let result: SetPersonalContextResult =
            set_personal_context(write, &caller, &space, input).await?;
        let outcome = recorded(200, result.erasure_entry_id);
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?
    {
        Written::First(result) => Ok((
            StatusCode::OK,
            Json(SetPersonalContextResponse::from(result)),
        )
            .into_response()),
        Written::Repeated(outcome) => Ok(receipt(outcome)),
    }
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
    operation_id = "delete_personal_context",
    description = "Query keys are free-form; owner selectors are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Refused; send each Personal context change on its own"),
    ),
    request_body = DeleteRequest,
    responses(
        (status = 200, description = "Deleted Personal context. A repeat with the same Idempotency-Key answers `{\"outcome\":\"done\",\"replayed\":true}`.", body = DeletePersonalContextResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; knowledge.agent_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.context_proposal_pending", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with removed or preview, or a refused Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    clippy::too_many_arguments,
    reason = "HTTP extractors keep the documented authentication, path, key, and body order"
)]
pub(crate) async fn delete<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    ApiJson(request): ApiJson<DeleteRequest, PERSONAL_CONTEXT_BODY_MAX_BYTES>,
) -> Result<Response, ApiProblem> {
    refuse_item(item)?;
    let selectors = selectors(&query, &request.other);
    let space = match key {
        Some(_) => {
            resolve_write_space(
                state.library(),
                &caller,
                &path.space,
                WriteOperation::DeletePersonalContext,
            )
            .await?
        }
        None => path.space.clone(),
    };
    let ids = keyed_ids(&space, None, key.is_some())?;
    let keyed = keyed_write(
        &caller,
        key,
        ("DELETE", PERSONAL_CONTEXT_ROUTE, ids),
        None::<&()>,
    )?;
    let input = DeletePersonalContextInput::builder()
        .confirm(request.confirm)
        .revision(request.revision)
        .selectors(selectors)
        .build();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DeletePersonalContext,
        target: lorebay_core::CallTarget::Space(&space),
    };
    match write_once(state.library(), call, async |write| {
        let result: DeletePersonalContextResult =
            delete_personal_context(write, &caller, &space, input).await?;
        let outcome = recorded(200, Some(result.erasure_entry_id));
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?
    {
        Written::First(result) => Ok((
            StatusCode::OK,
            Json(DeletePersonalContextResponse::from(result)),
        )
            .into_response()),
        Written::Repeated(outcome) => Ok(receipt(outcome)),
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals",
    operation_id = "propose_personal_context",
    description = "Query keys are free-form; owner selectors are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Refused; send each Personal context change on its own"),
    ),
    request_body = ProposeRequest,
    responses(
        (status = 201, description = "Proposed Personal context. A repeat with the same Idempotency-Key answers `{\"outcome\":\"done\",\"replayed\":true}`.", body = ProposePersonalContextResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; knowledge.agent_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.context_proposal_pending", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with removed or preview, or a refused Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    clippy::too_many_arguments,
    reason = "HTTP extractors keep the documented authentication, path, key, and body order"
)]
pub(crate) async fn propose<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    language: Option<Extension<RequestLanguage>>,
    ApiJson(request): ApiJson<ProposeRequest, PERSONAL_CONTEXT_BODY_MAX_BYTES>,
) -> Result<Response, ApiProblem> {
    refuse_item(item)?;
    let selectors = selectors(&query, &request.other);
    let space = match key {
        Some(_) => {
            resolve_write_space(
                state.library(),
                &caller,
                &path.space,
                WriteOperation::ProposePersonalContext,
            )
            .await?
        }
        None => path.space.clone(),
    };
    let ids = keyed_ids(&space, None, key.is_some())?;
    let keyed = keyed_write(&caller, key, ("POST", PROPOSALS_ROUTE, ids), None::<&()>)?;
    let input = ProposePersonalContextInput::builder()
        .revision(request.revision)
        .selectors(selectors)
        .text(request.text.unwrap_or_default())
        .build();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ProposePersonalContext,
        target: lorebay_core::CallTarget::Space(&space),
    };
    match write_once(state.library(), call, async |write| {
        let result: ProposePersonalContextResult =
            propose_personal_context(write, &caller, &space, input).await?;
        let outcome = recorded(201, None);
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?
    {
        Written::First(mut result) => {
            let (headers, disclosure) = disclosure_words(language);
            result.disclosure = disclosure;
            Ok((
                StatusCode::CREATED,
                headers,
                Json(ProposePersonalContextResponse::from(result)),
            )
                .into_response())
        }
        Written::Repeated(outcome) => Ok(receipt(outcome)),
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve",
    operation_id = "approve_personal_context_proposal",
    description = "Query keys are free-form; owner selectors are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal's ID"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Refused; send each Personal context change on its own"),
    ),
    request_body = DecideRequest,
    responses(
        (status = 200, description = "Approved Personal context proposal. A repeat with the same Idempotency-Key answers `{\"outcome\":\"done\",\"replayed\":true}`.", body = ApprovePersonalContextResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; knowledge.agent_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.context_proposal_pending", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with removed or preview, or a refused Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    clippy::too_many_arguments,
    reason = "HTTP extractors keep the documented authentication, path, key, and body order"
)]
pub(crate) async fn approve<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    ApiJson(request): ApiJson<DecideRequest, PERSONAL_CONTEXT_BODY_MAX_BYTES>,
) -> Result<Response, ApiProblem> {
    refuse_item(item)?;
    let selectors = selectors(&query, &request.other);
    let proposal = Uuid::parse_str(&path.proposal).ok();
    let space = match key {
        Some(_) => {
            resolve_write_space(
                state.library(),
                &caller,
                &path.space,
                WriteOperation::ApprovePersonalContextProposal,
            )
            .await?
        }
        None => path.space.clone(),
    };
    let ids = keyed_ids(&space, proposal, key.is_some())?;
    let keyed = keyed_write(&caller, key, ("POST", APPROVE_ROUTE, ids), None::<&()>)?;
    let input = DecidePersonalContextProposalInput::builder()
        .proposal_id(path.proposal)
        .revision(request.revision)
        .selectors(selectors)
        .build();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ApprovePersonalContextProposal,
        target: lorebay_core::CallTarget::Space(&space),
    };
    match write_once(state.library(), call, async |write| {
        let result: ApprovePersonalContextProposalResult =
            approve_personal_context_proposal(write, &caller, &space, input).await?;
        let outcome = recorded(200, Some(result.erasure_entry_id));
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?
    {
        Written::First(result) => Ok((
            StatusCode::OK,
            Json(ApprovePersonalContextResponse::from(result)),
        )
            .into_response()),
        Written::Repeated(outcome) => Ok(receipt(outcome)),
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline",
    operation_id = "decline_personal_context_proposal",
    description = "Query keys are free-form; owner selectors are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal's ID"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Refused; send each Personal context change on its own"),
    ),
    request_body = DecideRequest,
    responses(
        (status = 200, description = "Declined Personal context proposal. A repeat with the same Idempotency-Key answers `{\"outcome\":\"done\",\"replayed\":true}`.", body = DeclinePersonalContextResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; knowledge.agent_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.context_proposal_pending", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with removed or preview, or a refused Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    clippy::too_many_arguments,
    reason = "HTTP extractors keep the documented authentication, path, key, and body order"
)]
pub(crate) async fn decline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    ApiJson(request): ApiJson<DecideRequest, PERSONAL_CONTEXT_BODY_MAX_BYTES>,
) -> Result<Response, ApiProblem> {
    refuse_item(item)?;
    let selectors = selectors(&query, &request.other);
    let proposal = Uuid::parse_str(&path.proposal).ok();
    let space = match key {
        Some(_) => {
            resolve_write_space(
                state.library(),
                &caller,
                &path.space,
                WriteOperation::DeclinePersonalContextProposal,
            )
            .await?
        }
        None => path.space.clone(),
    };
    let ids = keyed_ids(&space, proposal, key.is_some())?;
    let keyed = keyed_write(&caller, key, ("POST", DECLINE_ROUTE, ids), None::<&()>)?;
    let input = DecidePersonalContextProposalInput::builder()
        .proposal_id(path.proposal)
        .revision(request.revision)
        .selectors(selectors)
        .build();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DeclinePersonalContextProposal,
        target: lorebay_core::CallTarget::Space(&space),
    };
    match write_once(state.library(), call, async |write| {
        let result: DeclinePersonalContextProposalResult =
            decline_personal_context_proposal(write, &caller, &space, input).await?;
        let outcome = recorded(200, Some(result.erasure_entry_id));
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?
    {
        Written::First(result) => Ok((
            StatusCode::OK,
            Json(DeclinePersonalContextResponse::from(result)),
        )
            .into_response()),
        Written::Repeated(outcome) => Ok(receipt(outcome)),
    }
}

#[derive(Serialize)]
struct CanonicalProposeArgs<'a> {
    revision: &'a Option<String>,
    first_line: Option<i64>,
    last_line: Option<i64>,
    path: &'a Option<String>,
    summary: &'a Option<String>,
    confirm: bool,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose",
    operation_id = "propose_knowledge_from_personal_context",
    description = "Query keys are free-form; owner selectors and disallowed proposal fields are refused.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Refused; send each Personal context change on its own"),
    ),
    request_body = ProposeKnowledgeRequest,
    responses(
        (status = 201, body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "token.personal_context_not_allowed; agent_sign_in.audience_not_allowed; caller.person_only; access.role_not_allowed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held; knowledge.context_changed; knowledge.path_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (with removed or preview, or a refused Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    clippy::too_many_arguments,
    reason = "HTTP extractors keep the documented authentication, path, key, and body order"
)]
pub(crate) async fn propose_knowledge<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<BTreeMap<String, String>>,
    key: Option<IdempotencyKey>,
    item: Option<IdempotencyItem>,
    ApiJson(raw): ApiJson<Value, PERSONAL_CONTEXT_BODY_MAX_BYTES>,
) -> Result<Response, ApiProblem> {
    let Some(object) = raw.as_object() else {
        return Err(ApiProblem::from(malformed()));
    };
    let selectors: Vec<String> = query.keys().chain(object.keys()).cloned().collect();
    authorize_personal_context_propose_repeat(state.library(), &caller, &path.space).await?;
    refuse_item(item)?;
    let request: ProposeKnowledgeRequest =
        serde_json::from_value(raw).map_err(|_| ApiProblem::from(malformed()))?;
    validate_propose_knowledge_selectors(&selectors)?;
    let (space, keyed) =
        propose_knowledge_keyed(&state, &caller, &path.space, key, &request).await?;
    let input = ProposeKnowledgeFromPersonalContextInput::builder()
        .revision(request.revision)
        .first_line(request.first_line)
        .last_line(request.last_line)
        .path(request.path)
        .summary(request.summary)
        .confirm(request.confirm.unwrap_or(false))
        .selectors(selectors)
        .build();
    propose_knowledge_write(&state, &caller, &space, keyed.as_ref(), input).await
}

async fn propose_knowledge_keyed<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    space_slug: &str,
    key: Option<IdempotencyKey>,
    request: &ProposeKnowledgeRequest,
) -> Result<(String, Option<lorebay_http::KeyedWrite>), ApiProblem> {
    let Some(key) = key else {
        return Ok((space_slug.to_owned(), None));
    };
    let space_id = read_space(state.library(), caller, space_slug).await?.id;
    let space_uuid = Uuid::parse_str(&space_id).map_err(anyhow::Error::from)?;
    let args = CanonicalProposeArgs {
        revision: &request.revision,
        first_line: request.first_line,
        last_line: request.last_line,
        path: &request.path,
        summary: &request.summary,
        confirm: request.confirm.unwrap_or(false),
    };
    let keyed = keyed_write(
        caller,
        Some(key),
        ("POST", PROPOSE_KNOWLEDGE_ROUTE, vec![space_uuid]),
        Some(&args),
    )?;
    Ok((space_id, keyed))
}

async fn propose_knowledge_write<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    space: &str,
    keyed: Option<&lorebay_http::KeyedWrite>,
    input: ProposeKnowledgeFromPersonalContextInput,
) -> Result<Response, ApiProblem> {
    let summary = input.summary.clone();
    let call = WriteCall {
        caller,
        keyed,
        operation: WriteOperation::SubmitPersonRequest,
        target: lorebay_core::CallTarget::Space(space),
    };
    match write_once(state.library(), call, async |write| {
        let submitted =
            propose_knowledge_from_personal_context(write, caller, space, input).await?;
        let proposal_uuid = submitted
            .proposal_ids
            .first()
            .map(|id| Uuid::parse_str(id))
            .transpose()
            .map_err(anyhow::Error::from)?
            .ok_or_else(|| ApiProblem::internal(anyhow::anyhow!("Missing proposal ID").as_ref()))?;
        let outcome = RecordedOutcome {
            status: 201,
            result_ids: vec![proposal_uuid],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((submitted, outcome))
    })
    .await?
    {
        Written::First(submitted) => Ok((
            StatusCode::CREATED,
            Json(SubmittedBatchResponse::from_submitted(vec![submitted])?),
        )
            .into_response()),
        Written::Repeated(outcome) => {
            authorize_personal_context_propose_repeat(state.library(), caller, space).await?;
            let mut submitted =
                read_submitted_person_requests(state.library(), caller, &outcome.result_ids)
                    .await?;
            let warnings = summary
                .as_deref()
                .map(|summary| personal_context_summary_warnings_in(state.library(), summary))
                .unwrap_or_default();
            if let Some(first) = submitted.first_mut() {
                first.removed = warnings;
            }
            Ok((
                StatusCode::CREATED,
                Json(SubmittedBatchResponse::from_submitted(submitted)?),
            )
                .into_response())
        }
    }
}
