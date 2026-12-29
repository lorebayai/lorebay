use std::sync::Arc;

use anyhow::Context;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ApprovalValue, CallTarget, Caller, ControlOperation, ControlRequest, LibraryState, OrgRole,
    OwnSubject, PersonAddOffer, PersonAddVia, PersonRequestEntry, PersonRequestError, ResolveAsk,
    ResolvedAsk, Settings, Tenant, TenantKind, TenantSlug, TextSanitizer, Verdict, Write,
    WriteOperation, WriteSubject, change_holds, lock_tenant_for_person_change, person_by_id,
    resolve_tenant,
};
use lorebay_http::validation_failed;
use lorebay_types::{Clock, Parts};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::account::OrgJoinMode;
use super::account_change::read_personal_slug;
use super::control_operations::gone;
use super::person_add::{
    PersonAddError, ResolvedTarget, check_add_fields, check_add_server, commit_unfinished_account,
    current_slug_account, is_deleting, resolve_by_username, resolve_target,
};
use super::primary_key;
use super::sign_up::unconfirmed;
use super::stored::require_stored_id;
use crate::hosted::{OrgTargetJoin, join_org_target, lock_add_accounts};
use crate::problem::agent_only;
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::{AccountStore, PeopleSource};

/// The approval that adds a person to the organization, assembled before the library is opened.
pub fn add_person_control_operation(parts: &Parts) -> anyhow::Result<Arc<dyn ControlOperation>> {
    Ok(Arc::new(AddPersonOperation {
        account_store: parts
            .get::<Arc<dyn AccountStore>>()
            .context("missing AccountStore")?,
        clock: parts.get::<Arc<dyn Clock>>().context("missing Clock")?,
        people_source: parts.get::<PeopleSource>().unwrap_or_default(),
        new_name_tries: parts
            .get::<Settings>()
            .context("missing Core Settings")?
            .new_name_tries,
    }))
}

struct AddPersonOperation {
    account_store: Arc<dyn AccountStore>,
    clock: Arc<dyn Clock>,
    people_source: PeopleSource,
    new_name_tries: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedPerson {
    name: String,
    id: Option<String>,
    username: Option<String>,
}

/// What the request keeps: an existing account, or the username of a person to create.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum StoredAddPerson {
    Existing { account_id: Uuid, name: String },
    New { name: String, username: String },
}

impl ControlOperation for AddPersonOperation {
    fn name(&self) -> &'static str {
        "add_person"
    }

    fn operation(&self) -> WriteOperation {
        WriteOperation::AddPerson
    }

    fn in_space(&self) -> bool {
        false
    }

    fn asks(&self, place: &str, _target: Option<&PersonRequestEntry>, arguments: &Value) -> String {
        let name = arguments
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("a person");
        match arguments.get("username").and_then(Value::as_str) {
            Some(username) => format!("adding {name} to {place} with the username {username}"),
            None => format!("adding {name} to {place}"),
        }
    }

    fn rights<'a>(
        &'a self,
        write: &'a Write<'_>,
        approver: &'a Caller,
        _space: Option<&'a str>,
        _arguments: &'a Value,
    ) -> BoxFuture<'a, Result<CallTarget<'a>, PersonRequestError>> {
        async move {
            require_admin(write.transaction(), approver).await?;
            Ok(CallTarget::None)
        }
        .boxed()
    }

    fn resolve<'a>(
        &'a self,
        write: &'a Write<'_>,
        ask: ResolveAsk<'a>,
    ) -> BoxFuture<'a, Result<ResolvedAsk, PersonRequestError>> {
        self.resolve_ask(write, ask).boxed()
    }

    fn lock<'a>(
        &'a self,
        write: &'a Write<'_>,
        caller: &'a Caller,
        observed: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        lock_add(write.transaction(), caller, observed).boxed()
    }

    fn needs_before_write(&self, row: &ControlRequest) -> bool {
        matches!(stored(row), Ok(StoredAddPerson::New { .. }))
    }

    fn check_rights_read<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        approver: &'a Caller,
        _row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        require_admin(transaction, approver).boxed()
    }

    fn before_write<'a>(
        &'a self,
        state: &'a LibraryState,
        _approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        self.create_account(state, row).boxed()
    }

    fn check<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<Verdict, PersonRequestError>> {
        async move {
            let org = read_org(transaction, &row.tenant_id.to_string()).await?;
            if let Err(error) = self.check_server(&org.name) {
                return Ok(Verdict::Refused(add_error(error)));
            }
            match stored(row)? {
                StoredAddPerson::Existing { account_id, .. } => {
                    check_existing(transaction, &org, account_id).await
                }
                StoredAddPerson::New { name, username } => {
                    self.check_new(transaction, &org, (&name, username)).await
                }
            }
        }
        .boxed()
    }

    fn change<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        approver: &'a Caller,
        row: &'a ControlRequest,
    ) -> BoxFuture<'a, Result<(), PersonRequestError>> {
        add_approved(write, approver, row).boxed()
    }
}

