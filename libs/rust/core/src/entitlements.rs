use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_messages::{Catalogs, Message, Value as MessageValue, message};
use lorebay_problem::ProblemMembers;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{
    ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DeriveIden, FromQueryResult,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::valid_host_reason_code;
use crate::messages;
use crate::{
    Caller, OrgRole, RoleChange, SpaceAccessError, SpaceRole, TenantError, WriteOperation,
    active_space_count_in, require_live_tenant,
};

/// Allows or refuses each write in its transaction after the caller policy.
/// An agent's ask for a control operation asks `AskApproval` once, with `WriteSubject::ControlOperation`.
/// Its approval asks about that operation after Core's locks: a server that locks its own rows in
/// `allow` takes those rows when asked about `ApproveRequest`, which Core asks before any lock.
/// `CreateSpace`, `DeleteSpace` and `RestoreSpace` ask under the live tenant's lock.
/// `ChangeSpace` and `AddMember` ask after access and state checks.
/// `AddMember` asks for a new or returning member before Core locks the person or roster.
/// `MarkSeen` asks under its caller, space and member locks.
pub trait Entitlements: Send + Sync {
    /// Asked only for the operations `capabilities` lists. The callback can count active spaces
    /// on the supplied transaction during `CreateSpace` and `RestoreSpace`.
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

    /// Reports each limit that binds a tenant or a space; for a space, a limit on its whole tenant, such as storage, gives the tenant's use.
    /// Asked only while `limits_shown` is on; it reads rows only through `connection`, locks and writes nothing and makes no outside call.
    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>>;

    /// Gives an operation's preview step the host's own lines and the refusal its confirmed write would get (for `CreateSpace`, a refusal alone); the confirmed write asks `allow` again, which decides.
    /// Asked after the caller policy allows the call and Core's own refusals pass, before any lock, whatever `capabilities().operations` lists; it matches every operation with no wildcard, reads rows only through `connection`, locks and writes nothing and makes no outside call.
    /// Core asks about `RestoreSpace` only for a live archived space in the caller's tenant.
    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>>;

    /// Asked before Core's first lock as a store starts; a refusal refuses the store whole.
    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>>;

    /// Commits the final size in bytes, or releases the reservation with `None`.
    /// The origin identifies the write or job that settles the store in this transaction.
    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>>;

    /// Records removed bytes in the supplied transaction. The origin distinguishes
    /// a logical free from cleanup after the owning space or tenant was deleted.
    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Allowance {
    Allowed,
    Hold(HeldJoin),
    Refused(Refusal),
    TokenHeld(Message),
}

/// A join or token kept pending for a Host's OK. Only a signed-in browser or Host job may
/// change a join's holding rule, because lifting it approves the join.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HeldJoin {
    pub kind: String,
    /// The reason's code: lowercase ASCII letters, digits, `.`, `_` and `-`, at most 100.
    pub code: &'static str,
    /// Why the join waits: `code`'s message from the Host's registered catalogs, with text and
    /// counts alone. Any other words fail the join.
    pub line: Message,
    #[builder(default = None)]
    pub request: Option<Uuid>,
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
    /// Whether clients show limit lines; Core asks `limits` only while it is on.
    pub limits_shown: bool,
    /// The operations `allow` rules on; Core asks `allow` about no other.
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
    pub agent_id: Option<Uuid>,
}

/// The write or job that releases a reservation or removes stored bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StorageOrigin {
    DeletePurgeScopes,
    DeleteSpaceRows,
    DeleteTenantRows,
    EndAbandonedStores,
    Inline,
}

/// A limit that binds a tenant or a space, as a limit line shows it.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Limit {
    /// What the limit counts, a snake-case code such as `storage`.
    pub kind: String,
    /// How much of it is used, in the kind's unit: bytes for storage, a count otherwise.
    pub used: u64,
    /// What the limit includes, in the kind's unit.
    pub included: u64,
    /// Where the limit stops a write, in the kind's unit.
    pub stop: u64,
    /// Who set the limit, as a limit line names it after "set by".
    pub set_by: String,
    /// Message code for who set the limit, when the Host gives one.
    #[builder(default = None)]
    pub set_by_code: Option<String>,
    /// Values for `set_by_code`, empty when none are given.
    #[builder(default = Map::new())]
    pub set_by_values: Map<String, Value>,
}

