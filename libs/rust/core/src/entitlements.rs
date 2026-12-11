use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DeriveIden, EntityTrait,
    FromQueryResult, PaginatorTrait, QueryFilter,
};
use serde::Deserialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::require_stored_id;
use crate::entity::space;
use crate::repository::TenantRepository;
use crate::{Caller, WriteOperation};

/// Allows or refuses each write in its transaction, after the caller policy and before Core's first lock.
pub trait Entitlements: Send + Sync {
    /// Asked only for the operations `capabilities` lists. A rule that counts takes the locks its count needs.
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>>;

    /// Answers whether the audit log records the tenant's events at `at`; false for a Personal namespace.
    /// It reads rows only through `connection` and makes no outside call.
    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>>;

    fn capabilities(&self) -> EntitlementsCapabilities;

    /// Asked before Core's first lock as a store starts; a refusal refuses the store whole.
    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>>;

    /// Called at a store's commit with its final size in bytes; `None` releases what `check_store` reserved.
    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
    ) -> BoxFuture<'a, Result<()>>;

    /// Called at the commit of a write that deletes stored bytes.
    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
    ) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Allowance {
    Allowed,
    Refused(Refusal),
}

/// Whether the OSS default keeps an audit log for orgs; the server key `audit`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuditLog {
    Off,
    On,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EntitlementsCapabilities {
    pub limits_shown: bool,
    /// The operations `allow` rules on; Core asks about no other.
    pub operations: &'static [WriteOperation],
}

/// A version or evidence copy a write deletes, with who stored it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FreedBytes {
    pub id: Uuid,
    pub bytes: u64,
    /// The person, or the sponsor of the agent that stored it.
    pub person_id: String,
    #[builder(default = None)]
    pub agent_name: Option<String>,
}

/// A refusal's problem code and its sentence, which says what the rule or limit is and who may change it.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Refusal {
    pub kind: RefusalKind,
    pub code: &'static str,
    pub sentence: String,
}

/// A rule answers 403; a server's limit answers 402.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefusalKind {
    Limit,
    Rule,
}

/// A store as it starts. The caller is the person, or the agent with its sponsor.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StoreAsk<'a> {
    pub store_id: Uuid,
    /// The declared size in bytes.
    pub size: u64,
    pub caller: &'a Caller,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TenantKind {
    Org,
    Personal,
}

/// The OSS default: rules on `CreateSpace` by `server_setting`'s `space_creators` and `max_spaces`, allows every store, and keeps an org's audit log by `AuditLog`.
pub struct Unlimited {
    audit: AuditLog,
}

/// A caller's write as Entitlements sees it. The caller carries the tenant and its kind.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteAsk<'a> {
    pub operation: WriteOperation,
    pub caller: &'a Caller,
    /// The ID of the space the write acts in, when its caller is in that space.
    pub space_id: Option<&'a str>,
}

impl From<bool> for AuditLog {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

impl Unlimited {
    pub const fn new(audit: AuditLog) -> Self {
        Self { audit }
    }
}

impl Entitlements for Unlimited {
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        match ask.operation {
            WriteOperation::CreateSpace => space_allowance(transaction, ask.caller).boxed(),
            WriteOperation::AddCheckpoint
            | WriteOperation::AddMember
            | WriteOperation::AddPerson
            | WriteOperation::ApprovePersonRequest
            | WriteOperation::ChangeKnowledgeEntry
            | WriteOperation::ChangeMember
            | WriteOperation::ChangePerson
            | WriteOperation::ChangePersonGrants
            | WriteOperation::ChangeProfile
            | WriteOperation::ChangeSpace
            | WriteOperation::ChangeTask
            | WriteOperation::ChangeTenant
            | WriteOperation::ClaimTask
            | WriteOperation::CompleteAgentFile
            | WriteOperation::CreateAccount
            | WriteOperation::CreateCliSignIn
            | WriteOperation::CreateKnowledgeEntry
            | WriteOperation::CreateSession
            | WriteOperation::CreateSetupLink
            | WriteOperation::CreateTask
            | WriteOperation::CreateTenant
            | WriteOperation::DeleteAccount
            | WriteOperation::DeleteAgentFile
            | WriteOperation::DeleteCheckpoint
            | WriteOperation::DeleteExpiredAuthorizationCodes
            | WriteOperation::DeleteExpiredDeviceSignInRequests
            | WriteOperation::DeleteExpiredSignIns
            | WriteOperation::DeleteKnowledgeEntry
            | WriteOperation::DeleteReplacedRefreshTokens
            | WriteOperation::DeleteTask
            | WriteOperation::DeleteTenant
            | WriteOperation::DeleteUnusedClients
            | WriteOperation::EndAbandonedStores
            | WriteOperation::PassPersonRequest
            | WriteOperation::RefuseAgentFile
            | WriteOperation::RegisterAgentFile
            | WriteOperation::RejectPersonRequest
            | WriteOperation::ReleaseTask
            | WriteOperation::RemoveMember
            | WriteOperation::RemovePerson
            | WriteOperation::RevisePersonRequest
            | WriteOperation::RollBackKnowledgeEntry
            | WriteOperation::StartTask
            | WriteOperation::SubmitPersonRequest => ready(Ok(Allowance::Allowed)).boxed(),
        }
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            Ok(self.audit == AuditLog::On && !personal_namespace(connection, tenant_id).await?)
        })
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[WriteOperation::CreateSpace],
        }
    }

    fn check_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }

    fn settle_store<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _store_id: Uuid,
        _size: Option<u64>,
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }

    fn free_bytes<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _freed: &'a [FreedBytes],
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }
}

