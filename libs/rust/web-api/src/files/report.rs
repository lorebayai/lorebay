use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use lorebay_core::{
    CallTarget, Caller, FileAt, LinkReport, LinkReportOutcome, WriteCall, WriteOperation, Written,
    read_reported_link, report_file_link, withdraw_file_report, write_once,
};
use lorebay_http::{ApiTime, IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::records::{FileTaskResponse, SpaceFileResponse};
use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;
use crate::times::api_time;

pub(super) const REPORT_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/files/{file}/report";
pub(super) const WITHDRAW_REPORT_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/files/{file}/withdraw-report";

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LinkReportResponse {
    pub(crate) person_id: String,
    pub(crate) name: String,
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) former: bool,
    pub(crate) reported_at: ApiTime,
}

impl TryFrom<LinkReport> for LinkReportResponse {
    type Error = ApiProblem;

    fn try_from(report: LinkReport) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .person_id(report.person_id)
            .name(report.name)
            .former(report.former)
            .reported_at(api_time(report.reported_at)?)
            .build())
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LinkReportActionResponse {
    outcome: WriteOutcome,
    #[serde(flatten)]
    file: SpaceFileResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    task: Option<FileTaskResponse>,
}

impl TryFrom<LinkReportOutcome> for LinkReportActionResponse {
    type Error = ApiProblem;

    fn try_from(value: LinkReportOutcome) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .outcome(WriteOutcome::Done)
            .file(SpaceFileResponse::try_from(value.file)?)
            .task(value.task.map(FileTaskResponse::from))
            .build())
    }
}

#[derive(Clone, Copy)]
enum ReportAction {
    Report,
    Withdraw,
}

impl ReportAction {
    const fn operation(self) -> WriteOperation {
        match self {
            Self::Report => WriteOperation::ReportFile,
            Self::Withdraw => WriteOperation::WithdrawReport,
        }
    }

    const fn route(self) -> &'static str {
        match self {
            Self::Report => REPORT_ROUTE,
            Self::Withdraw => WITHDRAW_REPORT_ROUTE,
        }
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/report",
    operation_id = "report_file",
    description = "Records that the calling person cannot open a link record. Every active space member, Viewers included, may report. A repeat report by the same person changes nothing.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
    ),
    request_body(content = Option<Value>, content_type = "application/json"),
    responses(
        (status = 200, description = "The link record with its current reports.", body = LinkReportActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(super) async fn report<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    key: Option<IdempotencyKey>,
    body: Bytes,
) -> Result<(StatusCode, Json<LinkReportActionResponse>), ApiProblem> {
    handle_action(state, caller, path, (key, body), ReportAction::Report).await
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/withdraw-report",
    operation_id = "withdraw_report",
    description = "Withdraws the calling person's report that a link record could not be opened. Calling without an existing report changes nothing.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
    ),
    request_body(content = Option<Value>, content_type = "application/json"),
    responses(
        (status = 200, description = "The file record without the caller's report.", body = LinkReportActionResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(super) async fn withdraw_report<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    key: Option<IdempotencyKey>,
    body: Bytes,
) -> Result<(StatusCode, Json<LinkReportActionResponse>), ApiProblem> {
    handle_action(state, caller, path, (key, body), ReportAction::Withdraw).await
}

async fn handle_action<S: WebApiState>(
    state: S,
    caller: Caller,
    path: FilePath,
    (key, body): (Option<IdempotencyKey>, Bytes),
    action: ReportAction,
) -> Result<(StatusCode, Json<LinkReportActionResponse>), ApiProblem> {
    caller.person()?;
    parse_empty_object(&body)?;
    let operation = action.operation();
    let (space, file, ids) =
        resolve_report_target(&state, &caller, &path, operation, key.is_some()).await?;
    let keyed = keyed_write(
        &caller,
        key,
        ("POST", action.route(), ids),
        Option::<&Value>::None,
    )?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(&space),
    };
    let at = FileAt {
        space: &space,
        file: &file,
    };
    let outcome = match run_report_write(&state, &caller, at.clone(), call, action).await? {
        Written::First(value) => value,
        Written::Repeated(_) => read_reported_link(state.library(), &caller, operation, at).await?,
    };
    Ok((
        StatusCode::OK,
        Json(LinkReportActionResponse::try_from(outcome)?),
    ))
}

fn parse_empty_object(body: &Bytes) -> Result<(), ApiProblem> {
    if body.is_empty() {
        return Ok(());
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| lorebay_http::malformed())?;
    match value {
        Value::Object(map) if map.is_empty() => Ok(()),
        _ => Err(lorebay_http::malformed().into()),
    }
}

async fn resolve_report_target<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &FilePath,
    operation: WriteOperation,
    keyed: bool,
) -> Result<(String, String, Vec<Uuid>), ApiProblem> {
    if !keyed {
        return Ok((path.space.clone(), path.file.clone(), Vec::new()));
    }
    let at = FileAt {
        space: &path.space,
        file: &path.file,
    };
    let found = read_reported_link(state.library(), caller, operation, at).await?;
    let space_id = found
        .file
        .space
        .map(|space| space.id)
        .ok_or_else(ApiProblem::not_found)?;
    let file_id = found.file.file.id;
    let ids = vec![
        Uuid::parse_str(&space_id).map_err(anyhow::Error::from)?,
        Uuid::parse_str(&file_id).map_err(anyhow::Error::from)?,
    ];
    Ok((space_id, file_id, ids))
}

async fn run_report_write<S: WebApiState>(
    state: &S,
    caller: &Caller,
    at: FileAt<'_>,
    call: WriteCall<'_>,
    action: ReportAction,
) -> Result<Written<LinkReportOutcome>, ApiProblem> {
    write_once(state.library(), call, async |write| {
        let value = match action {
            ReportAction::Report => report_file_link(write, caller, at).await?,
            ReportAction::Withdraw => withdraw_file_report(write, caller, at).await?,
        };
        let file_id = Uuid::parse_str(&value.file.file.id).map_err(anyhow::Error::from)?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![file_id],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((value, outcome))
    })
    .await
}
