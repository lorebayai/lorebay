use lorebay_core::{ListedDirectoryPage, PeopleListOptions, PersonError, list_directory_people};

use crate::AuthState;

use super::caller::VerifiedCaller;

pub(crate) async fn list_users(
    state: &AuthState,
    caller: &VerifiedCaller,
    options: PeopleListOptions,
) -> Result<ListedDirectoryPage, PersonError> {
    list_directory_people(&state.library, &caller.library_caller(), options).await
}
