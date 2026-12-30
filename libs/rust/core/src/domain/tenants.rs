use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU32;
use std::slice::from_ref;

use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry, PurgeClass, Scope,
    ScopeKind, StorageError, covering_tombstones, erase,
};
use lorebay_types::{Reference, is_reserved};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, IntoActiveModel,
    QueryFilter, Set,
};
use serde::Serialize;
use serde_json::{Value, json};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::{agent_activity, space_agent_delivery, space_tenant};
use crate::operation::object_refs;
use crate::repository::{
    AgentArrivalRepository, AgentDepartureNoticeRepository, SpaceAgentDeliveryRepository,
    TenantRepository, TenantSlugRepository, delete_hold_history,
};
use crate::{
    CREATOR_ACCOUNT_ID, CallTarget, Caller, CallerError, TENANT_KIND, TenantKind, Write,
    WriteOperation, WriteSubject, messages,
};

use super::space_rows_purge::{delete_batch, require_deletion};
use super::tenant_input::{TENANT_SLUG_MAX_BYTES, TenantDetails, TenantInputError, TenantSlug};
use super::time::now_millis;

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum TenantError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    IdTaken,
    #[error(transparent)]
    Input(#[from] TenantInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    NotFound,
    PersonalNamespace {
        name: String,
    },
    PersonalNamespaceDeletion {
        name: String,
    },
    SlugLimit {
        max: NonZeroU32,
        name: String,
    },
    SlugTaken {
        suggestion: String,
    },
}

impl TenantError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::IdTaken => "tenant.id_taken",
            Self::Input(_) => "request.invalid_body",
            Self::NotFound => "not_found.generic",
            Self::PersonalNamespace { .. } | Self::PersonalNamespaceDeletion { .. } => {
                "tenant.personal_namespace"
            }
            Self::SlugLimit { .. } => "tenant.slug_limit",
            Self::SlugTaken { .. } => "tenant.slug_taken",
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        let text = |value: &String| MessageValue::Text(value.clone());
        match self {
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::IdTaken => message!(messages, "tenant-id-taken"),
            Self::Input(error) => error.message(),
            Self::NotFound => message!(messages, "core-not-found-generic-short"),
            Self::PersonalNamespace { name } => {
                message!(
                    messages,
                    "core-tenant-personal-namespace",
                    name = text(name)
                )
            }
            Self::PersonalNamespaceDeletion { name } => message!(
                messages,
                "core-tenant-personal-namespace-deletion",
                name = text(name)
            ),
            Self::SlugLimit { max, name } => message!(
                messages,
                "core-tenant-slug-limit",
                max = MessageValue::Count(i64::from(max.get())),
                name = text(name)
            ),
            Self::SlugTaken { suggestion } => message!(
                messages,
                "core-tenant-slug-taken",
                suggestion = text(suggestion)
            ),
        }
    }
}

/// How people and agents read a namespace's name, in English.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NamespaceName {
    /// An org's own name, or "<person>'s org" for a person's own org.
    pub name: String,
    /// The person's own name, for their own org alone.
    pub person_name: Option<String>,
}

/// A namespace as answers name it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NamespaceIdentity {
    pub id: String,
    pub slug: String,
    /// An org's own name, or "<person>'s org" for a person's own org.
    pub name: String,
    #[schema(value_type = String)]
    pub kind: TenantKind,
    /// The person's own name, for their own org alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person_name: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewTenant {
    pub id: String,
    pub details: TenantDetails,
    pub kind: TenantKind,
    pub creator_account_id: Option<Uuid>,
    pub creator_person_id: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Tenant {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub creator_person_id: Option<String>,
    pub created_at: i64,
}

