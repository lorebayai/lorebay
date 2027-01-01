use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AgentFileLink, AgentFileLinkOutcome, AgentFileSummary, AgentFileTextError, CallTarget,
    LinkAddress, LinkAudience, LinkCapture, LinkRole, LinkText, NewAgentFileLink, NewLinkCapture,
    TargetKind, WriteCall, WriteOperation, Written, link_agent_file, parse_link_status_at,
    read_linked_agent_file, write_once,
};
use lorebay_http::{ApiTime, IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::report::LinkReportResponse;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;
use crate::tasks::{AgentFileResponse, TaskPath, resolve_task_write};
use crate::times::{api_time, optional_time};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiLinkRole {
    Evidence,
    Produced,
    Used,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ApiLinkAudience {
    Org,
    People { people: Vec<String> },
    Restricted,
    Space,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct LinkCaptureRequest {
    file_id: String,
    #[schema(value_type = ApiTime)]
    taken_at: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LinkCaptureResponse {
    file_id: String,
    key: String,
    name: String,
    kind: String,
    version: u64,
    taken_at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_cut: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LinkRecordResponse {
    address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<ApiLinkRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audience: Option<ApiLinkAudience>,
    recorded_for_person_id: String,
    recorded_for_name: String,
    /// Present only when the person has left or was removed from the tenant.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    recorded_for_former: bool,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reports: Vec<LinkReportResponse>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    capture: Option<LinkCaptureResponse>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(super) struct LinkRequest {
    address: String,
    source: Option<String>,
    source_kind: Option<String>,
    title: Option<String>,
    summary: Option<String>,
    #[schema(value_type = Option<ApiLinkRole>)]
    role: Option<ApiLinkRole>,
    version: Option<String>,
    status: Option<String>,
    #[schema(value_type = Option<ApiTime>)]
    status_at: Option<String>,
    audience: Option<ApiLinkAudience>,
    capture: Option<LinkCaptureRequest>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LinkAnswer {
    outcome: WriteOutcome,
    #[serde(flatten)]
    file: AgentFileResponse,
    task_title: String,
    omitted: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version_prompt: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

impl From<LinkRole> for ApiLinkRole {
    fn from(role: LinkRole) -> Self {
        match role {
            LinkRole::Evidence => Self::Evidence,
            LinkRole::Produced => Self::Produced,
            LinkRole::Used => Self::Used,
        }
    }
}

impl From<ApiLinkRole> for LinkRole {
    fn from(role: ApiLinkRole) -> Self {
        match role {
            ApiLinkRole::Evidence => Self::Evidence,
            ApiLinkRole::Produced => Self::Produced,
            ApiLinkRole::Used => Self::Used,
        }
    }
}

impl From<LinkAudience> for ApiLinkAudience {
    fn from(audience: LinkAudience) -> Self {
        match audience {
            LinkAudience::Org => Self::Org,
            LinkAudience::People { people } => Self::People { people },
            LinkAudience::Restricted => Self::Restricted,
            LinkAudience::Space => Self::Space,
            LinkAudience::Unknown => Self::Unknown,
        }
    }
}

impl TryFrom<ApiLinkAudience> for LinkAudience {
    type Error = AgentFileTextError;

    fn try_from(audience: ApiLinkAudience) -> Result<Self, Self::Error> {
        match audience {
            ApiLinkAudience::Org => Ok(Self::Org),
            ApiLinkAudience::People { people } => Self::people(people),
            ApiLinkAudience::Restricted => Ok(Self::Restricted),
            ApiLinkAudience::Space => Ok(Self::Space),
            ApiLinkAudience::Unknown => Ok(Self::Unknown),
        }
    }
}

impl TryFrom<LinkCapture> for LinkCaptureResponse {
    type Error = ApiProblem;

    fn try_from(capture: LinkCapture) -> Result<Self, Self::Error> {
        Ok(Self {
            file_id: capture.file_id,
            key: capture.key,
            name: capture.name,
            kind: capture.kind,
            version: capture.version,
            taken_at: api_time(capture.taken_at)?,
            text: capture.text,
            text_cut: capture.text_cut,
        })
    }
}

impl TryFrom<AgentFileLink> for LinkRecordResponse {
    type Error = ApiProblem;

    fn try_from(link: AgentFileLink) -> Result<Self, Self::Error> {
        Ok(Self {
            address: link.address,
            source: link.source,
            source_kind: link.source_kind,
            title: link.title,
            role: link.role.map(Into::into),
            version: link.version,
            status: link.status,
            status_at: optional_time(link.status_at)?,
            audience: link.audience.map(Into::into),
            recorded_for_person_id: link.recorded_for_person_id,
            recorded_for_name: link.recorded_for_name,
            recorded_for_former: link.recorded_for_former,
            reports: link
                .reports
                .into_iter()
                .map(LinkReportResponse::try_from)
                .collect::<Result<Vec<_>, _>>()?,
            capture: link.capture.map(TryInto::try_into).transpose()?,
        })
    }
}

fn optional_link_text(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<LinkText>, ApiProblem> {
    value
        .map(LinkText::try_from)
        .transpose()
        .map_err(|error| ApiProblem::invalid(field, "invalid", error.message()))
}

impl TryFrom<LinkRequest> for NewAgentFileLink {
    type Error = ApiProblem;

    fn try_from(request: LinkRequest) -> Result<Self, Self::Error> {
        let invalid = |field: &'static str, error: AgentFileTextError| {
            ApiProblem::invalid(field, "invalid", error.message())
        };
        Ok(Self::builder()
            .address(LinkAddress::try_from(request.address).map_err(|e| invalid("address", e))?)
            .source(optional_link_text(request.source, "source")?)
            .source_kind(optional_link_text(request.source_kind, "source_kind")?)
            .title(optional_link_text(request.title, "title")?)
            .summary(
                request
                    .summary
                    .map(AgentFileSummary::try_from)
                    .transpose()
                    .map_err(|e| invalid("summary", e))?,
            )
            .role(request.role.map(Into::into))
            .version(optional_link_text(request.version, "version")?)
            .status(optional_link_text(request.status, "status")?)
            .status_at(
                request
                    .status_at
                    .as_deref()
                    .map(parse_link_status_at)
                    .transpose()
                    .map_err(|e| invalid("status_at", e))?,
            )
            .audience(
                request
                    .audience
                    .map(LinkAudience::try_from)
                    .transpose()
                    .map_err(|e| invalid("audience", e))?,
            )
            .capture(
                request
                    .capture
                    .map(|capture| {
                        let taken_at = parse_link_status_at(&capture.taken_at)
                            .map_err(|e| invalid("capture.taken_at", e))?;
                        Ok::<_, ApiProblem>(
                            NewLinkCapture::builder()
                                .file_id(capture.file_id)
                                .taken_at(taken_at)
                                .build(),
                        )
                    })
                    .transpose()?,
            )
            .build())
    }
}

impl TryFrom<AgentFileLinkOutcome> for LinkAnswer {
    type Error = ApiProblem;

    fn try_from(outcome: AgentFileLinkOutcome) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            file: outcome.file.try_into()?,
            task_title: outcome.task_title,
            omitted: outcome.omitted,
            version_prompt: outcome.version_prompt,
            removed: outcome.removed,
        })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link",
    operation_id = "link_file",
    description = "Records or updates an external link on a task held by the calling agent.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Item index from 0 through 2147483647, if supplied"),
    ),
    request_body(
        content = LinkRequest,
        content_type = "application/json",
    ),
    responses(
        (status = 200, description = "Updated an existing link record for this task and address.", body = LinkAnswer),
        (status = 201, description = "Recorded a new link record for this task and address.", body = LinkAnswer),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.canceled; task.failed; task.not_holder; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(super) async fn link<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<LinkRequest>,
) -> Result<Response, ApiProblem> {
    let input = NewAgentFileLink::try_from(request.clone())?;
    caller.agent()?;
    let (space, task, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::LinkFile,
        target: CallTarget::Object(TargetKind::Task, &task),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let (status, outcome) = match write_once(state.library(), call, async |write| {
        let out = link_agent_file(
            write,
            &caller,
            lorebay_core::TaskTarget {
                path_space: Some(&space),
                task_id: &task,
            },
            input,
        )
        .await?;
        let status = if out.created { 201_u16 } else { 200_u16 };
        let recorded = RecordedOutcome {
            status,
            result_ids: vec![Uuid::parse_str(&out.file.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((out, recorded))
    })
    .await?
    {
        Written::First(out) => {
            let status = if out.created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, out)
        }
        Written::Repeated(rec) => {
            let out =
                read_linked_agent_file(state.library(), &caller, &rec.result_ids[0].to_string())
                    .await?;
            let status = StatusCode::from_u16(rec.status).map_err(anyhow::Error::from)?;
            (status, out)
        }
    };
    Ok((status, Json(LinkAnswer::try_from(outcome)?)).into_response())
}
