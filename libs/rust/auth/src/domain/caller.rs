use lorebay_core::{Caller, TenantKind};
use thiserror::Error;

use super::access::{AgentCaller, PersonCaller};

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
            // TODO(#348): derive kind from account ownership.
            tenant_kind: TenantKind::Org,
            person_id: self.account_id().to_owned(),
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
