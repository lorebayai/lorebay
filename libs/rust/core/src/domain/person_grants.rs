use sea_orm::{IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::entity::space_person;
use crate::operation::object_refs;
use crate::repository::PersonRepository;
use crate::{
    Person, PersonError, TenantKind, Write, WriteOperation, lock_tenant_for_person_change,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonGrants {
    pub takes_ownerless: Option<String>,
    pub reach: bool,
}

impl From<&space_person::Model> for PersonGrants {
    fn from(person: &space_person::Model) -> Self {
        Self {
            takes_ownerless: person.takes_ownerless.clone(),
            reach: person.reach,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PersonGrantChanges {
    takes_ownerless: Option<Option<String>>,
    reach: Option<bool>,
}

impl PersonGrantChanges {
    pub fn new(takes_ownerless: Option<Option<String>>) -> Result<Self, PersonError> {
        if takes_ownerless
            .as_ref()
            .and_then(Option::as_ref)
            .is_some_and(|value| !matches!(value.as_str(), "first" | "fallback"))
        {
            return Err(PersonError::InvalidGrants);
        }
        Ok(Self {
            takes_ownerless,
            reach: None,
        })
    }

    pub fn reach(mut self, reach: Option<bool>) -> Self {
        self.reach = reach;
        self
    }
}

/// The host sets grants in its own entry, or on the person its write adds, restores or changes; a change to an active person counts even where it changes nothing. Omitted grants stay unchanged.
pub async fn change_person_grants(
    write: &mut Write<'_>,
    tenant: &str,
    kind: TenantKind,
    id: &str,
    changes: PersonGrantChanges,
) -> Result<Person, PersonError> {
    write.begin_person_host_change(WriteOperation::ChangePersonGrants, tenant, id)?;
    if kind == TenantKind::Personal {
        return Err(PersonError::InvalidGrants);
    }
    lock_tenant_for_person_change(write.transaction(), tenant).await?;
    let repository = PersonRepository::builder()
        .connection(write.transaction())
        .build();
    let person = repository
        .lock_by_id(tenant, id)
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(PersonError::NotFound)?;
    let before = PersonGrants::from(&person);
    let after = PersonGrants {
        takes_ownerless: changes
            .takes_ownerless
            .unwrap_or_else(|| before.takes_ownerless.clone()),
        reach: changes.reach.unwrap_or(before.reach),
    };
    if after == before {
        write.finish_person_unchanged(tenant, id);
        return Ok(person.into());
    }
    let mut model = person.into_active_model();
    model.takes_ownerless = Set(after.takes_ownerless.clone());
    model.reach = Set(after.reach);
    let model = repository.update(model).await?;
    record_grants(write, &model, before, after);
    write.note_outside_reroute(tenant, model.id, "role_changed");
    Ok(model.into())
}

pub(super) fn record_grants(
    write: &mut Write<'_>,
    person: &space_person::Model,
    before: PersonGrants,
    after: PersonGrants,
) {
    let metadata = [
        ("before".to_owned(), serde_json::json!(before)),
        ("after".to_owned(), serde_json::json!(after)),
    ]
    .into();
    write.record_metadata(
        WriteOperation::ChangePersonGrants,
        &person.tenant_id.to_string(),
        vec![object_refs("person", person.id, None)],
        metadata,
    );
}