impl AddPersonOperation {
    fn check_server(&self, org: &str) -> Result<(), PersonAddError> {
        check_add_server(self.people_source, &self.account_store, org)
    }

    async fn resolve_ask(
        &self,
        write: &Write<'_>,
        ask: ResolveAsk<'_>,
    ) -> Result<ResolvedAsk, PersonRequestError> {
        let tx = write.transaction();
        let AskedPerson {
            mut name,
            id,
            username,
        } = serde_json::from_value(Value::Object(ask.arguments)).map_err(|error| {
            PersonRequestError::Validation {
                field: "arguments",
                detail: agent_only(error.to_string()),
            }
        })?;
        let mut removed = TextSanitizer::new();
        removed.clean(&mut name, "the name");
        let (name, username) = check_add_fields(&name, id.as_deref(), username)
            .map_err(|errors| PersonRequestError::Problem(Box::new(validation_failed(errors))))?;
        let org = read_org(tx, &ask.approver.tenant_id).await?;
        self.check_server(&org.name).map_err(add_error)?;
        let asked = (name.as_str(), id.as_deref(), username.as_ref());
        let found = resolve_target(
            (tx, self.new_name_tries),
            require_stored_id(&org.id)?,
            &org,
            asked,
        )
        .await
        .map_err(add_error)?;
        if matches!(found, ResolvedTarget::New { .. }) {
            super::profile::validate_name(&name, write.state().settings().core.texts.name)
                .map_err(|error| add_error(error.into()))?;
        }
        Ok(resolved_ask(name, found, removed)?)
    }

    async fn create_account(
        &self,
        state: &LibraryState,
        row: &ControlRequest,
    ) -> Result<(), PersonRequestError> {
        let StoredAddPerson::New { name, username } = stored(row)? else {
            return Ok(());
        };
        let username = stored_username(username)?;
        // An earlier click may have committed this account before its decision stopped.
        let made = state
            .run_server_read(async |handle| {
                let found = resolve_by_username(
                    (handle.transaction(), self.new_name_tries),
                    row.tenant_id,
                    &username,
                    name.as_str(),
                )
                .await
                .map_err(add_error)?;
                Ok::<_, PersonRequestError>(matches!(
                    found,
                    ResolvedTarget::UnfinishedUsername { .. }
                ))
            })
            .await?;
        if made {
            return Ok(());
        }
        let accounts = self
            .account_store
            .clone()
            .database_accounts()
            .context("database accounts are not configured")?;
        let tx = accounts.begin_write().await?;
        commit_unfinished_account(
            (state, self.clock.as_ref()),
            tx,
            (row.tenant_id, &username, name),
        )
        .await?;
        Ok(())
    }

    async fn check_new(
        &self,
        tx: &DatabaseTransaction,
        org: &Tenant,
        (name, username): (&str, String),
    ) -> Result<Verdict, PersonRequestError> {
        let username = stored_username(username)?;
        let org_id = require_stored_id(&org.id)?;
        match resolve_by_username((tx, self.new_name_tries), org_id, &username, name).await {
            Ok(ResolvedTarget::UnfinishedUsername { account_id, .. }) => {
                Ok(Verdict::Ready(Some(add_offer(account_id))))
            }
            Ok(_) => Ok(Verdict::Ready(Some(add_offer(primary_key())))),
            Err(error @ PersonAddError::SlugTaken { .. }) => Ok(Verdict::Refused(add_error(error))),
            Err(error) => Err(add_error(error)),
        }
    }
}

fn resolved_ask(
    name: String,
    found: ResolvedTarget,
    removed: TextSanitizer,
) -> anyhow::Result<ResolvedAsk> {
    let mut values = vec![approval_value("Name", &name)];
    let prompt = format!("Add {name}");
    let (arguments, offered) = match found {
        ResolvedTarget::Existing {
            account_id,
            already_in,
        } => (
            StoredAddPerson::Existing { account_id, name },
            (!already_in).then_some(account_id),
        ),
        ResolvedTarget::New { username, .. } => {
            values.push(approval_value("Username", username.as_str()));
            let username = username.as_str().to_owned();
            (StoredAddPerson::New { name, username }, Some(primary_key()))
        }
        ResolvedTarget::UnfinishedUsername {
            username,
            account_id,
        } => {
            values.push(approval_value("Username", username.as_str()));
            let username = username.as_str().to_owned();
            (StoredAddPerson::New { name, username }, Some(account_id))
        }
    };
    Ok(ResolvedAsk::builder()
        .arguments(serde_json::to_value(arguments)?)
        .prompt(prompt)
        .values(values)
        .concerns_person(true)
        .limited(offered.is_some())
        .subject(offered.map(add_offer))
        .removed(removed)
        .build())
}