/// The tenant or space `limits` reports on, by its ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitSubject<'a> {
    Space(&'a str),
    Tenant(&'a str),
}

/// A preview step's host part, beside Core's own list.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Preview {
    /// The host's own lines, in its own words.
    #[builder(default = Vec::new())]
    pub lines: Vec<Message>,
    /// The refusal the confirmed write would get.
    #[builder(default = None)]
    pub refusal: Option<Refusal>,
}

/// A refusal's problem code and its sentence, which says what the rule or limit is and who may change it.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Refusal {
    pub kind: RefusalKind,
    pub code: &'static str,
    pub sentence: Message,
    #[builder(default = ProblemMembers::default())]
    pub members: ProblemMembers,
}

/// A state conflict answers 409, a server's limit 402, and a rule 403.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefusalKind {
    Conflict,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TenantKind {
    Org,
    Personal,
}

/// The OSS default checks `max_spaces` on create and restore, and `space_creators` on create.
/// It allows every store, reports no limits, and keeps an org's audit log by `AuditLog`.
pub struct Unlimited {
    audit: AuditLog,
}

/// A write as Entitlements sees it. A tenant write's caller carries the tenant and its kind.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteAsk<'a> {
    pub operation: WriteOperation,
    /// `None` for account writes and host-only server writes on a person. The `subject` identifies the target.
    pub caller: Option<&'a Caller>,
    /// The ID of the space the write acts in, when its caller is in that space.
    pub space_id: Option<&'a str>,
    /// What the write acts on, for the operations `WriteSubject` names; `None` for every other.
    pub subject: Option<WriteSubject<'a>>,
}

/// What a write acts on, the same for `allow` and `preview`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteSubject<'a> {
    /// The creating account for `CreateTenant`, or the subject of an account write.
    Account(Uuid),
    AddPerson(PersonAddOffer),
    /// What `AskApproval` asks the person to allow: the operation and that operation's own subject.
    ControlOperation {
        operation: WriteOperation,
        subject: Option<&'a WriteSubject<'a>>,
    },
    /// The person `AddMember` adds to the space or `RemovePerson` removes from the tenant.
    Person(&'a str),
    /// The person `ChangePerson` changes and its proposed role delta, before any mutation.
    PersonChange {
        person_id: &'a str,
        role: RoleChange,
    },
    /// The tenant and person whose cap is being set or lifted.
    SpaceRoleCap {
        tenant_id: &'a str,
        person_id: &'a str,
        cap: Option<SpaceRole>,
    },
    /// The resolved create visibility or an explicit visibility change in an org (omitted for Personal writes and edits without visibility).
    /// For `CreateSpace`, take `lock_tenant_for_person_change` before `count_private_spaces`; for `ChangeSpace`, Core holds `lock_tenant_for_space_state`—check current visibility before charging a transition to Private.
    SpaceVisibility(crate::SpaceVisibility),
    /// The tenant `DeleteTenant` deletes, by its ID.
    Tenant(&'a str),
}

/// How an account is being added, available before the caller policy runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PersonAddVia {
    Caller,
    Server,
    SetupLink { id: Uuid, revision: i32 },
}

