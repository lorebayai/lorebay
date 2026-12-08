use lorebay_core::{PageOptions, PageSizeError};
use lorebay_http::{ListQuery, PageQuery};
use lorebay_problem::FieldError;

use super::WebApiError;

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