pub fn default_entitlements(audit: AuditLog) -> Arc<dyn Entitlements> {
    Arc::new(Unlimited::new(audit))
}

#[derive(DeriveIden)]
enum Account {
    NamespaceTenantId,
    Table,
}

#[derive(DeriveIden)]
enum ServerSetting {
    MaxSpaces,
    Singleton,
    SpaceCreators,
    Table,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceSettings {
    max_spaces: Option<i64>,
    space_creators: Value,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SpaceCreators {
    Everyone,
    People { person_ids: Vec<String> },
}

impl SpaceSettings {
    fn creators(&self) -> Result<SpaceCreators> {
        Ok(serde_json::from_value(self.space_creators.clone())?)
    }
}

async fn space_allowance(transaction: &DatabaseTransaction, caller: &Caller) -> Result<Allowance> {
    if caller.tenant_kind == TenantKind::Personal {
        return Ok(Allowance::Allowed);
    }
    // A missing or deleted tenant is Core's not found, which must not name the server's rules.
    let tenants = TenantRepository::builder().connection(transaction).build();
    if tenants.by_id(&caller.tenant_id).await?.is_none() {
        return Ok(Allowance::Allowed);
    }
    let settings = space_settings(transaction).await?;
    if let SpaceCreators::People { person_ids } = settings.creators()?
        && !person_ids.iter().any(|id| id == caller.person_id())
    {
        return Ok(Allowance::Refused(Refusal {
            kind: RefusalKind::Rule,
            code: "access.role_not_allowed",
            sentence: "Only the people a Server admin names may create spaces on this server."
                .to_owned(),
        }));
    }
    let Some(max) = settings.max_spaces else {
        return Ok(Allowance::Allowed);
    };
    if tenants
        .lock_for_person_change(&caller.tenant_id)
        .await?
        .is_none()
    {
        return Ok(Allowance::Allowed);
    }
    let count = space::Entity::find()
        .filter(space::Column::TenantId.eq(require_stored_id(&caller.tenant_id)?))
        .count(transaction)
        .await?;
    if count < u64::try_from(max)? {
        return Ok(Allowance::Allowed);
    }
    Ok(Allowance::Refused(Refusal {
        kind: RefusalKind::Limit,
        code: "space.limit_reached",
        sentence: space_limit_sentence(max),
    }))
}

fn space_limit_sentence(max: i64) -> String {
    let spaces = if max == 1 { "space" } else { "spaces" };
    format!(
        "This org has reached this server's limit of {max} {spaces}; a Server admin can raise it."
    )
}

// server_setting belongs to lorebay-server's schema; naming it here keeps Core off lorebay-server.
async fn space_settings(transaction: &DatabaseTransaction) -> Result<SpaceSettings> {
    let query = Query::select()
        .columns([ServerSetting::MaxSpaces, ServerSetting::SpaceCreators])
        .from(ServerSetting::Table)
        .and_where(Expr::col(ServerSetting::Singleton).eq(true))
        .to_owned();
    SpaceSettings::find_by_statement(transaction.get_database_backend().build(&query))
        .one(transaction)
        .await?
        .context("server_setting has no row")
}

// account belongs to the sign-in schema; naming it here keeps Core off lorebay-auth.
async fn personal_namespace(connection: &DatabaseExecutor<'_>, tenant_id: Uuid) -> Result<bool> {
    let namespace = connection
        .query_one(
            Query::select()
                .column(Account::NamespaceTenantId)
                .from(Account::Table)
                .and_where(Expr::col(Account::NamespaceTenantId).eq(tenant_id))
                .limit(1),
        )
        .await?;
    Ok(namespace.is_some())
}
