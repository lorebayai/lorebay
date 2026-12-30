use lorebay_core::{
    KnowledgeTakenBack, NotMeKnowledgeInput, RequestRead, not_me_knowledge,
    read_knowledge_mark_taken_back, read_knowledge_taken_back, write_once_or_refuse,
};
use lorebay_http::KeyedWrite;

use super::*;
use crate::idempotency::{keep_refusal, recorded_refusal_status};
use crate::person_requests::PersonRequestResponse;

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeTakenBackResponse {
    outcome: WriteOutcome,
    entry: KnowledgeEntryResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    request: Option<RequestRead<PersonRequestResponse>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

impl TryFrom<KnowledgeTakenBack> for KnowledgeTakenBackResponse {
    type Error = ApiProblem;
    fn try_from(result: KnowledgeTakenBack) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            entry: result.entry.try_into()?,
            request: result
                .request
                .map(|request| request.try_map(TryInto::try_into))
                .transpose()?,
            removed: result.removed,
        })
    }
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/not-me", operation_id = "not_me_knowledge",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("entry" = String, Path)),
    request_body = NotMeKnowledgeInput,
    responses(
        (status = 200, body = KnowledgeTakenBackResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; cli_sign_in.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.preview_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn not_me<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<NotMeKnowledgeInput>,
) -> Result<Json<KnowledgeTakenBackResponse>, ApiProblem> {
    let space = read_space(state.library(), &caller, &path.space).await?.id;
    let target = path.target()?;
    let entry_id = resolve_knowledge_target_id(
        state.library(),
        &caller,
        &space,
        WriteOperation::NotMeKnowledge,
        &target,
    )
    .await?
    .ok_or_else(ApiProblem::not_found)?;
    let write_target = KnowledgeTarget::from_reference(entry_id.to_string())?;
    let kind = if input.mark.is_some() && input.version.is_none() {
        NotMeTargetKind::Mark
    } else {
        NotMeTargetKind::Approval
    };
    let mark_id = input
        .mark
        .as_deref()
        .and_then(|raw| Uuid::parse_str(raw).ok());
    let keyed = not_me_key(&caller, key, &space, entry_id, &input)?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::NotMeKnowledge,
        target: CallTarget::Space(&space),
    };
    let records_refusal = !caller.is_agent();
    let refusal = |problem: &ApiProblem| {
        records_refusal
            .then(|| recorded_refusal_status(problem))
            .flatten()
    };
    let written = match write_once_or_refuse(state.library(), call, refusal, async |write| {
        let result = not_me_knowledge(write, &caller, &space, write_target, input).await?;
        let outcome = not_me_outcome(entry_id, mark_id, &result)?;
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await
    {
        Ok(written) => written,
        Err(problem) => {
            keep_refusal(state.library(), &caller, keyed.as_ref(), &problem).await;
            return Err(problem);
        }
    };
    let result = resolve_not_me_result(&state, &caller, written, kind).await?;
    Ok(Json(result.try_into()?))
}

fn not_me_outcome(
    entry_id: Uuid,
    mark_id: Option<Uuid>,
    result: &KnowledgeTakenBack,
) -> Result<RecordedOutcome, ApiProblem> {
    let second_id = match &result.request {
        Some(RequestRead::Full(request)) => {
            Uuid::parse_str(&request.details.id).map_err(anyhow::Error::from)?
        }
        Some(RequestRead::Waiting { .. }) => {
            return Err(ApiProblem::from(anyhow::anyhow!("Missing first request")));
        }
        None => mark_id.ok_or_else(ApiProblem::not_found)?,
    };
    Ok(RecordedOutcome::builder()
        .status(200_u16)
        .result_ids(vec![entry_id, second_id])
        .build())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NotMeTargetKind {
    Approval,
    Mark,
}

async fn resolve_not_me_result<S: WebApiState>(
    state: &S,
    caller: &Caller,
    written: Written<KnowledgeTakenBack>,
    kind: NotMeTargetKind,
) -> Result<KnowledgeTakenBack, ApiProblem> {
    match written {
        Written::First(result) => Ok(result),
        Written::Repeated(outcome) if kind == NotMeTargetKind::Mark => {
            Ok(read_knowledge_mark_taken_back(
                state.library(),
                caller,
                &outcome.result_ids[0].to_string(),
                &outcome.result_ids[1].to_string(),
            )
            .await?)
        }
        Written::Repeated(outcome) => Ok(read_knowledge_taken_back(
            state.library(),
            caller,
            &outcome.result_ids[0].to_string(),
            &outcome.result_ids[1].to_string(),
        )
        .await?),
    }
}

fn not_me_key(
    caller: &Caller,
    key: Option<IdempotencyKey>,
    space: &str,
    entry_id: Uuid,
    input: &NotMeKnowledgeInput,
) -> Result<Option<KeyedWrite>, ApiProblem> {
    let ids = if key.is_some() {
        vec![
            Uuid::parse_str(space).map_err(anyhow::Error::from)?,
            entry_id,
        ]
    } else {
        Vec::new()
    };
    let keyed = keyed_write(
        caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/not-me",
            ids,
        ),
        Some(input),
    )?;
    Ok(keyed)
}
