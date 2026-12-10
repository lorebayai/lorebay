use axum::Json;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, TryStreamExt};
use lorebay_core::{FileAt, StorePart, StoreReport, put_agent_file_part, report_agent_file};
use lorebay_http::malformed;
use lorebay_storage::StorageError;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use super::start::FileAnswer;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct FilePath {
    pub space: String,
    pub file: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(super) struct UploadQuery {
    store: String,
    offset: Option<u64>,
    sent: Option<u64>,
}

pub(super) async fn upload<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    ApiQuery(query): ApiQuery<UploadQuery>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let at = FileAt {
        space: &path.space,
        file: &path.file,
    };
    match (query.offset, query.sent) {
        (Some(offset), None) => {
            let _slot = state.upload_slots().take(&caller)?;
            let body = request
                .into_body()
                .into_data_stream()
                .map_err(|error| StorageError::Other(error.into()))
                .boxed();
            let progress = put_agent_file_part(
                state.library(),
                state.file_streams(),
                &caller,
                StorePart {
                    at,
                    store: &query.store,
                    offset,
                },
                body,
            )
            .await?;
            Ok(Json(progress).into_response())
        }
        (None, Some(sent)) => {
            empty_report(request).await?;
            let file = report_agent_file(
                state.library(),
                state.file_streams(),
                &caller,
                StoreReport {
                    at: Some(at),
                    store: &query.store,
                    sent,
                },
            )
            .await?;
            Ok((StatusCode::CREATED, Json(FileAnswer::try_from(file)?)).into_response())
        }
        _ => Err(malformed().into()),
    }
}

async fn empty_report(request: Request) -> Result<(), ApiProblem> {
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .is_some_and(|value| value != "0")
    {
        return Err(malformed().into());
    }
    let mut body = request.into_body().into_data_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|error| ApiProblem::internal(&error))?;
        if !chunk.is_empty() {
            return Err(malformed().into());
        }
    }
    Ok(())
}
