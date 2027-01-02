use lorebay_core::{Caller, TaskPluginOfferHint, TenantError, TokenIdentity, resolve_tenant};
use lorebay_http::TargetNamespace;
use sea_orm::{DatabaseTransaction, TransactionTrait};
use thiserror::Error;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::access::{
    AccessError, AgentCaller, PersonCaller, PersonSignIn, ended_sign_in_error,
    linked_caller_person, linked_person, missing_sign_in_error, tenant_kind,
};
use super::person_sign_in::cli_host;
use super::plugin_offer::codex_offer_is_pending;
use super::stored::stored_id;
use crate::OrgTenant;
use crate::caller_resolver::CallerAccess;
use crate::repository::account::AccountRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::token_verifier::{
    AGENT_SIGN_IN_METHOD, CLI_SIGN_IN_METHOD, PERSONAL_TOKEN_METHOD, Verified,
};

#[derive(Clone, Debug, Error, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[error("This runs only in a browser signed in to {host}.")]
pub struct BrowserCallerError {
    pub host: String,
}

#[derive(Debug, Error)]
pub enum PersonCallerError {
    #[error("A person's sign-in is required")]
    PersonRequired,
}

#[derive(Clone, Debug)]
pub enum VerifiedCaller {
    Agent(AgentCaller),
    Person(PersonCaller),
}

impl VerifiedCaller {
    pub fn library_caller(&self) -> Caller {
        let agent = match self {
            Self::Agent(caller) => caller.agent.clone(),
            Self::Person(_) => None,
        };
        let agent_sign_in_id = match self {
            Self::Agent(caller) => Some(caller.agent_sign_in_id.clone()),
            Self::Person(_) => None,
        };
        Caller {
            token: match self {
                Self::Person(person) => match &person.sign_in {
                    PersonSignIn::Token(token) => Some(token.clone()),
                    _ => None,
                },
                _ => None,
            },
            sign_in_device: match self {
                Self::Person(caller) => caller.sign_in_device.clone(),
                Self::Agent(_) => None,
            },
            account_id: Some(self.account_id().to_owned()),
            tenant_kind: match self {
                Self::Agent(caller) => caller.tenant_kind,
                Self::Person(caller) => caller.tenant_kind,
            },
            person_id: match self {
                Self::Agent(caller) => caller.person_id.clone(),
                Self::Person(caller) => caller.person_id.clone(),
            },
            person_sign_in_id: match self {
                Self::Agent(_) => None,
                Self::Person(caller) => match &caller.sign_in {
                    PersonSignIn::Cli(id) | PersonSignIn::Session(id) => Some(id.clone()),
                    PersonSignIn::Token(_) => None,
                },
            },
            agent,
            agent_sign_in_id,
            vendor_code: match self {
                Self::Agent(caller) => caller.vendor_code.clone(),
                Self::Person(_) => None,
            },
            agent_session_key: match self {
                Self::Agent(caller) => caller.session.clone(),
                Self::Person(_) => None,
            },
            org_role: match self {
                Self::Agent(caller) => caller.org_role,
                Self::Person(caller) => caller.org_role,
            },
            tenant_id: match self {
                Self::Agent(caller) => caller.tenant_id.clone(),
                Self::Person(caller) => caller.tenant_id.clone(),
            },
            channel: match self {
                Self::Agent(caller) => caller.channel,
                Self::Person(caller) => caller.channel.or(Some(lorebay_core::ActorChannel::WebApi)),
            },
        }
    }

    pub fn account_id(&self) -> &str {
        match self {
            Self::Agent(caller) => &caller.account_id,
            Self::Person(caller) => &caller.account_id,
        }
    }

    pub fn web_session(&self, web: &Url) -> Result<&PersonCaller, BrowserCallerError> {
        match self {
            Self::Person(caller) if matches!(caller.sign_in, PersonSignIn::Session(_)) => {
                Ok(caller)
            }
            _ => Err(BrowserCallerError {
                host: cli_host(web.as_str()),
            }),
        }
    }

    pub fn person(&self) -> Result<&PersonCaller, PersonCallerError> {
        match self {
            Self::Agent(_) => Err(PersonCallerError::PersonRequired),
            Self::Person(caller) => Ok(caller),
        }
    }
}

