use crate::StorageOrigin;
use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use std::time::Duration;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::id::decode_task_id;
use crate::domain::stored::stored_id;
use crate::domain::tenant_space;
use crate::entity::space;
use crate::members::sponsor_may_join_open;
use crate::repository::{
    AgentFileRepository, KnowledgeProposalRepository, KnowledgeRepository, MemberRepository,
    PersonRequestRepository, SpaceRepository, TaskRepository, TenantRepository,
};
use crate::{
    ActorChannel, Allowance, Caller, Entitlements, EntitlementsCapabilities, FreedBytes, Limit,
    LimitSubject, OrgRole, PersonAddVia, Preview, SpaceAccessError, StoreAsk, TenantKind, WriteAsk,
    WriteOperation, valid_link_token,
};

/// Allows or refuses each call before Core locks a row. An agent's join first locks its sponsor's account, tenant and link.
/// An agent's create asks its join too, after its own locks and any naming of the agent, before it writes the space.
/// It answers from rows only: it writes nothing, makes no outside call, and locks nothing
/// except in `removal_needs_fresh_sign_in`, which may lock its own rows on the removal's transaction.
/// Namespace All marks have an early policy check. Each `MarkSeen` space check runs under the caller, space and member locks.
/// `JoinSpace` preflight and write pass the requested target before resolving the space; direct agent `CreateSpace` asks `CallerPolicy` as the sponsor and `Entitlements::allow` with the acting agent.
pub trait CallerPolicy: Send + Sync {
    /// The longest life of a newly created personal token; `None` leaves its requested life unchanged.
    fn longest_token_life<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Option<Duration>>> {
        ready(Ok(None)).boxed()
    }

    /// Answers the namespace permissions in the read transaction, including any Host permissions.
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>>;

    fn allow_account<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _call: &'a AccountCall,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }

    /// Token verification asks `Read("verify_personal_token")` before any route runs;
    /// only `TokenHeld` pauses that credential, with other answers left to the call's own check.
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>>;

    /// Answers in call order. Before enabling comments, Hosts with per-call database reads must
    /// override this to batch roles and permissions in chunks on this transaction without extra locks or pool calls.
    fn allow_batch<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        calls: &'a [CallContext<'a>],
    ) -> BoxFuture<'a, Result<Vec<Allowance>>> {
        async move {
            let mut answers = Vec::with_capacity(calls.len());
            for call in calls {
                answers.push(self.allow(transaction, call).await?);
            }
            Ok(answers)
        }
        .boxed()
    }

    /// Whether Open spaces the caller isn't in are discovered by Open visibility alone.
    /// Asked once per call that needs it, in that read's transaction. Defaults to `true`.
    /// Setup-link reads may pass no org role and a new person ID for an account not yet in the org.
    fn sees_open_spaces<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(true)).boxed()
    }

    /// Whether this removal, leaving included, needs a fresh sign-in; default none.
    /// Asked on the removal's transaction after its write allowance and before the sign-in check;
    /// rows the server locks before the sign-in may be locked here. Writes nothing and makes no outside call.
    fn removal_needs_fresh_sign_in<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _person_id: &'a str,
    ) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(false)).boxed()
    }
}

/// A person's account read or write, with no org or space scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountCall {
    pub account_id: Uuid,
    pub operation: CallOperation,
    pub channel: ActorChannel,
}

/// Allows every call and returns OSS role permissions; as Entitlements it allows every write and store, previews nothing and reports no limits.
pub struct AllowAll;

