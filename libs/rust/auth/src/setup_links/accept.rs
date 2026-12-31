use std::collections::{BTreeSet, HashSet};

use anyhow::anyhow;
use aws_lc_rs::constant_time::verify_slices_are_equal;
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use lorebay_core::{
    ActorChannel, Caller, CallerError, Person, PersonAddOffer, PersonAddVia, PersonDetails,
    PersonError, Preview, SetupLinkSpace, SetupLinkSpaceOffer, SetupLinkSpacesAdded, SpaceRole,
    TenantError, TenantKind, Write, WriteAsk, WriteOperation, WriteOutcome, WriteSubject,
    add_setup_link_and_further_spaces_in, add_setup_link_spaces_in, held_setup_link_spaces,
    lock_tenant_for_person_change, open_space_ids, person_by_id, resolve_tenant,
};
use lorebay_database::begin_read;
use lorebay_http::{
    FreshRun, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest,
    RouteCall,
};
use lorebay_types::{Reference, Secret, sha256_hex};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::confirm::confirm_is_live;
use super::spaces::{accepted_spaces_in, offers, open_offers, space_error};
use super::{SetupLinkAcceptance, SetupLinkError, SetupLinkUsed};
use crate::domain::access::{AccessError, tenant_kind};
use crate::domain::account::{OrgJoin, add_linked_person};
use crate::domain::account_change::read_personal_slug;
use crate::domain::account_deletion::refuse_inactive_account;
use crate::domain::people_admin::{ClaimedWrite, PeopleError, begin_and_claim, rollback};
use crate::domain::primary_key;
use crate::domain::sign_up::unconfirmed;
use crate::domain::stored::require_stored_id;
use crate::domain::write::{PreparedWrite, finish_write};
use crate::entity::{account, account_person, setup_link, setup_link_confirm};
use crate::repository::{
    account::AccountRepository,
    account_person::AccountPersonRepository,
    setup_link::{CODE_LABEL, SetupLinkRepository},
    setup_link_confirm::SetupLinkConfirmRepository,
};
use crate::{AccountFeature, AuthState, OrgRole};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Acceptance {
    pub(crate) link: Uuid,
    pub(crate) code: Option<Secret<String>>,
    pub(crate) revision: i32,
    pub(crate) key: Option<IdempotencyKey>,
    pub(crate) spaces: AcceptanceSpaces,
}

#[derive(Clone, Debug)]
pub(crate) enum AcceptanceSpaces {
    Chosen(BTreeSet<Uuid>),
    Further {
        ids: Vec<Uuid>,
        ceiling: Option<SpaceRole>,
    },
}

impl From<BTreeSet<Uuid>> for AcceptanceSpaces {
    fn from(ids: BTreeSet<Uuid>) -> Self {
        Self::Chosen(ids)
    }
}

#[derive(Clone, Debug)]
pub enum SetupLinkJoined {
    Added(Person),
    AlreadyIn(Person),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkAccepted {
    pub joined: SetupLinkJoined,
    pub org: String,
    pub role: Option<String>,
    /// The link's spaces the person is now in, in the link's order, then the other chosen ones.
    #[builder(default = Vec::new())]
    pub spaces: Vec<SetupLinkSpace>,
    /// Whether an offered space could not be given at Host acceptance.
    #[builder(default = false)]
    pub space_unavailable: bool,
}

impl SetupLinkJoined {
    pub(crate) const fn status(&self) -> StatusCode {
        match self {
            Self::Added(_) => StatusCode::CREATED,
            Self::AlreadyIn(_) => StatusCode::OK,
        }
    }

