use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use lorebay_core::{
    AccountCall, ActorChannel, Caller, SetupLinkSpace, SetupLinkSpaceOffer, Tenant,
    givable_setup_link_spaces, open_space_ids, tenants_by_id,
};
use lorebay_database::begin_read;
use lorebay_types::{Secret, sha256_hex};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::SetupLinkError;
use super::accept::joining_caller;
use super::confirm::confirm_is_live;
use super::spaces::{offers, open_offers, space_error};
use crate::domain::account_change::read_personal_slug;
use crate::domain::account_deletion::account_is_live_in;
use crate::domain::primary_key;
use crate::entity::{account, setup_link};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::setup_link::{CODE_LABEL, SetupLinkRepository};
use crate::repository::setup_link_confirm::SetupLinkConfirmRepository;
use crate::{AccountFeature, AuthState, OrgRole};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkView {
    pub id: Uuid,
    pub revision: i32,
    pub expires_at: DateTime<Utc>,
    pub names_address: bool,
    pub tenant: Tenant,
    pub role: OrgRole,
    /// Who gave it, or none for the server.
    #[builder(default = None)]
    pub issued_by: Option<Uuid>,
    /// The spaces an acceptance would add now, in the link's order, leaving out default Open
    /// spaces the host keeps from the reader (which accepting may still add).
    #[builder(default = Vec::new())]
    pub spaces: Vec<SetupLinkSpace>,
    /// Open choices on a read by code. For signed-in callers the joining role includes any
    /// default-offer ceiling and the person's role cap.
    #[builder(default = Vec::new())]
    pub open_spaces: Vec<SetupLinkSpace>,
    #[builder(default = false)]
    pub ended: bool,
    #[builder(default = false)]
    pub can_accept_without_code: bool,
    /// The account whose password the link sets, on a read by its code.
    #[builder(default = None)]
    pub account: Option<SetupLinkAccount>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkAccount {
    pub name: String,
    pub username: String,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SetupLinkAcceptanceMode {
    ConfirmLinkRequired,
    WithCode,
    WithoutCode,
}

pub(crate) async fn read_by_code(
    state: &AuthState,
    code: &Secret<String>,
    account: Option<Uuid>,
) -> Result<(SetupLinkView, Option<SetupLinkAcceptanceMode>), SetupLinkError> {
    let bootstrap_org = org_without_links(state)?;

    // One snapshot keeps concurrent tenant deletion from separating the link and tenant reads.
    let transaction = begin_read(state.database.connection())
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(account_id) = account {
        let call = AccountCall::builder()
            .account_id(account_id)
            .operation("get_setup_link_by_code")
            .channel(ActorChannel::Web)
            .build();
        state
            .library
            .allow_account_call(&transaction, &call)
            .await??;
    }
    if let Some(org) = bootstrap_org {
        let tenant = live_tenant(&transaction, org).await?;
        return Err(SetupLinkError::NotOffered { org: tenant.name });
    }

    let (link, acceptance, confirmed) =
        resolve_link_by_code(&transaction, state, code, account).await?;
    let tenant = live_tenant(&transaction, &link.tenant_id.to_string()).await?;
    let link_offers = if account.is_some() {
        offers(&link)?
    } else {
        Vec::new()
    };
    let (spaces, open_spaces) = read_link_spaces(
        state,
        &transaction,
        &link,
        (link_offers, account),
        if confirmed {
            LinkSpaceRead::OffersAndChoices
        } else {
            LinkSpaceRead::ChoicesOnly
        },
    )
    .await?;
    let named = named_account(&transaction, link.account_id).await?;
    transaction.commit().await.map_err(anyhow::Error::from)?;
    let mut view = view(link, tenant)?;
    (view.spaces, view.open_spaces) = (spaces, open_spaces);
    view.account = named;
    Ok((view, acceptance))
}

/// Returns the unused, unexpired IDs among `ids` in this live tenant.
pub async fn live_setup_link_ids_in(
    tx: &DatabaseTransaction,
    state: &AuthState,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, SetupLinkError> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    Ok(SetupLinkRepository { connection: tx }
        .live_ids(
            tenant,
            ids,
            DateTime::<Utc>::from(state.clock.now()).fixed_offset(),
        )
        .await?
        .into_iter()
        .collect())
}

async fn resolve_link_by_code(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    code: &Secret<String>,
    account: Option<Uuid>,
) -> Result<(setup_link::Model, Option<SetupLinkAcceptanceMode>, bool), SetupLinkError> {
    let hash = state
        .identity
        .hash_key
        .keyed_hash(CODE_LABEL, code.expose());
    let original = SetupLinkRepository::builder()
        .connection(transaction)
        .build()
        .by_code_hash(&hash)
        .await?;
    if let Some(link) = original {
        if link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now()) {
            return Err(SetupLinkError::Ended);
        }
        // A link that names an account adds no person, so it offers no acceptance.
        let acceptance = match account.filter(|_| link.account_id.is_none()) {
            Some(id) => Some(original_acceptance(transaction, state, &link, id).await?),
            None => None,
        };
        Ok((link, acceptance, false))
    } else {
        let account = account.ok_or(SetupLinkError::NotFound)?;
        let link = live_confirm_link(transaction, state, account, code).await?;
        Ok((link, Some(SetupLinkAcceptanceMode::WithCode), true))
    }
}

async fn named_account(
    transaction: &DatabaseTransaction,
    account_id: Option<Uuid>,
) -> Result<Option<SetupLinkAccount>, SetupLinkError> {
    let Some(account_id) = account_id else {
        return Ok(None);
    };
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(SetupLinkError::NotFound)?;
    let username = read_personal_slug(transaction, account.namespace_tenant_id).await?;
    let named = SetupLinkAccount::builder()
        .name(account.name)
        .username(username)
        .build();
    Ok(Some(named))
}

/// The server's one org, where its account store offers no setup links.
fn org_without_links(state: &AuthState) -> Result<Option<&str>, SetupLinkError> {
    let capabilities = state.identity.account_store.capabilities();
    if capabilities.features.contains(&AccountFeature::SetupLinks) {
        return Ok(None);
    }
    state
        .org_tenant
        .get()
        .map(Some)
        .ok_or(SetupLinkError::NotFound)
}

async fn original_acceptance(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    link: &setup_link::Model,
    account: Uuid,
) -> Result<SetupLinkAcceptanceMode, SetupLinkError> {
    if link.signed_up_account_id.is_some_and(|id| id != account) {
        return Err(SetupLinkError::NotFound);
    }
    if link.email_key.is_none() {
        return Ok(SetupLinkAcceptanceMode::WithCode);
    }
    let account = AccountRepository {
        connection: transaction,
    }
    .by_id(account)
    .await?
    .ok_or(SetupLinkError::NotFound)?;
    if matches_address(state, link, &account) {
        Ok(SetupLinkAcceptanceMode::WithoutCode)
    } else if link.signed_up_account_id.is_some() {
        Err(SetupLinkError::NotFound)
    } else {
        Ok(SetupLinkAcceptanceMode::ConfirmLinkRequired)
    }
}

pub(super) async fn live_tenant(
    transaction: &DatabaseTransaction,
    id: &str,
) -> Result<Tenant, SetupLinkError> {
    tenants_by_id(transaction, &[id.to_owned()])
        .await
        .map_err(anyhow::Error::from)?
        .remove(id)
        .ok_or(SetupLinkError::NotFound)
}

/// Reads only this tenant's link in the supplied snapshot; a Host authorizes disclosure.
pub async fn read_setup_link_in(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    tenant: Uuid,
    id: Uuid,
    account: Option<Uuid>,
) -> Result<SetupLinkView, SetupLinkError> {
    let org = live_tenant(transaction, &tenant.to_string()).await?;
    if !state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks)
    {
        return Err(SetupLinkError::NotOffered { org: org.name });
    }
    let (link, eligible) = SetupLinkRepository {
        connection: transaction,
    }
    .by_id_for_account(tenant, id, account)
    .await?
    .ok_or(SetupLinkError::NotFound)?;
    let ended =
        link.used_at.is_some() || link.expires_at <= DateTime::<Utc>::from(state.clock.now());
    let can_accept_without_code = !ended
        && eligible
        && state
            .identity
            .account_store
            .capabilities()
            .features
            .contains(&AccountFeature::EmailVerified);
    let spaces = if ended {
        Vec::new()
    } else {
        let (spaces, _) = read_link_spaces(
            state,
            transaction,
            &link,
            (offers(&link)?, account),
            LinkSpaceRead::OffersOnly,
        )
        .await?;
        spaces
    };
    let mut view = view(link, org)?;
    view.spaces = spaces;
    view.ended = ended;
    view.can_accept_without_code = can_accept_without_code;
    Ok(view)
}

