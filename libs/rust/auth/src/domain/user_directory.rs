use lorebay_core::{LibraryState, Page, PageOptions, Person, PersonError, list_people};

use super::caller::VerifiedCaller;

pub(crate) async fn list_users(
    state: &LibraryState,
    caller: &VerifiedCaller,
    options: PageOptions,
) -> Result<Page<Person>, PersonError> {
    list_people(state, &caller.library_caller(), options).await
}