    fn person(&self) -> &Person {
        match self {
            Self::Added(person) | Self::AlreadyIn(person) => person,
        }
    }
}

impl From<DbErr> for SetupLinkError {
    fn from(error: DbErr) -> Self {
        Self::Internal(error.into())
    }
}

/// Previews the verified setup offer in the supplied read snapshot.
/// An active member needs no allowance. The caller owns the transaction.
pub async fn preview_add_person(
    state: &AuthState,
    tx: &DatabaseTransaction,
    request: &SetupLinkAcceptance,
) -> Result<Preview, SetupLinkError> {
    let context = read_context_in(state, tx, request).await?;
    state
        .library
        .check_person_add_policy(tx, &context.caller, context.origin)
        .await??;
    let account = AccountRepository { connection: tx }
        .by_id(request.account_id)
        .await?;
    check_account_deletion(tx, request.account_id).await?;
    let account = account.ok_or(SetupLinkError::NotFound)?;
    if unconfirmed(&account) {
        return Err(SetupLinkError::NotFound);
    }
    let link = SetupLinkRepository { connection: tx }
        .by_id(request.link)
        .await?
        .filter(|link| link.tenant_id == request.tenant_id)
        .ok_or(SetupLinkError::NotFound)?;
    let proof = acceptance_proof(
        tx,
        state,
        &link,
        (request.code.as_ref(), ProofAccess::Read),
        &account,
    )
    .await?;
    check_offer(
        &link,
        request.revision,
        proof.as_ref(),
        DateTime::<Utc>::from(state.clock.now()),
    )?;
    if let Some(link) = account_link(tx, request.account_id, request.tenant_id).await? {
        let person = existing_person(tx, &context, &link).await?;
        if person.removed_at.is_none() {
            return Ok(Preview::default());
        }
    }
    let ask = WriteAsk {
        operation: WriteOperation::AddPerson,
        caller: Some(&context.caller),
        space_id: None,
        subject: Some(WriteSubject::AddPerson(verified_offer(&context, &link)?)),
    };
    Ok(state.library.preview_entitlements(tx, &ask).await?)
}

pub(crate) async fn accept_setup_link(
    state: &AuthState,
    account_id: Uuid,
    namespace: &str,
    acceptance: Acceptance,
) -> Result<SetupLinkAccepted, SetupLinkError> {
    let context = read_context(state, account_id, namespace, &acceptance).await?;
    let keyed = acceptance
        .key
        .map(|key| keyed_acceptance(state, &context, &acceptance, key))
        .transpose()?;
    let (transaction, claimed) = begin_and_claim(state, keyed.as_ref())
        .await
        .map_err(|error| match error {
            PeopleError::Database(error) => error.into(),
            PeopleError::Idempotency(error) => SetupLinkError::Idempotency(error),
            error => SetupLinkError::Internal(error.into()),
        })?;
    match claimed {
        ClaimedWrite::Fresh(run) => {
            accept_fresh(state, transaction, &context, &acceptance, run).await
        }
        ClaimedWrite::Recorded(outcome) => {
            replay(state, transaction, &context, &acceptance, outcome).await
        }
    }
}

const ACCEPT_ROUTE: &str = "/v1/namespaces/{namespace}/people";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AcceptanceContext {
    account_id: Uuid,
    tenant_id: Uuid,
    caller: Caller,
    origin: PersonAddVia,
}

#[derive(Debug, Error)]
enum AcceptanceExit {
    #[error("No Core operation was needed")]
    NoCoreOperation(Box<SetupLinkAccepted>),
    #[error(transparent)]
    Refused(#[from] SetupLinkError),
}

impl From<anyhow::Error> for AcceptanceExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Refused(error.into())
    }
}

async fn read_context(
    state: &AuthState,
    account_id: Uuid,
    namespace: &str,
    acceptance: &Acceptance,
) -> Result<AcceptanceContext, SetupLinkError> {
    let transaction = begin_read(state.database.connection()).await?;
    let tenant = resolve_tenant(&transaction, namespace)
        .await
        .map_err(tenant_error)?;
    let tenant_id = require_stored_id(&tenant.id)?;
    // By ID, a namespace answers an outsider as a missing one does.
    if matches!(Reference::parse(namespace), Reference::Id(_)) {
        check_named_by_id(state, &transaction, (account_id, tenant_id), acceptance).await?;
    }
    let request = SetupLinkAcceptance::builder()
        .account_id(account_id)
        .tenant_id(tenant_id)
        .link(acceptance.link)
        .revision(acceptance.revision)
        .code(acceptance.code.clone())
        .channel(ActorChannel::Web)
        .build();
    let context = read_context_in(state, &transaction, &request).await?;
    transaction.commit().await?;
    Ok(context)
}

