use lorebay_core::{Page as CorePage, PageArgument, PageOptions};
use lorebay_http::{Page, PageQuery};
use serde_json::json;

use crate::problems::ApiProblem;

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
        .items(api_items(page.items)?)
        .next_cursor(page.next_cursor)
        .build())
}

pub(crate) fn api_items<T, U: TryFrom<T, Error = ApiProblem>>(
    items: Vec<T>,
) -> Result<Vec<U>, ApiProblem> {
    items.into_iter().map(U::try_from).collect()
}

/// Preserves malformed or repeated values for Core to refuse after checking access.
pub(crate) fn page_argument(query: &[(String, String)], name: &str) -> Option<PageArgument> {
    let sent: Vec<_> = query
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .collect();
    match sent.as_slice() {
        [] => None,
        [value] => Some(PageArgument::Text((*value).to_owned())),
        values => Some(PageArgument::Json(json!(values))),
    }
}