/// A call as its caller makes it, before Core reads anything of it. The caller's tenant is the call's tenant.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CallContext<'a> {
    pub caller: &'a Caller,
    pub operation: CallOperation,
    /// The original call target. Reads can find its space with `space_of_target`.
    pub target: CallTarget<'a>,
    /// The space planned for a write, when the caller can see it.
    /// A person's `JoinSpace` first asks with no resolved space.
    #[builder(default = None)]
    pub space: Option<&'a TargetSpace>,
    #[builder(default = None)]
    pub person_add: Option<PersonAddVia>,
    #[builder(default = false)]
    pub new_agent: bool,
    /// The server's request kind, when an `ApproveRequest` is asked again about its request.
    #[builder(default = None)]
    pub host_kind: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallOperation {
    /// A read's catalog name, such as `list_tasks`.
    Read(&'static str),
    Write(WriteOperation),
}

/// What a call names, as it names it, before Core reads anything of the call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallTarget<'a> {
    AgentJoin {
        space: &'a str,
        name: &'a str,
    },
    /// The call names no space or object, such as `list_spaces`, `create_space` or a tenant's write.
    None,
    /// An object a space holds, by its kind and ID, where the call names no space.
    Object(TargetKind, &'a str),
    /// A short link's token, for get_link.
    ShortLink(&'a str),
    /// A space by its slug or ID, as the call names it; a call that names a space and an object in it targets the space.
    Space(&'a str),
}

impl CallTarget<'_> {
    /// Parses the primary target UUID from a raw `CallTarget`, decoding Crockford Base32 task IDs.
    pub fn primary_uuid(&self) -> Option<Uuid> {
        match self {
            Self::Object(TargetKind::Task, id) => decode_task_id(id),
            Self::Object(_, id) | Self::Space(id) => Uuid::parse_str(id).ok(),
            Self::AgentJoin { .. } | Self::None | Self::ShortLink(_) => None,
        }
    }
}

pub(crate) fn target_uuid_for_operation(
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Option<Uuid> {
    if operation == WriteOperation::CompleteAgentFile {
        return None;
    }
    match target {
        CallTarget::Object(_, _) => target.primary_uuid(),
        CallTarget::Space(_) if operation.targets_space() => target.primary_uuid(),
        CallTarget::AgentJoin { .. }
        | CallTarget::None
        | CallTarget::ShortLink(_)
        | CallTarget::Space(_) => None,
    }
}

/// The kind of object a call target names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetKind {
    File,
    Goal,
    KnowledgeEntry,
    KnowledgeProposal,
    Request,
    Suggestion,
    Task,
}

/// A call target's space, as `space_of_target` answers it.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TargetSpace {
    pub id: String,
    pub name: String,
}

impl CallerPolicy for AllowAll {
    fn allow_batch<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        calls: &'a [CallContext<'a>],
    ) -> BoxFuture<'a, Result<Vec<Allowance>>> {
        ready(Ok(vec![Allowance::Allowed; calls.len()])).boxed()
    }

    fn permissions<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        let permissions: &[&str] = match (caller.tenant_kind, caller.org_role) {
            (TenantKind::Org, Some(OrgRole::Admin)) => &[
                "read_tenant",
                "manage_tenant",
                "manage_members",
                "manage_agents",
                "read_audit_log",
                "export_org",
                "read_content",
                "write_content",
            ],
            (TenantKind::Org, Some(OrgRole::Member)) => {
                &["read_tenant", "read_content", "write_content"]
            }
            (TenantKind::Personal, _) => &[
                "read_tenant",
                "manage_agents",
                "read_content",
                "write_content",
            ],
            (TenantKind::Org, None) => {
                return ready(Err(anyhow::anyhow!("missing org role"))).boxed();
            }
        };
        ready(Ok(permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect()))
        .boxed()
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }
}

impl Entitlements for AllowAll {
    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        ready(Ok(Allowance::Allowed)).boxed()
    }

    fn audit_enabled<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        ready(Ok(false)).boxed()
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[],
        }
    }

    fn limits<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        ready(Ok(Vec::new())).boxed()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "exhaustive write-operation registry keeps every operation explicit"
    )]
    fn preview<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        match ask.operation {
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
            | WriteOperation::UpToDateKnowledge
            | WriteOperation::ArchiveSpace
            | WriteOperation::ChangeSpaceHold
            | WriteOperation::RestoreSpace
            | WriteOperation::ReviewDateKnowledge
            | WriteOperation::RotateJoinCode
            | WriteOperation::RuleKnowledge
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
            | WriteOperation::RemoveFile
            | WriteOperation::RestoreFile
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
            | WriteOperation::CreateSpace
            | WriteOperation::CreateTask
            | WriteOperation::CreateTenant
            | WriteOperation::DeleteAccount
            | WriteOperation::DeleteFile
            | WriteOperation::DeleteExpiredAccountLinks
            | WriteOperation::DeleteExpiredAuthorizationCodes
            | WriteOperation::DeleteExpiredDeviceSignInRequests
            | WriteOperation::DeleteExpiredSignIns
            | WriteOperation::DeclinePersonalContextProposal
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
            | WriteOperation::VerifyTask => ready(Ok(Preview::default())).boxed(),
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

impl From<&'static str> for CallOperation {
    fn from(name: &'static str) -> Self {
        Self::Read(name)
    }
}

impl From<WriteOperation> for CallOperation {
    fn from(operation: WriteOperation) -> Self {
        Self::Write(operation)
    }
}