async fn lock_add(
    tx: &DatabaseTransaction,
    caller: &Caller,
    observed: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let actor = actor_account(caller)?;
    // A missing target is judged by `check`, never here, where it would hide the request.
    let target = match stored(observed)? {
        StoredAddPerson::Existing { account_id, .. } => Some(account_id),
        StoredAddPerson::New { username, .. } => current_slug_account(tx, &username)
            .await
            .map_err(add_error)?
            .map(|account| account.id),
    };
    lock_add_accounts(tx, actor, target).await?;
    lock_tenant_for_person_change(tx, &observed.tenant_id.to_string())
        .await
        .map_err(anyhow::Error::from)?;
    AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .lock_share(actor, observed.tenant_id)
        .await?;
    Ok(())
}

async fn check_existing(
    tx: &DatabaseTransaction,
    org: &Tenant,
    account_id: Uuid,
) -> Result<Verdict, PersonRequestError> {
    let accounts = AccountRepository::builder().connection(tx).build();
    let Some(account) = accounts.by_id(account_id).await? else {
        return Ok(gone());
    };
    if unconfirmed(&account) || is_deleting(tx, account.id).await? {
        return Ok(gone());
    }
    let link = AccountPersonRepository::builder()
        .connection(tx)
        .build()
        .by_account_and_tenant(account.id, require_stored_id(&org.id)?)
        .await?;
    if let Some(link) = link
        && let Some(person) = person_by_id(tx, &org.id, &link.person_id.to_string())
            .await
            .map_err(anyhow::Error::from)?
            .filter(|person| person.removed_at.is_none())
    {
        let holds = change_holds("in-org", &person.name, &org.name, "");
        return Ok(Verdict::AlreadyHolds(holds));
    }
    Ok(Verdict::Ready(Some(add_offer(account.id))))
}

async fn add_approved(
    write: &mut Write<'_>,
    approver: &Caller,
    row: &ControlRequest,
) -> Result<(), PersonRequestError> {
    let tx = write.transaction();
    let account = match stored(row)? {
        StoredAddPerson::Existing { account_id, .. } => {
            AccountRepository::builder()
                .connection(tx)
                .build()
                .by_id(account_id)
                .await?
        }
        StoredAddPerson::New { username, .. } => current_slug_account(tx, &username)
            .await
            .map_err(add_error)?,
    }
    .context("the person's account is missing")?;
    let username = read_personal_slug(tx, account.namespace_tenant_id).await?;
    let join = OrgTargetJoin::builder()
        .tenant_id(row.tenant_id)
        .actor_account_id(actor_account(approver)?)
        .target_account_id(account.id)
        .username(username)
        .name(account.name)
        .role(OrgRole::Member)
        .caller(approver)
        .mode(OrgJoinMode::Approved)
        .build();
    join_org_target(write, &join)
        .await
        .map_err(|error| add_error(error.into()))?;
    Ok(())
}

async fn require_admin(
    tx: &DatabaseTransaction,
    approver: &Caller,
) -> Result<(), PersonRequestError> {
    let org = read_org(tx, &approver.tenant_id).await?;
    if approver.tenant_kind != TenantKind::Org {
        let name = org.name;
        return Err(add_error(PersonAddError::PersonalNamespace { name }));
    }
    if approver.org_role != Some(OrgRole::Admin) {
        let tenant_name = org.name;
        return Err(add_error(PersonAddError::RoleNotAllowed { tenant_name }));
    }
    Ok(())
}

async fn read_org(tx: &DatabaseTransaction, id: &str) -> Result<Tenant, PersonRequestError> {
    Ok(resolve_tenant(tx, id).await.map_err(anyhow::Error::from)?)
}

fn actor_account(caller: &Caller) -> Result<Uuid, PersonRequestError> {
    let account = caller
        .account_id
        .as_deref()
        .ok_or(PersonRequestError::NotFound)?;
    Ok(require_stored_id(account)?)
}

fn stored(row: &ControlRequest) -> Result<StoredAddPerson, PersonRequestError> {
    serde_json::from_value(row.arguments.clone().unwrap_or_default())
        .map_err(|error| anyhow::Error::from(error).into())
}

fn stored_username(username: String) -> Result<TenantSlug, PersonRequestError> {
    Ok(TenantSlug::try_from(username).map_err(anyhow::Error::from)?)
}

fn add_offer(account: Uuid) -> OwnSubject {
    let offer = PersonAddOffer::builder()
        .account(account)
        .role(OrgRole::Member)
        .via(PersonAddVia::Caller)
        .build();
    OwnSubject::Fixed(WriteSubject::AddPerson(offer))
}

fn approval_value(name: &str, value: &str) -> ApprovalValue {
    ApprovalValue::builder().name(name).value(value).build()
}

fn add_error(error: PersonAddError) -> PersonRequestError {
    match error {
        PersonAddError::Caller(error) => error.into(),
        PersonAddError::Database(error) => error.into(),
        error => match error.into_problem() {
            Ok(problem) => PersonRequestError::Problem(Box::new(problem)),
            Err(error) => anyhow::Error::from(error).into(),
        },
    }
}
