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
}

#[derive(Clone, Debug)]
pub struct PersonGrantChanges {
    takes_ownerless: Option<Option<String>>,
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
        Ok(Self { takes_ownerless })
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
    write.begin_person_grants(tenant, id)?;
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
    let after = changes
        .takes_ownerless
        .unwrap_or_else(|| person.takes_ownerless.clone());
    if after == person.takes_ownerless {
        write.finish_without_record();
        return Ok(person.into());
    }
    let before = person.takes_ownerless.clone();
    let mut model = person.into_active_model();
    model.takes_ownerless = Set(after.clone());
    let model = repository.update(model).await?;
    record_grants(write, &model, before, after);
    Ok(model.into())
}

pub(super) fn record_grants(
    write: &mut Write<'_>,
    person: &space_person::Model,
    before: Option<String>,
    after: Option<String>,
) {
    let metadata = [
        (
            "before".to_owned(),
            serde_json::json!({"takes_ownerless": before}),
        ),
        (
            "after".to_owned(),
            serde_json::json!({"takes_ownerless": after}),
        ),
    ]
    .into();
    write.record_metadata(
        WriteOperation::ChangePersonGrants,
        &person.tenant_id.to_string(),
        vec![object_refs("person", person.id, None)],
        metadata,
    );
}