/// The verified offer presented to AddPerson entitlements before person mutation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonAddOffer {
    pub account: Uuid,
    pub role: OrgRole,
    pub via: PersonAddVia,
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
        if !creates_space(ask.operation) {
            return ready(Ok(Allowance::Allowed)).boxed();
        }
        Box::pin(async move {
            let refusal = space_refusal(transaction, ask).await?;
            Ok(refusal.map_or(Allowance::Allowed, Allowance::Refused))
        })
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
            operations: &[WriteOperation::CreateSpace, WriteOperation::RestoreSpace],
        }
    }

    fn limits<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        ready(Ok(Vec::new())).boxed()
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        if !creates_space(ask.operation) {
            return ready(Ok(Preview::default())).boxed();
        }
        Box::pin(async move {
            let refusal = space_refusal(connection, ask).await?;
            Ok(Preview {
                lines: Vec::new(),
                refusal,
            })
        })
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
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }

    fn free_bytes<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _freed: &'a [FreedBytes],
        _origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        ready(Ok(())).boxed()
    }
}

pub fn default_entitlements(audit: AuditLog) -> Arc<dyn Entitlements> {
    Arc::new(Unlimited::new(audit))
}

/// The values to store beside a Host's reason `code` to word it again, or `None` where the
/// reason can't be stored.
pub fn host_reason_values(
    catalogs: &Catalogs,
    code: &str,
    line: &Message,
) -> Option<Map<String, Value>> {
    valid_host_reason_code(code)
        .then(|| catalogs.storable_values(code, line))
        .flatten()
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

// Every operation is named, so a new one fails to build until Unlimited decides it.
#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
fn creates_space(operation: WriteOperation) -> bool {
    match operation {
        WriteOperation::CreateSpace | WriteOperation::RestoreSpace => true,
        WriteOperation::AnswerRequest
        | WriteOperation::ApproveRequest
        | WriteOperation::AskApproval
        | WriteOperation::AskQuestion
        | WriteOperation::AskSponsor
        | WriteOperation::DeclineRequest
        | WriteOperation::HandOffRequest
        | WriteOperation::ReassignRequest
        | WriteOperation::ViewKnowledge
        | WriteOperation::RecordKeyOutcome
        | WriteOperation::RecordSuggestionPickup
        | WriteOperation::CorrectSuggestion
        | WriteOperation::ReadBackSuggestion
        | WriteOperation::SuggestGoal
        | WriteOperation::SuggestTask
        | WriteOperation::WithdrawSuggestion
        | WriteOperation::AddressSuggestion
        | WriteOperation::DeclineSuggestion
        | WriteOperation::RecordRequestPickup
        | WriteOperation::MarkRequestOpened
        | WriteOperation::RecordSpaceContextDelivery
        | WriteOperation::CreateStepUp
        | WriteOperation::RecordKnowledgeReads
        | WriteOperation::RecordStepUpOpener
        | WriteOperation::BindAgentSession
        | WriteOperation::AddRun
        | WriteOperation::CreateAgentSignIn
        | WriteOperation::DeclineAgent
        | WriteOperation::DeleteExpiredHandOffs
        | WriteOperation::DisconnectAgent
        | WriteOperation::DisconnectSignIn
        | WriteOperation::JoinOrg
        | WriteOperation::JoinSpace
        | WriteOperation::JoinSpaceAsOwner
        | WriteOperation::LeaveSpace
        | WriteOperation::MarkUnusedAgentSignIn
        | WriteOperation::OkAgent
        | WriteOperation::RemoveAgent
        | WriteOperation::ArchiveSpace
        | WriteOperation::ChangeSpaceHold
        | WriteOperation::ReviewDateKnowledge
        | WriteOperation::RotateJoinCode
        | WriteOperation::RuleKnowledge
        | WriteOperation::UpToDateKnowledge
        | WriteOperation::WithdrawPersonRequest
        | WriteOperation::AddCheckpoint
        | WriteOperation::AddMember
        | WriteOperation::AddPerson
        | WriteOperation::AddRequestReminders
        | WriteOperation::ApprovePersonRequest
        | WriteOperation::ApprovePersonalContextProposal
        | WriteOperation::ChangeAppearance
        | WriteOperation::ChangeKnowledgeEntry
        | WriteOperation::AttachKnowledge
        | WriteOperation::ChangeMember
        | WriteOperation::ChangePerson
        | WriteOperation::ChangePersonGrants
        | WriteOperation::ChangePassword
        | WriteOperation::ChangeProfile
        | WriteOperation::ChangeNotificationSettings
        | WriteOperation::ChangeSpace
        | WriteOperation::ChangeSpaceRoleCap
        | WriteOperation::ChangeTask
        | WriteOperation::ChangeTenant
        | WriteOperation::ClaimTask
        | WriteOperation::CompleteAgentFile
        | WriteOperation::RemoveFile
        | WriteOperation::RestoreFile
        | WriteOperation::CreateAccount
        | WriteOperation::CreateToken
        | WriteOperation::RevokeToken
        | WriteOperation::CreateCliSignIn
        | WriteOperation::DeleteCliSignIn
        | WriteOperation::AddComment
        | WriteOperation::AddPin
        | WriteOperation::ChangeGoal
        | WriteOperation::MakeGoalStanding
        | WriteOperation::ChangeGoalGates
        | WriteOperation::AddFileTexts
        | WriteOperation::AddRenditions
        | WriteOperation::ChangeGoalHealth
        | WriteOperation::AddGoalPeriods
        | WriteOperation::DropGoal
        | WriteOperation::ApproveGoal
        | WriteOperation::DeclineGoal
        | WriteOperation::ProposeGoal
        | WriteOperation::ProposeGoalChange
        | WriteOperation::ConfirmGoal
        | WriteOperation::AckGoal
        | WriteOperation::AnswerGoal
        | WriteOperation::AcceptGoal
        | WriteOperation::OfferGoal
        | WriteOperation::BlockGoal
        | WriteOperation::NotYetGoal
        | WriteOperation::AddFinding
        | WriteOperation::AddRound
        | WriteOperation::AddGoalUpdate
        | WriteOperation::AddSpendReport
        | WriteOperation::RevisePlan
        | WriteOperation::JoinGoal
        | WriteOperation::PursueGoal
        | WriteOperation::BindGoal
        | WriteOperation::ReleaseGoal
        | WriteOperation::ReopenGoal
        | WriteOperation::SetGoal
        | WriteOperation::MovePin
        | WriteOperation::RemovePin
        | WriteOperation::ChangeSpaceLayout
        | WriteOperation::ChangeSpaceTemplate
        | WriteOperation::RestoreSpaceLayout
        | WriteOperation::HideSetupCard
        | WriteOperation::DismissSetupCard
        | WriteOperation::EraseRecordField
        | WriteOperation::EraseKnowledge
        | WriteOperation::RemoveComment
        | WriteOperation::DeleteComment
        | WriteOperation::EditComment
        | WriteOperation::CreateKnowledgeEntry
        | WriteOperation::CreateSession
        | WriteOperation::CreateSetupLink
        | WriteOperation::CreateConfirmLink
        | WriteOperation::CreateTask
        | WriteOperation::CreateTenant
        | WriteOperation::DeclinePersonalContextProposal
        | WriteOperation::DeleteAccount
        | WriteOperation::DeleteFile
        | WriteOperation::DeleteExpiredAccountLinks
        | WriteOperation::DeleteExpiredAuthorizationCodes
        | WriteOperation::DeleteExpiredDeviceSignInRequests
        | WriteOperation::DeleteExpiredSignIns
        | WriteOperation::DeleteKnowledgeEntry
        | WriteOperation::DeletePersonalContext
        | WriteOperation::AddAccountEvent
        | WriteOperation::ChangeSession
        | WriteOperation::DeleteSession
        | WriteOperation::DeleteSpace
        | WriteOperation::DeleteReplacedRefreshTokens
        | WriteOperation::DeleteTask
        | WriteOperation::DeleteTenant
        | WriteOperation::DeleteUnusedClients
        | WriteOperation::CancelTask
        | WriteOperation::RemoveTaskBlocker
        | WriteOperation::ChangeAccountStop
        | WriteOperation::ChangeLapsedClaims
        | WriteOperation::ChangeQuietFlags
        | WriteOperation::EndAbandonedStores
        | WriteOperation::AddExportContents
        | WriteOperation::CreateExport
        | WriteOperation::DeleteReadyExports
        | WriteOperation::RevokeExports
        | WriteOperation::FinishTask
        | WriteOperation::LinkFile
        | WriteOperation::ReportFile
        | WriteOperation::WithdrawReport
        | WriteOperation::MarkInboxRead
        | WriteOperation::MarkSeen
        | WriteOperation::AddMute
        | WriteOperation::RemoveMute
        | WriteOperation::AddHomeOpen
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeViewChoice
        | WriteOperation::ChangeConnectTool
        | WriteOperation::ChangeHomePins
        | WriteOperation::ChangeHomeTemplate
        | WriteOperation::CreateHomeLayout
        | WriteOperation::HideHomeSuggestion
        | WriteOperation::RestoreHomeLayout
        | WriteOperation::PassPersonRequest
        | WriteOperation::ProposePersonalContext
        | WriteOperation::RefuseAgentFile
        | WriteOperation::RegisterAgentFile
        | WriteOperation::RejectPersonRequest
        | WriteOperation::DismissKnowledge
        | WriteOperation::NotMeKnowledge
        | WriteOperation::NotMeRequest
        | WriteOperation::NotMeTask
        | WriteOperation::RemoveMember
        | WriteOperation::RemovePerson
        | WriteOperation::AcceptTask
        | WriteOperation::DeclineTask
        | WriteOperation::ReturnTask
        | WriteOperation::ReviewTask
        | WriteOperation::WithdrawRequest
        | WriteOperation::RevisePersonRequest
        | WriteOperation::RollBackKnowledgeEntry
        | WriteOperation::SetPersonalContext
        | WriteOperation::StartTask
        | WriteOperation::SubmitPersonRequest
        | WriteOperation::VerifyTask => false,
    }
}

fn space_caller<'a>(ask: &WriteAsk<'a>) -> Result<&'a Caller> {
    ask.caller
        .context("a space increase is a tenant write, which has a caller")
}