/// Passes a current person of the namespace, or a caller with proof of a live link they send.
async fn check_named_by_id(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (account_id, tenant_id): (Uuid, Uuid),
    acceptance: &Acceptance,
) -> Result<(), SetupLinkError> {
    if let Some(own) = account_link(transaction, account_id, tenant_id).await?
        && person_by_id(
            transaction,
            &tenant_id.to_string(),
            &own.person_id.to_string(),
        )
        .await
        .map_err(tenant_error)?
        .is_some_and(|person| person.removed_at.is_none())
    {
        return Ok(());
    }
    let link = SetupLinkRepository {
        connection: transaction,
    }
    .by_id(acceptance.link)
    .await?
    .filter(|link| link.tenant_id == tenant_id)
    .ok_or(SetupLinkError::NotFound)?;
    let account = AccountRepository {
        connection: transaction,
    }
    .by_id(account_id)
    .await?
    .ok_or(SetupLinkError::NotFound)?;
    let proof = (acceptance.code.as_ref(), ProofAccess::Read);
    let confirm = acceptance_proof(transaction, state, &link, proof, &account).await?;
    let now = DateTime::<Utc>::from(state.clock.now());
    match check_offer(&link, acceptance.revision, confirm.as_ref(), now) {
        // An older revision of a live link goes on to answer that the link changed.
        Err(SetupLinkError::Changed) => Ok(()),
        Err(SetupLinkError::Ended) => Err(SetupLinkError::NotFound),
        checked => checked,
    }
}

pub(super) async fn read_context_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    request: &SetupLinkAcceptance,
) -> Result<AcceptanceContext, SetupLinkError> {
    let tenant = super::read::live_tenant(transaction, &request.tenant_id.to_string()).await?;
    let link = account_link(transaction, request.account_id, request.tenant_id).await?;
    if tenant_kind(transaction, &tenant.id).await? == TenantKind::Personal {
        // A stranger must not learn a person's name from their username.
        return Err(match link {
            Some(_) => SetupLinkError::PersonalNamespace { name: tenant.name },
            None => SetupLinkError::NotFound,
        });
    }
    if !state
        .identity
        .account_store
        .capabilities()
        .features
        .contains(&AccountFeature::SetupLinks)
    {
        return Err(SetupLinkError::NotOffered { org: tenant.name });
    }
    let person_id = link.map_or_else(primary_key, |link| link.person_id);
    Ok(AcceptanceContext {
        account_id: request.account_id,
        tenant_id: request.tenant_id,
        origin: PersonAddVia::SetupLink {
            id: request.link,
            revision: request.revision,
        },
        caller: joining_caller(person_id, tenant.id, request.channel),
    })
}

/// The caller an acceptance acts as: the account's person, or the one it is about to become.
pub(super) fn joining_caller(person: Uuid, tenant: String, channel: ActorChannel) -> Caller {
    Caller {
        token: None,
        sign_in_device: None,
        account_id: None,
        org_role: None,
        person_id: person.to_string(),
        person_sign_in_id: None,
        agent: None,
        agent_sign_in_id: None,
        agent_session_key: None,
        tenant_id: tenant,
        tenant_kind: TenantKind::Org,
        channel: Some(channel),
    }
}

fn keyed_acceptance(
    state: &AuthState,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
    key: IdempotencyKey,
) -> Result<KeyedWrite, SetupLinkError> {
    let call = RouteCall::builder()
        .method(Method::POST.as_str())
        .route(ACCEPT_ROUTE)
        .tenant_id(Some(context.tenant_id))
        .object_ids(vec![context.tenant_id, acceptance.link])
        .build();
    let AcceptanceSpaces::Chosen(chosen) = &acceptance.spaces else {
        return Err(anyhow!("setup-link idempotency requires person-chosen spaces").into());
    };
    // The code is a secret, so only the chosen spaces are digested.
    let digest = RequestDigest::of(&call, chosen).map_err(anyhow::Error::from)?;
    Ok(KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(context.account_id))
        .key(key)
        .call(call)
        .digest(digest)
        .received_at(state.clock.now())
        .build())
}

