use lorebay_lib_core::{LibraryState, PersonError, list_people};

use super::caller::VerifiedCaller;
use super::pagination::{Page, PageOptions};

pub(crate) async fn list_users(
    state: &LibraryState,
    caller: &VerifiedCaller,
    options: PageOptions,
) -> Result<Page<String>, PersonError> {
    let page = list_people(state, &caller.library_caller(), options).await?;
    Ok(Page {
        items: page
            .items
            .into_iter()
            .map(|person| person.username)
            .collect(),
        next_cursor: page.next_cursor,
    })
}
