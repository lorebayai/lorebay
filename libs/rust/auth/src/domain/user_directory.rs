use lorebay_core::{PeopleListOptions, Person, PersonError, list_people};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::AuthState;
use crate::repository::account_person::tenant_roles_select;
use crate::repository::agent::AgentRepository;

use super::caller::VerifiedCaller;
use super::stored::require_stored_id;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DirectoryPerson {
    pub agents: u64,
    pub person: Person,
    pub role: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DirectoryPage {
    pub items: Vec<DirectoryPerson>,
    pub next_cursor: Option<String>,
    pub total: u64,
}

pub(crate) async fn list_users(
    state: &AuthState,
    caller: &VerifiedCaller,
    options: PeopleListOptions,
) -> Result<DirectoryPage, PersonError> {
    let core_caller = caller.library_caller();
    let tenant_id = require_stored_id(&core_caller.tenant_id)?;
    let page = list_people(
        &state.library,
        &core_caller,
        options,
        tenant_roles_select(tenant_id),
    )
    .await?;
    let sponsor_ids: Vec<Uuid> = page
        .items
        .iter()
        .map(|item| require_stored_id(&item.person.id))
        .collect::<Result<Vec<_>, _>>()?;
    let counts = AgentRepository::builder()
        .connection(state.database.connection())
        .build()
        .sponsored_counts(tenant_id, &sponsor_ids)
        .await?;
    let items: Vec<_> = page
        .items
        .into_iter()
        .zip(sponsor_ids)
        .map(|(item, id)| {
            DirectoryPerson::builder()
                .agents(counts.get(&id).copied().unwrap_or(0))
                .person(item.person)
                .role(item.role)
                .build()
        })
        .collect();
    Ok(DirectoryPage::builder()
        .items(items)
        .next_cursor(page.next_cursor)
        .total(page.total)
        .build())
}