/// Reads a live confirm for this tenant and account; a Host authorizes disclosure.
pub async fn read_setup_link_by_confirm_code_in(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    tenant: Uuid,
    account: Uuid,
    code: &Secret<String>,
) -> Result<SetupLinkView, SetupLinkError> {
    let link = live_confirm_link(transaction, state, account, code).await?;
    if link.tenant_id != tenant {
        return Err(SetupLinkError::NotFound);
    }
    let view = read_setup_link_in(transaction, state, tenant, link.id, Some(account)).await?;
    if view.ended {
        return Err(SetupLinkError::NotFound);
    }
    Ok(view)
}

async fn live_confirm_link(
    tx: &DatabaseTransaction,
    state: &AuthState,
    account: Uuid,
    code: &Secret<String>,
) -> Result<setup_link::Model, SetupLinkError> {
    let hash = sha256_hex(code.expose());
    let (confirm, link) = SetupLinkConfirmRepository { connection: tx }
        .by_code_hash(account, &hash)
        .await?
        .ok_or(SetupLinkError::NotFound)?;
    if !confirm_is_live(&confirm, &link, DateTime::<Utc>::from(state.clock.now()))
        || !account_is_live_in(tx, account).await?
    {
        return Err(SetupLinkError::NotFound);
    }
    Ok(link)
}