pub(crate) async fn load_verified_caller(
    access: &CallerAccess<'_>,
    target: Option<&TargetNamespace>,
    verified: Verified,
    offer_hint: Option<&TaskPluginOfferHint>,
) -> Result<VerifiedCaller, AccessError> {
    let account_id = stored_id(&verified.account).ok_or(AccessError::Unauthorized)?;
    let session_id = stored_id(&verified.session).ok_or(AccessError::Unauthorized)?;
    let transaction = access.connection.begin().await?;
    let tenant_id = match verified.method.as_str() {
        AGENT_SIGN_IN_METHOD | CLI_SIGN_IN_METHOD | PERSONAL_TOKEN_METHOD => {
            verified.tenant.ok_or(AccessError::Unauthorized)?
        }
        _ => browser_tenant(&transaction, account_id, access.org_tenant, target).await?,
    };
    let vendor_code = check_agent_connection(
        access,
        &transaction,
        (&verified.method, offer_hint),
        (account_id, session_id),
        &tenant_id,
    )
    .await?;
    let kind = tenant_kind(&transaction, &tenant_id).await?;
    let (person, org_role) = linked_caller_person(&transaction, account_id, &tenant_id, kind)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    let device = cli_device(&transaction, &verified.method, session_id).await?;
    transaction.commit().await?;
    if verified.method == AGENT_SIGN_IN_METHOD {
        return Ok(VerifiedCaller::Agent(
            AgentCaller::builder()
                .tenant_id(tenant_id)
                .account_id(account_id.to_string())
                .person_id(person.id)
                .tenant_kind(kind)
                .org_role(org_role)
                .agent_sign_in_id(session_id.to_string())
                .vendor_code(vendor_code)
                .agent(None)
                .build(),
        ));
    }
    let sign_in = person_sign_in(&verified.method, verified.token, session_id)?;
    Ok(VerifiedCaller::Person(
        PersonCaller::builder()
            .expires_at(verified.expires_at)
            .qualifying_sign_in(if matches!(sign_in, PersonSignIn::Session(_)) {
                verified.qualifying_sign_in
            } else {
                None
            })
            .sign_in_device(device)
            .tenant_id(tenant_id)
            .account_id(account_id.to_string())
            .person_id(person.id)
            .tenant_kind(kind)
            .org_role(org_role)
            .sign_in(sign_in)
            .build(),
    ))
}

fn person_sign_in(
    method: &str,
    token: Option<TokenIdentity>,
    session_id: Uuid,
) -> Result<PersonSignIn, AccessError> {
    match method {
        PERSONAL_TOKEN_METHOD => Ok(PersonSignIn::Token(token.ok_or(AccessError::Unauthorized)?)),
        CLI_SIGN_IN_METHOD => Ok(PersonSignIn::Cli(session_id.to_string())),
        _ => Ok(PersonSignIn::Session(session_id.to_string())),
    }
}

async fn browser_tenant(
    transaction: &DatabaseTransaction,
    account: Uuid,
    org_tenant: &OrgTenant,
    target: Option<&TargetNamespace>,
) -> Result<String, AccessError> {
    if let Some(TargetNamespace(namespace)) = target {
        let tenant = match resolve_tenant(transaction, namespace).await {
            Ok(tenant) => Some(tenant),
            Err(TenantError::NotFound) => None,
            Err(error) => return Err(error.into()),
        };
        if let Some(tenant) = tenant
            && linked_person(transaction, account, &tenant.id)
                .await?
                .is_some()
        {
            return Ok(tenant.id);
        }
    }
    if let Some(org_id) = org_tenant.get() {
        match linked_person(transaction, account, org_id).await {
            Ok(Some(_)) => return Ok(org_id.to_owned()),
            Ok(None) | Err(TenantError::NotFound) => {}
            Err(error) => return Err(error.into()),
        }
    }
    // Personal fallback lets routes give the same 404 for foreign and missing namespaces.
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .by_id(account)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    Ok(account.namespace_tenant_id.to_string())
}

async fn check_agent_connection(
    access: &CallerAccess<'_>,
    transaction: &DatabaseTransaction,
    (method, offer_hint): (&str, Option<&TaskPluginOfferHint>),
    (account_id, session_id): (Uuid, Uuid),
    tenant_id: &str,
) -> Result<Option<String>, AccessError> {
    if method == AGENT_SIGN_IN_METHOD {
        let Some(sign_in) = AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_id(session_id)
            .await?
        else {
            let (tenant, timers) = (Some(tenant_id), access.agent_timers);
            let refusal =
                missing_sign_in_error(transaction, account_id, tenant, timers, access.clock);
            return Err(refusal.await?);
        };
        if sign_in.account_id != account_id || sign_in.tenant_id.to_string() != tenant_id {
            return Err(AccessError::Unauthorized);
        }
        if sign_in.ended_at.is_some() {
            let timers = access.agent_timers;
            let words = access.server_words;
            return Err(
                ended_sign_in_error(transaction, &sign_in, timers, words, access.clock).await?,
            );
        }
        if let Some(hint) = offer_hint
            && codex_offer_is_pending(&sign_in)
        {
            hint.mark_pending();
        }
        return Ok(sign_in.vendor_code);
    }
    Ok(None)
}

async fn cli_device(
    transaction: &DatabaseTransaction,
    method: &str,
    session_id: Uuid,
) -> Result<Option<String>, AccessError> {
    let device = if method == CLI_SIGN_IN_METHOD {
        crate::repository::person_sign_in::PersonSignInRepository::builder()
            .connection(transaction)
            .build()
            .read_by_id(session_id)
            .await?
            .map(|row| row.device_name)
    } else {
        None
    };
    Ok(device)
}
