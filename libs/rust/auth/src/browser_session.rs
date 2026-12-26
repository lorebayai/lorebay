use anyhow::Result;
use lorebay_core::{ActorChannel, Caller, TenantError};
use lorebay_database::{Database, begin_read};
use lorebay_types::{Clock, unix_millis};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use std::time::Duration;

use crate::domain::access::{
    AccessError, PersonCaller, PersonSignIn, linked_caller_person, tenant_kind,
};
use crate::domain::account_deletion::account_is_live_in;
use crate::domain::caller::VerifiedCaller;
use crate::domain::session::session_idle_cutoff;
use crate::repository::session::SessionRepository;

/// A stored browser session, its account, and the person and tenant it was used as.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct BrowserSessionIds {
    pub session_id: Uuid,
    pub account_id: Uuid,
    pub person_id: Uuid,
    pub tenant_id: Uuid,
}

/// The Web caller a stored browser session stands for now, without counting as a use of the session.
///
/// `None` when the session has ended or is idle, the account is deleted, or the account no longer
/// acts as that person in that tenant.
pub async fn browser_session_caller(
    database: &Database,
    clock: &dyn Clock,
    ids: BrowserSessionIds,
    browser_idle: Duration,
) -> Result<Option<Caller>> {
    let now = unix_millis(clock.now())?;
    let transaction = begin_read(database.connection()).await?;
    let session = SessionRepository::builder()
        .connection(&transaction)
        .build()
        .live_session(ids.session_id, session_idle_cutoff(now, browser_idle)?)
        .await?;
    if session.is_none_or(|session| session.account_id != ids.account_id)
        || !account_is_live_in(&transaction, ids.account_id).await?
    {
        return Ok(None);
    }
    let tenant_id = ids.tenant_id.to_string();
    let kind = tenant_kind(&transaction, &tenant_id).await?;
    let linked = match linked_caller_person(&transaction, ids.account_id, &tenant_id, kind).await {
        Ok(linked) => linked,
        Err(AccessError::Tenant(TenantError::NotFound)) => None,
        Err(error) => return Err(error.into()),
    };
    transaction.commit().await?;
    let person_id = ids.person_id.to_string();
    Ok(linked
        .filter(|(person, _)| person.id == person_id)
        .map(|(_, org_role)| {
            VerifiedCaller::Person(
                PersonCaller::builder()
                    .tenant_id(tenant_id)
                    .account_id(ids.account_id.to_string())
                    .person_id(person_id)
                    .tenant_kind(kind)
                    .org_role(org_role)
                    .sign_in(PersonSignIn::Session(ids.session_id.to_string()))
                    .channel(ActorChannel::Web)
                    .build(),
            )
            .library_caller()
        }))
}