#[derive(Clone, Copy)]
enum LinkSpaceRead {
    ChoicesOnly,
    OffersAndChoices,
    OffersOnly,
}

async fn read_link_spaces(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    link: &setup_link::Model,
    (link_offers, account): (Vec<SetupLinkSpaceOffer>, Option<Uuid>),
    mode: LinkSpaceRead,
) -> Result<(Vec<SetupLinkSpace>, Vec<SetupLinkSpace>), SetupLinkError> {
    let needs_choices = !matches!(mode, LinkSpaceRead::OffersOnly) && link.account_id.is_none();
    let needs_open = needs_choices || link_offers.iter().any(|offer| offer.given_by.is_none());
    let (joiner, sees_open) = if link_offers.is_empty() && !needs_choices {
        (None, true)
    } else {
        joiner_visibility(state, transaction, link, (account, needs_open)).await?
    };
    let mut choice_offers = if needs_choices && sees_open {
        open_offers(
            open_space_ids(transaction, link.tenant_id)
                .await
                .map_err(anyhow::Error::from)?,
        )
    } else {
        Vec::new()
    };
    if account.is_some() {
        let ceilings: HashMap<_, _> = link_offers
            .iter()
            .filter(|offer| offer.given_by.is_none())
            .filter_map(|offer| Some((offer.space_id, offer.ceiling?)))
            .collect();
        for choice in &mut choice_offers {
            choice.ceiling = ceilings.get(&choice.space_id).copied();
        }
    }
    // Only the confirmation code authorizes disclosure of the link's own offers.
    let offered: Vec<_> = link_offers
        .into_iter()
        .filter(|offer| {
            !matches!(mode, LinkSpaceRead::ChoicesOnly) && (sees_open || offer.given_by.is_some())
        })
        .collect();
    let ctx = (state, transaction, link.tenant_id, joiner.as_ref());
    Ok((
        project_offers(ctx, &offered).await?,
        project_offers(ctx, &choice_offers).await?,
    ))
}

async fn project_offers(
    (state, transaction, tenant_id, joiner): (
        &AuthState,
        &DatabaseTransaction,
        Uuid,
        Option<&Caller>,
    ),
    offers: &[SetupLinkSpaceOffer],
) -> Result<Vec<SetupLinkSpace>, SetupLinkError> {
    givable_setup_link_spaces(&state.library, transaction, tenant_id, offers, joiner)
        .await
        .map_err(space_error)
}

async fn joiner_visibility(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    link: &setup_link::Model,
    (account, needs_open): (Option<Uuid>, bool),
) -> Result<(Option<Caller>, bool), SetupLinkError> {
    let Some(account_id) = account else {
        return Ok((None, true));
    };
    let repo = AccountPersonRepository {
        connection: transaction,
    };
    let linked = repo
        .by_account_and_tenant(account_id, link.tenant_id)
        .await?;
    let person = linked
        .as_ref()
        .map_or_else(primary_key, |row| row.person_id);
    let joiner = joining_caller(person, link.tenant_id.to_string(), ActorChannel::Web);
    let sees_open = if needs_open {
        let mut policy_caller = joiner.clone();
        policy_caller.account_id = Some(account_id.to_string());
        if linked.is_some() {
            policy_caller.org_role = repo
                .active_roles(link.tenant_id, Some(person), None)
                .await?
                .into_iter()
                .next()
                .and_then(|row| row.role)
                .as_deref()
                .and_then(OrgRole::parse);
        }
        state
            .library
            .sees_open_spaces(transaction, &policy_caller)
            .await?
    } else {
        true
    };
    Ok((Some(joiner), sees_open))
}

fn view(link: setup_link::Model, org: Tenant) -> Result<SetupLinkView, SetupLinkError> {
    Ok(SetupLinkView::builder()
        .id(link.id)
        .revision(link.revision)
        .expires_at(link.expires_at.to_utc())
        .names_address(link.email.is_some())
        .tenant(org)
        .role(OrgRole::parse(&link.role).ok_or_else(|| anyhow::anyhow!("invalid setup-link role"))?)
        .issued_by(link.issued_by)
        .build())
}

pub(super) fn matches_address(
    state: &AuthState,
    link: &setup_link::Model,
    account: &account::Model,
) -> bool {
    state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::EmailVerified)
        && account.email_verified_at.is_some()
        && link.email_key.is_some()
        && link.email_key == account.email_key
}