async fn space_refusal<C: ConnectionTrait>(
    connection: &C,
    ask: &WriteAsk<'_>,
) -> Result<Option<Refusal>> {
    let caller = space_caller(ask)?;
    if caller.tenant_kind == TenantKind::Personal {
        return Ok(None);
    }
    // A preview can race with tenant deletion.
    match require_live_tenant(connection, &caller.tenant_id).await {
        Ok(()) => (),
        Err(TenantError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let settings = space_settings(connection).await?;
    if ask.operation == WriteOperation::CreateSpace
        && let SpaceCreators::People { person_ids } = settings.creators()?
        && !person_ids.iter().any(|id| id == caller.person_id())
    {
        return Ok(Some(Refusal {
            kind: RefusalKind::Rule,
            code: "access.role_not_allowed",
            sentence: message!(messages, "core-access-role-not-allowed-space-creators"),
            members: Default::default(),
        }));
    }
    let Some(max) = settings.max_spaces else {
        return Ok(None);
    };
    let count = match active_space_count_in(connection, &caller.tenant_id).await {
        Ok(count) => count,
        Err(SpaceAccessError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if count < u64::try_from(max)? {
        return Ok(None);
    }
    Ok(Some(Refusal {
        kind: RefusalKind::Limit,
        code: "space.limit_reached",
        sentence: message!(
            messages,
            "core-space-limit-reached",
            max = MessageValue::Count(max)
        ),
        members: Default::default(),
    }))
}

// server_setting belongs to lorebay-server's schema; naming it here keeps Core off lorebay-server.
async fn space_settings<C: ConnectionTrait>(connection: &C) -> Result<SpaceSettings> {
    let query = Query::select()
        .columns([ServerSetting::MaxSpaces, ServerSetting::SpaceCreators])
        .from(ServerSetting::Table)
        .and_where(Expr::col(ServerSetting::Singleton).eq(true))
        .to_owned();
    SpaceSettings::find_by_statement(connection.get_database_backend().build(&query))
        .one(connection)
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
