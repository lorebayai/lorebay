use lorebay_core::Caller;
use sea_orm::{DatabaseConnection, TransactionTrait};
use thiserror::Error;

use super::access::{
    AccessError, AgentCaller, PersonCaller, PersonSignIn, linked_person, tenant_kind,
};
use super::stored::stored_id;
use crate::OrgTenant;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::token_verifier::{AGENT_SIGN_IN_METHOD, CLI_SIGN_IN_METHOD, Verified};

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
        let agent_name = match self {
            Self::Agent(caller) => Some(caller.name.clone()),
            Self::Person(_) => None,
        };
        Caller {
            tenant_kind: match self {
                Self::Agent(caller) => caller.tenant_kind,
                Self::Person(caller) => caller.tenant_kind,
            },
            person_id: match self {
                Self::Agent(caller) => caller.person_id.clone(),
                Self::Person(caller) => caller.person_id.clone(),
            },
            agent_name,
            tenant_id: match self {
                Self::Agent(caller) => caller.tenant_id.clone(),
                Self::Person(caller) => caller.tenant_id.clone(),
            },
        }
    }

    pub fn account_id(&self) -> &str {
        match self {
            Self::Agent(caller) => &caller.account_id,
            Self::Person(caller) => &caller.account_id,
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
    database: &DatabaseConnection,
    org_tenant: &OrgTenant,
    verified: Verified,
) -> Result<VerifiedCaller, AccessError> {
    let account_id = stored_id(&verified.account).ok_or(AccessError::Unauthorized)?;
    let session_id = stored_id(&verified.session).ok_or(AccessError::Unauthorized)?;
    let tenant_id = match verified.method.as_str() {
        AGENT_SIGN_IN_METHOD | CLI_SIGN_IN_METHOD => {
            verified.tenant.ok_or(AccessError::Unauthorized)?
        }
        _ => {
            // TODO(#349): resolve the browser caller's tenant from the target address.
            org_tenant
                .get()
                .ok_or(AccessError::Unauthorized)?
                .to_owned()
        }
    };
    let transaction = database.begin().await?;
    let name = if verified.method == AGENT_SIGN_IN_METHOD {
        let sign_in = AgentSignInRepository::builder()
            .connection(&transaction)
            .build()
            .read_by_id(session_id)
            .await?
            .filter(|row| row.account_id == account_id && row.tenant_id.to_string() == tenant_id)
            .ok_or(AccessError::Unauthorized)?;
        Some(sign_in.name)
    } else {
        None
    };
    let person = linked_person(&transaction, account_id, &tenant_id)
        .await?
        .ok_or(AccessError::Unauthorized)?;
    let kind = tenant_kind(&transaction, &tenant_id).await?;
    transaction.commit().await?;
    if let Some(name) = name {
        return Ok(VerifiedCaller::Agent(
            AgentCaller::builder()
                .tenant_id(tenant_id)
                .account_id(account_id.to_string())
                .person_id(person.id)
                .tenant_kind(kind)
                .agent_sign_in_id(session_id.to_string())
                .name(name)
                .build(),
        ));
    }
    let sign_in = if verified.method == CLI_SIGN_IN_METHOD {
        PersonSignIn::Cli(session_id.to_string())
    } else {
        PersonSignIn::Session(session_id.to_string())
    };
    Ok(VerifiedCaller::Person(
        PersonCaller::builder()
            .tenant_id(tenant_id)
            .account_id(account_id.to_string())
            .person_id(person.id)
            .tenant_kind(kind)
            .sign_in(sign_in)
            .build(),
    ))
}
