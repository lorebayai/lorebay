use axum::Json;
use axum::extract::State;
use lorebay_core::{
    CompareFile, FileAt, FileComparison, FileComparisonSide, FileComparisonUnavailable,
    compare_file,
};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::records::FileVersionResponse;
use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
pub(crate) struct CompareQuery {
    from: i64,
    to: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CompareResponse {
    id: String,
    namespace_id: String,
    space_id: String,
    key: String,
    name: String,
    from: CompareSide,
    to: CompareSide,
    difference: Option<String>,
    unavailable: Option<CompareUnavailable>,
    largest: Option<u64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CompareSide {
    #[serde(flatten)]
    version: FileVersionResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden_runs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    download: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum CompareUnavailable {
    Deleted,
    NotText,
    TooLarge,
}

impl TryFrom<FileComparisonSide> for CompareSide {
    type Error = ApiProblem;

    fn try_from(side: FileComparisonSide) -> Result<Self, Self::Error> {
        Ok(Self {
            version: side.version.try_into()?,
            hidden_runs: side.hidden_runs,
            download: side.download,
        })
    }
}

impl TryFrom<FileComparison> for CompareResponse {
    type Error = ApiProblem;

    fn try_from(comparison: FileComparison) -> Result<Self, Self::Error> {
        Ok(Self {
            id: comparison.id.to_string(),
            namespace_id: comparison.namespace_id.to_string(),
            space_id: comparison.space_id.to_string(),
            key: comparison.key,
            name: comparison.name,
            from: comparison.from.try_into()?,
            to: comparison.to.try_into()?,
            difference: comparison.difference,
            unavailable: comparison.unavailable.map(|value| match value {
                FileComparisonUnavailable::Deleted => CompareUnavailable::Deleted,
                FileComparisonUnavailable::NotText => CompareUnavailable::NotText,
                FileComparisonUnavailable::TooLarge => CompareUnavailable::TooLarge,
            }),
            largest: comparison.largest,
        })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/compare",
    operation_id = "get_file_compare",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        CompareQuery,
    ),
    responses(
        (status = 200, description = "Two versions with a line difference, or the reason it is unavailable", body = CompareResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument),
        (status = 403, description = "caller.person_only", body = ProblemDocument),
        (status = 404, description = "not_found.generic", body = ProblemDocument),
        (status = 422, description = "validation.failed", body = ProblemDocument),
        (status = 500, description = "server.internal", body = ProblemDocument),
        (status = 503, description = "storage.keys_unavailable", body = ProblemDocument),
    )
)]
pub(super) async fn compare<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    ApiQuery(query): ApiQuery<CompareQuery>,
) -> Result<Json<CompareResponse>, ApiProblem> {
    let input = CompareFile {
        at: FileAt {
            space: &path.space,
            file: &path.file,
        },
        from: query.from,
        to: query.to,
    };
    Ok(Json(
        compare_file(state.library(), state.file_streams(), &caller, input)
            .await?
            .try_into()?,
    ))
}