async fn accept_fresh(
    state: &AuthState,
    transaction: DatabaseTransaction,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
    fresh: Option<FreshRun>,
) -> Result<SetupLinkAccepted, SetupLinkError> {
    let result = async {
        let prepared =
            PreparedWrite::from(accept_in(state, &transaction, context, acceptance).await?);
        if let Some(run) = fresh {
            let joined = &prepared.value.joined;
            let outcome = RecordedOutcome::builder()
                .status(joined.status().as_u16())
                .result_ids(vec![require_stored_id(&joined.person().id)?])
                .build();
            run.record(&transaction, &outcome).await?;
        }
        Ok(prepared)
    }
    .await;
    finish_write(&state.library, transaction, result, "setup link acceptance").await
}

pub(super) async fn accept_in(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
) -> Result<WriteOutcome<SetupLinkAccepted>, SetupLinkError> {
    state
        .library
        .run_write_in_transaction(transaction, async |write| {
            apply_acceptance(write, state, context, acceptance).await
        })
        .await
}

async fn apply_acceptance(
    write: &mut Write<'_>,
    state: &AuthState,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
) -> Result<SetupLinkAccepted, SetupLinkError> {
    authorize(write, &context.caller, context.origin).await?;
    let account = lock_account(write.transaction(), context.account_id).await?;
    let tenant = lock_tenant_for_person_change(write.transaction(), &context.caller.tenant_id)
        .await
        .map_err(tenant_error)?;
    let link = lock_setup_link(write.transaction(), context.tenant_id, acceptance.link).await?;
    let confirm = acceptance_proof(
        write.transaction(),
        state,
        &link,
        (acceptance.code.as_ref(), ProofAccess::Lock),
        &account,
    )
    .await?;
    let now = DateTime::<Utc>::from(state.clock.now());
    check_offer(&link, acceptance.revision, confirm.as_ref(), now)?;
    let chosen = match &acceptance.spaces {
        AcceptanceSpaces::Chosen(ids) => {
            chosen_offers(write.transaction(), context.tenant_id, ids).await?
        }
        AcceptanceSpaces::Further { .. } => Vec::new(),
    };
    let (joined, role) = join_person(write, context, account, &link).await?;
    let result =
        add_acceptance_spaces(write, offers(&link)?, chosen, &acceptance.spaces, &joined).await?;
    use_offer(write.transaction(), link, confirm, now).await?;
    notify_used(write.transaction(), state, context, &joined, &result.added).await?;
    let person = require_stored_id(&joined.person().id)?;
    let spaces = answered_spaces(
        write.transaction(),
        context,
        acceptance,
        person,
        &result.added,
    )
    .await?;
    let is_added = matches!(&joined, SetupLinkJoined::Added(_));
    let accepted = SetupLinkAccepted::builder()
        .joined(joined)
        .org(tenant.name)
        .role(role)
        .spaces(spaces)
        .space_unavailable(result.space_unavailable)
        .build();
    if !is_added {
        write.finish_without_record();
    }
    Ok(accepted)
}

async fn add_acceptance_spaces(
    write: &mut Write<'_>,
    mut offered: Vec<SetupLinkSpaceOffer>,
    chosen: Vec<SetupLinkSpaceOffer>,
    selection: &AcceptanceSpaces,
    joined: &SetupLinkJoined,
) -> Result<SetupLinkSpacesAdded, SetupLinkError> {
    match selection {
        AcceptanceSpaces::Chosen(_) => {
            offered.extend(chosen);
            let added = add_setup_link_spaces_in(write, &offered)
                .await
                .map_err(space_error)?;
            Ok(SetupLinkSpacesAdded::builder().added(added).build())
        }
        AcceptanceSpaces::Further { ids, ceiling } => {
            let further = match joined {
                SetupLinkJoined::Added(_) => ids.as_slice(),
                SetupLinkJoined::AlreadyIn(_) => &[],
            };
            add_setup_link_and_further_spaces_in(write, &offered, further, *ceiling)
                .await
                .map_err(space_error)
        }
    }
}

async fn notify_used(
    transaction: &DatabaseTransaction,
    state: &AuthState,
    context: &AcceptanceContext,
    joined: &SetupLinkJoined,
    added: &[Uuid],
) -> Result<(), SetupLinkError> {
    if let Some(callback) = &state.identity.setup_link_used {
        let PersonAddVia::SetupLink { id, .. } = context.origin else {
            return Err(anyhow!("invalid setup-link acceptance origin").into());
        };
        let used = SetupLinkUsed::builder()
            .tenant_id(context.tenant_id)
            .link(id)
            .account_id(context.account_id)
            .joined(joined)
            .spaces(added)
            .build();
        callback.setup_link_used(transaction, &used).await?;
    }
    Ok(())
}

