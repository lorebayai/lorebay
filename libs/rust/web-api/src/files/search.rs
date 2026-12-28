use lorebay_core::{
    Caller, FILE_SEARCH_SURFACE, FileHit, FileHitGroup, FileMatch, FileMatchCount, FileSearchError,
    FileSearchPage, FileSearchQuery, FileSearchSort, LibraryState, PageOptions, SpaceFileFilters,
    search_space_files,
};
use lorebay_messages::{Value, message};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::records::{FileFilters, FileTaskResponse, SpaceFileResponse};
use crate::{messages, problems::ApiProblem};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileSearchResponse {
    items: Vec<FileHitGroupResponse>,
    matches: Vec<FileMatchCount>,
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileHitGroupResponse {
    task: FileTaskResponse,
    files: Vec<FileHitResponse>,
}

impl TryFrom<FileHitGroup> for FileHitGroupResponse {
    type Error = ApiProblem;

    fn try_from(group: FileHitGroup) -> Result<Self, Self::Error> {
        let files = group
            .files
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            task: group.task.into(),
            files,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileHitResponse {
    #[serde(flatten)]
    file: SpaceFileResponse,
    #[serde(rename = "match")]
    found: FileMatch,
}

impl TryFrom<FileHit> for FileHitResponse {
    type Error = ApiProblem;

    fn try_from(hit: FileHit) -> Result<Self, Self::Error> {
        Ok(Self {
            file: hit.file.try_into()?,
            found: hit.found,
        })
    }
}

impl From<FileSearchError> for ApiProblem {
    fn from(error: FileSearchError) -> Self {
        match error {
            FileSearchError::Search(error) => error.into(),
            FileSearchError::File(error) => error.into(),
            FileSearchError::Unsupported => {
                lorebay_http::feature_unsupported(FILE_SEARCH_SURFACE.0).into()
            }
        }
    }
}

pub(super) async fn search(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    page: PageOptions,
    filters: FileFilters,
) -> Result<FileSearchResponse, ApiProblem> {
    if !state.settings().released.contains(FILE_SEARCH_SURFACE) {
        return Err(FileSearchError::Unsupported.into());
    }
    caller.person()?;
    let sort = search_sort(&filters)?;
    let query = FileSearchQuery {
        q: filters.q.unwrap_or_default(),
        filters: SpaceFileFilters {
            name: filters.name,
            task: filters.task,
        },
        sort,
    };
    let FileSearchPage {
        items,
        matches,
        next_cursor,
    } = search_space_files(state, caller, space, page, query).await?;
    let items = items
        .into_iter()
        .map(TryInto::try_into)
        .collect::<Result<_, _>>()?;
    Ok(FileSearchResponse {
        items,
        matches,
        next_cursor,
    })
}

fn search_sort(filters: &FileFilters) -> Result<FileSearchSort, ApiProblem> {
    if let Some(field) = filters
        .extra
        .keys()
        .find(|field| !matches!(field.as_str(), "limit" | "cursor"))
    {
        let detail = message!(
            messages,
            "web-api-validation-failed-field-not-accepted",
            field = Value::Text(field.clone())
        );
        return Err(ApiProblem::invalid(field, "invalid", detail));
    }
    if filters
        .group
        .as_deref()
        .is_some_and(|group| group != "task")
    {
        return Err(ApiProblem::invalid(
            "group",
            "invalid",
            message!(messages, "web-api-file-search-group"),
        ));
    }
    match filters.sort.as_deref() {
        None | Some("best") => Ok(FileSearchSort::Best),
        Some("newest") => Ok(FileSearchSort::Newest),
        Some(_) => Err(ApiProblem::invalid(
            "sort",
            "invalid",
            message!(messages, "web-api-file-search-sort"),
        )),
    }
}