/// The space a target names or holds, with its name, when the caller is in it at any role or an agent's join would add its sponsor to it.
/// An agent is in its sponsor's spaces.
/// `None` for no target, an unknown, malformed or foreign target, a key, or a deleted tenant; it locks and writes nothing.
pub async fn space_of_target(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<Option<TargetSpace>> {
    if target == CallTarget::None {
        return Ok(None);
    }
    // The policy asks before Core checks that the tenant is live, so a deleted tenant answers none here.
    let tenants = TenantRepository::builder().connection(transaction).build();
    if tenants.by_id(&caller.tenant_id).await?.is_none() {
        return Ok(None);
    }
    let space = target_space_row(transaction, caller, target).await?;
    visible_target_space(transaction, caller, target, space.as_ref()).await
}

pub(crate) async fn visible_target_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: CallTarget<'_>,
    space: Option<&space::Model>,
) -> Result<Option<TargetSpace>> {
    let Some(space) = space else {
        return Ok(None);
    };
    let id = space.id.to_string();
    let member = MemberRepository::builder()
        .connection(transaction)
        .build()
        .any_by_space_and_account(&id, caller.person_id())
        .await?;
    let active = member.as_ref().is_some_and(|row| row.state == "active");
    let visible = if !active && matches!(target, CallTarget::AgentJoin { .. }) {
        match sponsor_may_join_open(transaction, caller, space, member.as_ref()).await {
            Ok(joinable) => joinable,
            Err(crate::SpaceAccessError::Tenant(crate::TenantError::NotFound)) => false,
            Err(error) => return Err(error.into()),
        }
    } else {
        active
    };
    Ok(visible.then(|| TargetSpace {
        id,
        name: space.name.clone(),
    }))
}

pub(crate) async fn target_space_row(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<Option<space::Model>> {
    let tenant = caller.tenant_id.as_str();
    let space_id = match target {
        CallTarget::None => None,
        CallTarget::ShortLink(token) => {
            if !valid_link_token(token) {
                return Ok(None);
            }
            return Ok(SpaceRepository::builder()
                .connection(transaction)
                .build()
                .by_link_token(token)
                .await?
                .filter(|found| Some(found.tenant_id) == stored_id(tenant)));
        }
        CallTarget::Space(space) | CallTarget::AgentJoin { space, .. } => {
            // Postgres rejects NUL in text parameters; a malformed space target answers none.
            if space.contains('\0') {
                return Ok(None);
            }
            return match tenant_space(transaction, caller, space).await {
                Ok((found, _)) => Ok(Some(found)),
                Err(SpaceAccessError::NotFound) => Ok(None),
                Err(error) => Err(error.into()),
            };
        }
        CallTarget::Object(kind, id) => {
            target_object_space_id(transaction, tenant, (kind, id), caller.is_agent()).await?
        }
    };
    let Some(space_id) = space_id else {
        return Ok(None);
    };
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&space_id.to_string())
        .await?
        .filter(|found| Some(found.tenant_id) == stored_id(tenant)))
}

async fn target_object_space_id(
    transaction: &DatabaseTransaction,
    tenant: &str,
    (kind, id): (TargetKind, &str),
    agent: bool,
) -> Result<Option<Uuid>> {
    Ok(match kind {
        TargetKind::File => {
            AgentFileRepository::builder()
                .connection(transaction)
                .build()
                .space_of(tenant, id)
                .await?
        }
        TargetKind::KnowledgeEntry => {
            KnowledgeRepository::builder()
                .connection(transaction)
                .build()
                .space_of(tenant, id, agent)
                .await?
        }
        TargetKind::KnowledgeProposal => {
            KnowledgeProposalRepository::builder()
                .connection(transaction)
                .build()
                .space_of(tenant, id)
                .await?
        }
        TargetKind::Request => {
            PersonRequestRepository::builder()
                .connection(transaction)
                .build()
                .space_of(tenant, id)
                .await?
        }
        TargetKind::Goal => crate::repository::GoalRepository::builder()
            .connection(transaction)
            .build()
            .by_id(id)
            .await?
            .filter(|goal| Some(goal.tenant_id) == stored_id(tenant))
            .map(|goal| goal.space_id),
        TargetKind::Suggestion => {
            crate::repository::MemberSuggestionRepository::builder()
                .connection(transaction)
                .build()
                .space_of(tenant, id)
                .await?
        }
        TargetKind::Task => TaskRepository::builder()
            .connection(transaction)
            .build()
            .by_random_id(id)
            .await?
            .map(|task| task.space_id),
    })
}