/// The offers of the chosen spaces, each of which must be one of the tenant's Open spaces.
async fn chosen_offers(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    chosen: &BTreeSet<Uuid>,
) -> Result<Vec<SetupLinkSpaceOffer>, SetupLinkError> {
    if chosen.is_empty() {
        return Ok(Vec::new());
    }
    let open: HashSet<_> = open_space_ids(transaction, tenant)
        .await?
        .into_iter()
        .collect();
    if !chosen.iter().all(|space| open.contains(space)) {
        return Err(SetupLinkError::NotFound);
    }
    Ok(open_offers(chosen.iter().copied()))
}

/// The link's spaces the person is in, then the chosen ones not among them.
async fn answered_spaces(
    transaction: &DatabaseTransaction,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
    person: Uuid,
    added: &[Uuid],
) -> Result<Vec<SetupLinkSpace>, SetupLinkError> {
    let tenant = context.tenant_id;
    let mut spaces = accepted_spaces_in(transaction, tenant, acceptance.link, person).await?;
    let ids = match &acceptance.spaces {
        AcceptanceSpaces::Chosen(ids) => ids.iter().copied().collect(),
        AcceptanceSpaces::Further { .. } => added.to_vec(),
    };
    let rest = ids
        .into_iter()
        .filter(|id| spaces.iter().all(|space| space.id != *id));
    let chosen = held_setup_link_spaces(transaction, tenant, &open_offers(rest), person)
        .await
        .map_err(anyhow::Error::from)?;
    spaces.extend(chosen);
    Ok(spaces)
}

async fn authorize(
    write: &mut Write<'_>,
    caller: &Caller,
    origin: PersonAddVia,
) -> Result<(), SetupLinkError> {
    write.ask_person_add_policy(caller, origin).await??;
    Ok(())
}

