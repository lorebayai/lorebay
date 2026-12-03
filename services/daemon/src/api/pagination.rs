use lorebay_core::{PageOptions, PageSizeError};
use lorebay_http::ListQuery;
use lorebay_problem::FieldError;

use super::ApiError;

pub(crate) fn page_options(query: ListQuery) -> Result<PageOptions, ApiError> {
    PageOptions::from_text(query.page_size.as_deref(), query.cursor)
        .map_err(|_| invalid_query(PageSizeError::FIELD))
}

pub(crate) fn invalid_query(field: &str) -> ApiError {
    ApiError::InvalidQuery(vec![
        FieldError::builder()
            .field(field)
            .code(PageSizeError::FIELD_CODE)
            .message(PageSizeError.to_string())
            .build(),
    ])
}
