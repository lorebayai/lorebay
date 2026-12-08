use lorebay_core::{Page as CorePage, PageOptions, PageSizeError};
use lorebay_http::{ListQuery, Page, PageQuery};
use lorebay_problem::FieldError;

use super::WebApiError;
use crate::problems::ApiProblem;

/// Invalid page sizes produce request.invalid_query; cursors are checked by Core operations.
pub fn list_options(query: ListQuery) -> Result<PageOptions, WebApiError> {
    PageOptions::from_text(query.page_size.as_deref(), query.cursor)
        .map_err(|_| invalid_query(PageSizeError::FIELD))
}

pub(crate) fn invalid_query(field: &str) -> WebApiError {
    WebApiError::InvalidQuery(vec![
        FieldError::builder()
            .field(field)
            .code(PageSizeError::FIELD_CODE)
            .message(PageSizeError.to_string())
            .build(),
    ])
}

pub(crate) fn page_options(query: &PageQuery) -> PageOptions {
    PageOptions::builder()
        .page_size(u64::from(query.limit()))
        .cursor(query.cursor().map(str::to_owned))
        .build()
}

pub(crate) fn api_page<T, U: TryFrom<T, Error = ApiProblem>>(
    page: CorePage<T>,
) -> Result<Page<U>, ApiProblem> {
    Ok(Page::builder()
        .items(
            page.items
                .into_iter()
                .map(U::try_from)
                .collect::<Result<Vec<_>, _>>()?,
        )
        .next_cursor(page.next_cursor)
        .build())
}