impl From<space_tenant::Model> for Tenant {
    fn from(model: space_tenant::Model) -> Self {
        Self {
            id: model.id.to_string(),
            name: model.name,
            slug: model.slug,
            creator_person_id: model.creator_person_id.map(|id| id.to_string()),
            created_at: wire_time(model.created_at),
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TenantSlugAvailability {
    pub available: bool,
    pub suggestion: Option<String>,
}

impl NamespaceIdentity {
    #[must_use]
    pub fn new(kind: TenantKind, tenant: Tenant) -> Self {
        let NamespaceName { name, person_name } = namespace_name(kind, tenant.name);
        Self {
            id: tenant.id,
            slug: tenant.slug,
            name,
            kind,
            person_name,
        }
    }
}

/// Words a namespace from its stored name, which for a Personal namespace is its person's.
pub fn namespace_name(kind: TenantKind, stored: impl Into<String>) -> NamespaceName {
    let stored = stored.into();
    match kind {
        TenantKind::Org => NamespaceName {
            name: stored,
            person_name: None,
        },
        TenantKind::Personal => NamespaceName {
            name: format!("{stored}'s org"),
            person_name: Some(stored),
        },
    }
}

/// The server supplies the kind and creation identities; no caller means no actor.
pub async fn create_tenant(
    write: &mut Write<'_>,
    caller: Option<&Caller>,
    input: NewTenant,
) -> Result<Tenant, TenantError> {
    if caller.is_some_and(|caller| caller.tenant_kind != input.kind) {
        return Err(
            anyhow::anyhow!("The creation kind must match the caller's tenant kind").into(),
        );
    }
    begin_tenant_write(
        write,
        caller,
        WriteOperation::CreateTenant,
        input.creator_account_id.map(WriteSubject::Account),
    )
    .await?;
    write.require_first_operation()?;
    if let Some(caller) = caller {
        caller.person()?;
    }
    if input.kind == TenantKind::Org {
        let limit = write.state().settings().core.texts.name;
        crate::check_length(&input.details.name, limit).map_err(TenantInputError::NameTooLong)?;
    }
    let model = build_tenant_model(&input, now_millis()?)?;
    TenantSlugRepository::builder()
        .connection(write.transaction())
        .build()
        .lock(&model.slug)
        .await?;
    let repository = TenantRepository::builder()
        .connection(write.transaction())
        .build();
    if repository.insert(model.clone().into_active_model()).await? == 0 {
        return Err(TenantError::IdTaken);
    }
    claim_slug(
        write.transaction(),
        &model.slug,
        &model.id.to_string(),
        input.kind,
        write.state().settings().core.new_name_tries,
    )
    .await?;
    write.created_tenant(&model.id.to_string());
    write.record_metadata(
        WriteOperation::CreateTenant,
        &input.id,
        vec![object_refs("tenant", model.id, None)],
        creation_metadata(input.creator_account_id, input.kind),
    );
    Ok(model.into())
}

fn build_tenant_model(input: &NewTenant, now: i64) -> Result<space_tenant::Model, TenantError> {
    Ok(space_tenant::Model {
        id: require_stored_id(&input.id)?,
        name: input.details.name.clone(),
        slug: input.details.slug.0.clone(),
        creator_person_id: input
            .creator_person_id
            .as_deref()
            .map(require_stored_id)
            .transpose()?,
        created_at: stored_time(now)?,
        deleted_at: None,
    })
}

/// The server authorizes changes to the given tenant; no caller means no actor.
pub async fn change_tenant(
    write: &mut Write<'_>,
    caller: Option<&Caller>,
    tenant_id: &str,
    input: TenantDetails,
    kind: TenantKind,
) -> Result<Tenant, TenantError> {
    begin_tenant_write(write, caller, WriteOperation::ChangeTenant, None).await?;
    if let Some(caller) = caller {
        caller.person()?;
    }
    let repository = TenantRepository::builder()
        .connection(write.transaction())
        .build();
    repository
        .by_id(tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    write.require_first_operation()?;
    let tenant = repository
        .lock_for_person_change(tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    refuse_erased_tenant(write.transaction(), tenant_id).await?;
    if kind == TenantKind::Org {
        crate::check_changed(
            &input.name,
            Some(&tenant.name),
            write.state().settings().core.texts.name,
        )
        .map_err(TenantInputError::NameTooLong)?;
    }
    if tenant.name == input.name && tenant.slug == input.slug.0 {
        write.finish_without_record();
        return Ok(tenant.into());
    }
    if tenant.slug != input.slug.0 {
        let max = write.state().settings().core.spaces.old_names_kept;
        move_slug(
            write.transaction(),
            &tenant,
            &input.slug.0,
            kind,
            (max, write.state().settings().core.new_name_tries),
        )
        .await?;
    }
    let mut model = tenant.into_active_model();
    model.name = Set(input.name);
    model.slug = Set(input.slug.0);
    let tenant = repository.update(model).await?;
    write.record(
        WriteOperation::ChangeTenant,
        tenant_id,
        vec![object_refs("tenant", tenant.id, None)],
    );
    Ok(tenant.into())
}

async fn move_slug(
    transaction: &DatabaseTransaction,
    tenant: &space_tenant::Model,
    slug: &str,
    kind: TenantKind,
    (max, batch): (NonZeroU32, u64),
) -> Result<(), TenantError> {
    let slugs = TenantSlugRepository::builder()
        .connection(transaction)
        .build();
    slugs.lock(slug).await?;
    let id = tenant.id.to_string();
    // Taking back a kept slug adds no old one, so the limit doesn't apply to it.
    let kept = slugs
        .by_slugs(&[slug.to_owned()])
        .await?
        .iter()
        .any(|mapping| mapping.tenant_id == Some(tenant.id));
    if !kept && slugs.count_old(tenant.id).await? >= u64::from(max.get()) {
        return Err(TenantError::SlugLimit {
            max,
            name: namespace_name(kind, tenant.name.clone()).name,
        });
    }
    claim_slug(transaction, slug, &id, kind, batch).await?;
    slugs.retain(&tenant.slug, &id, now_millis()?).await?;
    Ok(())
}

/// Frees one old slug of a tenant, unless it is current again; the caller holds the Personal tenant lock.
pub async fn release_tenant_slug(
    transaction: &DatabaseTransaction,
    tenant: &Tenant,
    slug: &str,
) -> Result<(), TenantError> {
    if slug != tenant.slug {
        TenantSlugRepository::builder()
            .connection(transaction)
            .build()
            .delete_slug(slug, &tenant.id)
            .await?;
    }
    Ok(())
}

/// The Host authorizes deletion and resolves the target tenant's `kind`; `caller` supplies attribution only.
/// The entry's sole operation; erases the tenant's root scope key and re-erases if already deleted,
/// until the purge removes the tenant's rows; after that it answers not found.
/// A Host that uses Auth accounts must delete an org through `lorebay_auth::delete_org_tenant`, or
/// end the org's sign-ins in the same transaction and journal after commit; otherwise a later account deletion cannot finish.
pub async fn delete_tenant(
    write: &mut Write<'_>,
    caller: Option<&Caller>,
    tenant_id: &str,
    kind: TenantKind,
    registry: &ErasureRegistry,
) -> Result<ErasureRecord, TenantError> {
    delete_tenant_with_target(
        write,
        caller,
        tenant_id,
        DeletionTarget::Guarded(kind),
        registry,
    )
    .await
}

/// Deletes an account's personal namespace and leaves its slugs taken; called only as the account deletion's last tenant write after holding its deletion change.
pub async fn delete_personal_namespace(
    write: &mut Write<'_>,
    tenant_id: &str,
    registry: &ErasureRegistry,
) -> Result<ErasureRecord, TenantError> {
    delete_tenant_with_target(
        write,
        None,
        tenant_id,
        DeletionTarget::PersonalNamespace,
        registry,
    )
    .await
}

/// Discards an unconfirmed sign-up's namespace and frees its username; the Host first locks and checks the account.
pub async fn discard_personal_namespace(
    write: &mut Write<'_>,
    tenant_id: &str,
    registry: &ErasureRegistry,
) -> Result<ErasureRecord, TenantError> {
    delete_tenant_with_target(write, None, tenant_id, DeletionTarget::Discard, registry).await
}

#[derive(Clone, Copy)]
enum DeletionTarget {
    Discard,
    Guarded(TenantKind),
    PersonalNamespace,
}

async fn delete_tenant_with_target(
    write: &mut Write<'_>,
    caller: Option<&Caller>,
    tenant_id: &str,
    target: DeletionTarget,
    registry: &ErasureRegistry,
) -> Result<ErasureRecord, TenantError> {
    begin_tenant_write(
        write,
        caller,
        WriteOperation::DeleteTenant,
        Some(WriteSubject::Tenant(tenant_id)),
    )
    .await?;
    if let Some(caller) = caller {
        caller.person()?;
    }
    let repository = TenantRepository::builder()
        .connection(write.transaction())
        .build();
    let tenant = repository
        .by_id_including_deleted(tenant_id)
        .await?
        .ok_or(TenantError::NotFound)?;
    write.require_first_operation()?;
    if matches!(target, DeletionTarget::Guarded(TenantKind::Personal)) {
        return Err(TenantError::PersonalNamespaceDeletion { name: tenant.name });
    }
    if tenant.deleted_at.is_none()
        && let Some(locked) = repository.lock_by_id(tenant_id).await?
    {
        let mut model = locked.into_active_model();
        model.deleted_at = Set(Some(stored_time(now_millis()?)?));
        repository.update(model).await?;
        if matches!(target, DeletionTarget::PersonalNamespace) {
            TenantSlugRepository::builder()
                .connection(write.transaction())
                .build()
                .forget_tenant(tenant.id)
                .await?;
        }
        if matches!(target, DeletionTarget::Discard) {
            TenantSlugRepository::builder()
                .connection(write.transaction())
                .build()
                .delete_tenant(tenant.id)
                .await?;
        }
        write.record(
            WriteOperation::DeleteTenant,
            tenant_id,
            vec![object_refs("tenant", tenant.id, None)],
        );
    } else {
        write.finish_without_record();
    }
    let class = match target {
        DeletionTarget::Guarded(_) => PurgeClass::Day,
        DeletionTarget::PersonalNamespace | DeletionTarget::Discard => PurgeClass::Hour,
    };
    delete_tenant_retained_state(write, tenant.id).await?;
    erase_deleted_tenant(write.transaction(), tenant.id, class, registry).await
}

/// Deletes `space_agent_delivery` rows for a tenant before removing Auth's `agent_sign_in_agent` links.
pub async fn delete_tenant_agent_deliveries(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
) -> Result<(), DbErr> {
    SpaceAgentDeliveryRepository::builder()
        .connection(transaction)
        .build()
        .delete_tenant(tenant_id)
        .await
}

/// Removes a bounded batch of session deliveries still pointing to a deleted space or tenant.
/// `Corrupt` for a scope of another kind, or one that is not deleted.
pub async fn delete_scope_agent_deliveries(
    transaction: &DatabaseTransaction,
    scope: &Scope,
    limit: u64,
) -> Result<u64, StorageError> {
    let column = match scope.kind {
        ScopeKind::Space => space_agent_delivery::Column::SpaceId,
        ScopeKind::Tenant => space_agent_delivery::Column::TenantId,
        _ => return Err(StorageError::Corrupt),
    };
    require_deletion(transaction, scope).await?;
    let delete = delete_batch(space_agent_delivery::Entity, column.eq(scope.id), limit);
    let deleted = transaction
        .execute(&delete)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(deleted.rows_affected())
}

async fn delete_tenant_retained_state(
    write: &mut Write<'_>,
    tenant_id: Uuid,
) -> Result<(), TenantError> {
    delete_hold_history(write.transaction(), tenant_id).await?;
    AgentDepartureNoticeRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_for_tenant(tenant_id)
        .await?;
    AgentArrivalRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_for_tenant(tenant_id)
        .await?;
    write.clear_pending_arrivals_for_tenant(tenant_id);
    delete_agent_activity(write, tenant_id).await?;
    super::personal_context_erasure::delete_tenant_personal_context(write.transaction(), tenant_id)
        .await?;
    Ok(())
}

async fn erase_deleted_tenant(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    class: PurgeClass,
    registry: &ErasureRegistry,
) -> Result<ErasureRecord, TenantError> {
    let erasure = Erasure::builder()
        .scope(
            Scope::builder()
                .kind(ScopeKind::Tenant)
                .id(tenant_id)
                .build(),
        )
        .tenant_id(Some(tenant_id))
        .space_id(None)
        .cause(ErasureCause::Deletion)
        .class(class)
        .build();
    erase(
        transaction,
        registry,
        from_ref(&erasure),
        &ErasureParts::new(),
    )
    .await
    .map_err(|error| TenantError::Internal(error.into()))
}

/// Missing IDs are omitted; the product controls which tenant metadata the caller may see.
pub async fn tenants_by_id(
    transaction: &DatabaseTransaction,
    ids: &[String],
) -> Result<HashMap<String, Tenant>, TenantError> {
    let ids: Vec<_> = ids
        .iter()
        .cloned()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let erased = erased_tenants(transaction, &ids).await?;
    Ok(TenantRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|model| !erased.contains(&model.id))
        .map(|model| (model.id.to_string(), model.into()))
        .collect())
}

/// Returns live tenants made without a creator, in tenant ID order.
pub async fn tenants_without_creator(
    transaction: &DatabaseTransaction,
) -> Result<Vec<Tenant>, TenantError> {
    let rows = TenantRepository::builder()
        .connection(transaction)
        .build()
        .without_creator()
        .await?;
    let erased = erased_tenants(
        transaction,
        &rows
            .iter()
            .map(|row| row.id.to_string())
            .collect::<Vec<_>>(),
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter(|row| !erased.contains(&row.id))
        .map(Into::into)
        .collect())
}

/// Keys are the slugs asked for, current or kept; those that name no live tenant are omitted.
pub async fn tenants_by_slug(
    transaction: &DatabaseTransaction,
    slugs: &[String],
) -> Result<HashMap<String, Tenant>, TenantError> {
    let slugs: Vec<_> = slugs
        .iter()
        .cloned()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mappings = TenantSlugRepository::builder()
        .connection(transaction)
        .build()
        .by_slugs(&slugs)
        .await?;
    let ids: Vec<_> = mappings
        .iter()
        .filter_map(|mapping| mapping.tenant_id)
        .map(|id| id.to_string())
        .collect();
    let tenants = tenants_by_id(transaction, &ids).await?;
    Ok(mappings
        .into_iter()
        .filter_map(|mapping| {
            let tenant = tenants.get(&mapping.tenant_id?.to_string())?.clone();
            Some((mapping.slug, tenant))
        })
        .collect())
}

/// The live tenant an ID or a slug, current or kept, names. An ID is never read as a slug.
pub async fn resolve_tenant(
    transaction: &DatabaseTransaction,
    reference: &str,
) -> Result<Tenant, TenantError> {
    // Postgres refuses a NUL in text, and no ID or slug holds one.
    if reference.contains('\0') {
        return Err(TenantError::NotFound);
    }
    let asked = [reference.to_owned()];
    let mut found = match Reference::parse(reference) {
        Reference::Id(_) => tenants_by_id(transaction, &asked).await?,
        Reference::Name(_) => tenants_by_slug(transaction, &asked).await?,
    };
    found.remove(reference).ok_or(TenantError::NotFound)
}

/// The slugs among these that a namespace holds or once held, at this read's snapshot.
pub async fn taken_tenant_slugs(
    transaction: &DatabaseTransaction,
    slugs: &[TenantSlug],
) -> Result<HashSet<String>, TenantError> {
    let slugs: Vec<_> = slugs.iter().map(|slug| slug.0.clone()).collect();
    let mappings = TenantSlugRepository::builder()
        .connection(transaction)
        .build()
        .by_slugs(&slugs)
        .await?;
    Ok(mappings.into_iter().map(|mapping| mapping.slug).collect())
}

/// A suggestion is free at this read's snapshot and is not reserved.
///
/// `kind` is the kind of the namespace that wants the slug, not of the one that holds it.
/// Pass `Settings::new_name_tries` as `batch`.
pub async fn tenant_slug_availability(
    transaction: &DatabaseTransaction,
    slug: &TenantSlug,
    kind: TenantKind,
    batch: u64,
) -> Result<TenantSlugAvailability, TenantError> {
    let repository = TenantSlugRepository::builder()
        .connection(transaction)
        .build();
    let taken = !repository.by_slugs(from_ref(&slug.0)).await?.is_empty();
    Ok(TenantSlugAvailability {
        available: !taken,
        suggestion: if taken {
            Some(suggest_slug(transaction, &slug.0, kind, batch).await?)
        } else {
            None
        },
    })
}

async fn claim_slug(
    transaction: &DatabaseTransaction,
    slug: &str,
    tenant: &str,
    kind: TenantKind,
    batch: u64,
) -> Result<(), TenantError> {
    if TenantSlugRepository::builder()
        .connection(transaction)
        .build()
        .claim(slug, tenant)
        .await?
        == 0
    {
        return Err(TenantError::SlugTaken {
            suggestion: suggest_slug(transaction, slug, kind, batch).await?,
        });
    }
    Ok(())
}

async fn suggest_slug(
    transaction: &DatabaseTransaction,
    slug: &str,
    kind: TenantKind,
    batch: u64,
) -> Result<String, TenantError> {
    let repository = TenantSlugRepository::builder()
        .connection(transaction)
        .build();
    let mut preferred = match kind {
        TenantKind::Org => Some(ORG_SUGGESTION_SUFFIX.to_owned()),
        TenantKind::Personal => None,
    };
    let mut start = 2_u64;
    loop {
        let end = start
            .checked_add(batch)
            .ok_or_else(|| anyhow::anyhow!("Tenant slug suggestions exhausted"))?;
        let candidates: Vec<_> = preferred
            .take()
            .into_iter()
            .chain((start..end).map(|number| format!("-{number}")))
            .map(|suffix| {
                let stem = &slug[..slug.len().min(TENANT_SLUG_MAX_BYTES - suffix.len())];
                format!("{}{suffix}", stem.trim_end_matches('-'))
            })
            .collect();
        let taken: HashSet<_> = repository
            .by_slugs(&candidates)
            .await?
            .into_iter()
            .map(|mapping| mapping.slug)
            .collect();
        if let Some(candidate) = candidates
            .into_iter()
            .find(|candidate| !taken.contains(candidate) && !is_reserved(candidate))
        {
            return Ok(candidate);
        }
        start = end;
    }
}

const ORG_SUGGESTION_SUFFIX: &str = "-hq";

/// Hold this lock through identity selection and person mutation, before taking person locks.
pub async fn lock_tenant_for_person_change(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<Tenant, TenantError> {
    let tenant = TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_person_change(id)
        .await?
        .ok_or(TenantError::NotFound)?
        .into();
    refuse_erased_tenant(transaction, id).await?;
    Ok(tenant)
}

/// Hold through commit when renaming a personal namespace before taking account-change locks.
pub async fn lock_tenant_for_rename(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<Tenant, TenantError> {
    let tenant = TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_person_change(id)
        .await?
        .ok_or(TenantError::NotFound)?
        .into();
    refuse_erased_tenant(transaction, id).await?;
    Ok(tenant)
}

/// Hold through commit when deleting a live tenant before taking account-change locks.
pub async fn lock_tenant_for_deletion(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<Tenant, TenantError> {
    Ok(TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(id)
        .await?
        .ok_or(TenantError::NotFound)?
        .into())
}

/// Takes the tenant lock for an archive, restore, hold or access-setting change before any child lock.
pub async fn lock_tenant_for_space_state(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<(), TenantError> {
    TenantRepository::builder()
        .connection(transaction)
        .build()
        // The state change must wait for tenant inserts, which can hold only KEY SHARE.
        .lock_by_id(id)
        .await?
        .ok_or(TenantError::NotFound)?;
    refuse_erased_tenant(transaction, id).await?;
    Ok(())
}

/// Refuses a missing or deleted tenant on the supplied read connection.
pub async fn require_live_tenant<C: ConnectionTrait>(
    connection: &C,
    id: &str,
) -> Result<(), TenantError> {
    TenantRepository::builder()
        .connection(connection)
        .build()
        .by_id(id)
        .await?
        .ok_or(TenantError::NotFound)?;
    refuse_erased_tenant(connection, id).await?;
    Ok(())
}

/// Hold through commit, before any child lock; creating a space takes `lock_for_person_change` instead.
pub async fn lock_tenant_for_write(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<(), TenantError> {
    TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_write(id)
        .await?
        .ok_or(TenantError::NotFound)?;
    refuse_erased_tenant(transaction, id).await?;
    Ok(())
}

pub(super) async fn lock_live_job_tenant(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
) -> Result<bool, TenantError> {
    match lock_tenant_for_write(transaction, &tenant.to_string()).await {
        Ok(()) => Ok(true),
        Err(TenantError::NotFound) => Ok(false),
        Err(error) => Err(error),
    }
}

fn creation_metadata(account: Option<Uuid>, kind: TenantKind) -> BTreeMap<String, Value> {
    let kind = match kind {
        TenantKind::Org => "org",
        TenantKind::Personal => "personal",
    };
    BTreeMap::from([
        (CREATOR_ACCOUNT_ID.into(), json!(account)),
        (TENANT_KIND.into(), json!(kind)),
    ])
}

async fn begin_tenant_write(
    write: &mut Write<'_>,
    caller: Option<&Caller>,
    operation: WriteOperation,
    subject: Option<WriteSubject<'_>>,
) -> Result<(), TenantError> {
    match caller {
        Some(caller) => Ok(write
            .begin_operation_on(caller, operation, CallTarget::None, subject)
            .await??),
        None => Ok(write.begin_server_operation()?),
    }
}

pub(crate) async fn refuse_erased_tenant<C: ConnectionTrait>(
    connection: &C,
    id: &str,
) -> Result<(), TenantError> {
    if !erased_tenants(connection, &[id.to_owned()])
        .await?
        .is_empty()
    {
        return Err(TenantError::NotFound);
    }
    Ok(())
}

async fn erased_tenants<C: ConnectionTrait>(
    connection: &C,
    ids: &[String],
) -> Result<HashSet<Uuid>, TenantError> {
    let scopes: Vec<_> = ids
        .iter()
        .filter_map(|id| id.parse().ok())
        .map(|id| Scope {
            kind: ScopeKind::Tenant,
            id,
        })
        .collect();
    Ok(covering_tombstones(connection, &scopes)
        .await
        .map_err(|error| TenantError::Internal(error.into()))?
        .into_iter()
        .map(|tombstone| tombstone.scope.id)
        .collect())
}

async fn delete_agent_activity(write: &Write<'_>, tenant: Uuid) -> Result<(), TenantError> {
    agent_activity::Entity::delete_many()
        .filter(agent_activity::Column::TenantId.eq(tenant))
        .exec(write.transaction())
        .await?;
    Ok(())
}