pub(super) async fn lock_account(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<account::Model, SetupLinkError> {
    let account = AccountRepository {
        connection: transaction,
    }
    .lock_for_no_key_update(account_id)
    .await?;
    check_account_deletion(transaction, account_id).await?;
    account
        .filter(|account| !unconfirmed(account))
        .ok_or(SetupLinkError::NotFound)
}

async fn check_account_deletion(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
) -> Result<(), SetupLinkError> {
    refuse_inactive_account(transaction, account_id)
        .await
        .map_err(|error| match error {
            AccessError::AccountDeleted => SetupLinkError::AccountDeleted,
            AccessError::AccountStopped => SetupLinkError::AccountStopped,
            error => SetupLinkError::Internal(error.into()),
        })
}

async fn lock_setup_link(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    link_id: Uuid,
) -> Result<setup_link::Model, SetupLinkError> {
    SetupLinkRepository {
        connection: transaction,
    }
    .lock_in_tenant(tenant_id, link_id)
    .await?
    .ok_or(SetupLinkError::NotFound)
}

enum ProofAccess {
    Lock,
    Read,
}

async fn acceptance_proof(
    tx: &DatabaseTransaction,
    state: &AuthState,
    link: &setup_link::Model,
    (code, access): (Option<&Secret<String>>, ProofAccess),
    account: &account::Model,
) -> Result<Option<setup_link_confirm::Model>, SetupLinkError> {
    // A link that names an account sets its password and adds no person.
    if link.account_id.is_some() || link.signed_up_account_id.is_some_and(|id| id != account.id) {
        return Err(SetupLinkError::NotFound);
    }
    let original_code = code.is_some_and(|code| {
        let hash = state
            .identity
            .hash_key
            .keyed_hash(CODE_LABEL, code.expose());
        verify_slices_are_equal(hash.as_bytes(), link.code_hash.as_bytes()).is_ok()
    });
    let original_offer = if link.email_key.is_some() {
        (code.is_none() || original_code) && super::read::matches_address(state, link, account)
    } else {
        original_code
    };
    if original_offer {
        return Ok(None);
    }
    let code = code.ok_or(SetupLinkError::NotFound)?;
    let hash = sha256_hex(code.expose());
    let confirms = SetupLinkConfirmRepository { connection: tx };
    let confirm = match access {
        ProofAccess::Lock => {
            confirms
                .lock_for_acceptance(link.tenant_id, link.id, account.id, &hash)
                .await?
        }
        ProofAccess::Read => confirms
            .by_code_hash(account.id, &hash)
            .await?
            .map(|(confirm, _)| confirm)
            .filter(|confirm| {
                confirm.tenant_id == link.tenant_id && confirm.setup_link_id == link.id
            }),
    }
    .filter(|row| verify_slices_are_equal(hash.as_bytes(), row.code_hash.as_bytes()).is_ok())
    .ok_or(SetupLinkError::NotFound)?;
    Ok(Some(confirm))
}

fn check_offer(
    link: &setup_link::Model,
    revision: i32,
    confirm: Option<&setup_link_confirm::Model>,
    now: DateTime<Utc>,
) -> Result<(), SetupLinkError> {
    if let Some(confirm) = confirm {
        if !confirm_is_live(confirm, link, now) {
            return Err(SetupLinkError::NotFound);
        }
    } else if link.used_at.is_some() || link.expires_at <= now {
        return Err(SetupLinkError::Ended);
    }
    if revision < link.revision {
        return Err(SetupLinkError::Changed);
    }
    if revision > link.revision {
        return Err(SetupLinkError::NotFound);
    }
    Ok(())
}

async fn account_link(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    tenant_id: Uuid,
) -> Result<Option<account_person::Model>, DbErr> {
    AccountPersonRepository {
        connection: transaction,
    }
    .by_account_and_tenant(account_id, tenant_id)
    .await
}

async fn join_person(
    write: &mut Write<'_>,
    context: &AcceptanceContext,
    account: account::Model,
    link: &setup_link::Model,
) -> Result<(SetupLinkJoined, Option<String>), SetupLinkError> {
    let person_id = require_stored_id(context.caller.person_id())?;
    let existing = AccountPersonRepository {
        connection: write.transaction(),
    }
    .lock_no_key_update(account.id, context.tenant_id)
    .await?;
    let name = if let Some(existing) = &existing {
        let person = existing_person(write.transaction(), context, existing).await?;
        if person.removed_at.is_none() {
            return Ok((SetupLinkJoined::AlreadyIn(person), existing.role.clone()));
        }
        person.name
    } else {
        account.name
    };
    let username = read_personal_slug(write.transaction(), account.namespace_tenant_id).await?;
    let offer = verified_offer(context, link)?;
    let role = offer.role;
    let join = OrgJoin::builder()
        .account_id(account.id)
        .tenant_id(context.caller.tenant_id.as_str())
        .person_id(person_id)
        .details(PersonDetails::new(username, name)?)
        .new_link_role(role)
        .setup_offer(Some(offer))
        .caller(Some(&context.caller))
        .has_link(existing.is_some())
        .build();
    let person = add_linked_person(write, &join)
        .await
        .map_err(|error| person_error(error.into()))?;
    if existing.is_some() {
        AccountPersonRepository {
            connection: write.transaction(),
        }
        .set_role(account.id, context.tenant_id, role.as_str())
        .await?;
    }
    Ok((
        SetupLinkJoined::Added(person),
        Some(role.as_str().to_owned()),
    ))
}

async fn existing_person(
    tx: &DatabaseTransaction,
    context: &AcceptanceContext,
    link: &account_person::Model,
) -> Result<Person, SetupLinkError> {
    // The caller policy ruled on this person before the account link was locked.
    if link.person_id.to_string() != context.caller.person_id {
        return Err(SetupLinkError::Changed);
    }
    person_by_id(tx, &context.caller.tenant_id, context.caller.person_id())
        .await
        .map_err(tenant_error)?
        .ok_or_else(|| anyhow!("missing linked org person").into())
}

fn verified_offer(
    context: &AcceptanceContext,
    link: &setup_link::Model,
) -> Result<PersonAddOffer, SetupLinkError> {
    Ok(PersonAddOffer {
        account: context.account_id,
        role: OrgRole::parse(&link.role).ok_or_else(|| anyhow!("invalid setup-link role"))?,
        via: context.origin,
    })
}

/// Marks the link used, and the confirm link that proved it.
async fn use_offer(
    transaction: &DatabaseTransaction,
    link: setup_link::Model,
    confirm: Option<setup_link_confirm::Model>,
    now: DateTime<Utc>,
) -> Result<(), SetupLinkError> {
    use_link(transaction, link, now).await?;
    if let Some(confirm) = confirm {
        let mut confirm = confirm.into_active_model();
        confirm.used_at = Set(Some(now.fixed_offset()));
        confirm.updated_at = Set(now.fixed_offset());
        SetupLinkConfirmRepository {
            connection: transaction,
        }
        .update(confirm)
        .await?;
    }
    Ok(())
}

async fn use_link(
    transaction: &DatabaseTransaction,
    link: setup_link::Model,
    now: DateTime<Utc>,
) -> Result<(), SetupLinkError> {
    let mut link = link.into_active_model();
    link.used_at = Set(Some(now.fixed_offset()));
    link.updated_at = Set(now.fixed_offset());
    SetupLinkRepository {
        connection: transaction,
    }
    .update(link)
    .await?;
    Ok(())
}

async fn replay(
    state: &AuthState,
    transaction: DatabaseTransaction,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
    outcome: RecordedOutcome,
) -> Result<SetupLinkAccepted, SetupLinkError> {
    let result = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            let accepted = authorize_replay(write, context, acceptance, outcome).await?;
            Err::<(), _>(AcceptanceExit::NoCoreOperation(Box::new(accepted)))
        })
        .await;
    rollback(transaction, "setup link replay").await;
    match result {
        Err(AcceptanceExit::NoCoreOperation(accepted)) => Ok(*accepted),
        Err(AcceptanceExit::Refused(error)) => Err(error),
        Ok(_) => Err(anyhow!("replay must exit without committing").into()),
    }
}

async fn authorize_replay(
    write: &mut Write<'_>,
    context: &AcceptanceContext,
    acceptance: &Acceptance,
    outcome: RecordedOutcome,
) -> Result<SetupLinkAccepted, SetupLinkError> {
    let [person_id] = outcome.result_ids.as_slice() else {
        return Err(anyhow!("invalid setup-link replay result IDs").into());
    };
    let caller = Caller {
        person_id: person_id.to_string(),
        ..context.caller.clone()
    };
    authorize(write, &caller, context.origin).await?;
    let transaction = write.transaction();
    lock_account(transaction, context.account_id).await?;
    // The tenant lock keeps people changes from splitting the role and person reads.
    let tenant = lock_tenant_for_person_change(transaction, &caller.tenant_id)
        .await
        .map_err(tenant_error)?;
    let link = account_link(transaction, context.account_id, context.tenant_id)
        .await?
        .filter(|link| link.person_id == *person_id)
        .ok_or(SetupLinkError::NotFound)?;
    let person = person_by_id(transaction, &caller.tenant_id, caller.person_id())
        .await
        .map_err(tenant_error)?
        .filter(|person| person.removed_at.is_none())
        .ok_or(SetupLinkError::NotFound)?;
    let joined = match StatusCode::from_u16(outcome.status) {
        Ok(StatusCode::CREATED) => SetupLinkJoined::Added(person),
        Ok(StatusCode::OK) => SetupLinkJoined::AlreadyIn(person),
        _ => return Err(anyhow!("invalid setup-link replay status").into()),
    };
    let spaces = answered_spaces(transaction, context, acceptance, *person_id, &[]).await?;
    Ok(SetupLinkAccepted::builder()
        .joined(joined)
        .org(tenant.name)
        .role(link.role)
        .spaces(spaces)
        .build())
}

fn tenant_error(error: TenantError) -> SetupLinkError {
    match error {
        TenantError::NotFound => SetupLinkError::NotFound,
        TenantError::Caller(error) => error.into(),
        error => SetupLinkError::Internal(error.into()),
    }
}

fn person_error(error: anyhow::Error) -> SetupLinkError {
    match error.downcast::<PersonError>() {
        Ok(PersonError::Caller(error)) => error.into(),
        Ok(error) => error.into(),
        Err(error) => match error.downcast::<CallerError>() {
            Ok(error) => error.into(),
            Err(error) => error.into(),
        },
    }
}
