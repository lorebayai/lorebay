use uuid::Uuid;

use crate::domain::stored::stored_id;
use crate::entity::space;
use crate::repository::SpaceRepository;
use crate::{SpaceAccessError, SpaceRole, Write, WriteOperation, lock_tenant_for_write};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ArchiveRule {
    Allowed,
    OwnerOnly,
    Private,
    Refuse,
    Through,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpaceEntry {
    Job,
    Other,
    Private(SpaceRole),
    Target(SpaceRole),
}

/// Checks a space after access is established and before an operation applies its own rules.
pub async fn open_space(
    write: &Write<'_>,
    space_id: Uuid,
    entry: SpaceEntry,
) -> Result<space::Model, SpaceAccessError> {
    let spaces = SpaceRepository::builder()
        .connection(write.transaction())
        .build();
    let id = space_id.to_string();
    let tenant = match write.caller() {
        Some(caller) => caller.tenant_id.clone(),
        None => spaces
            .by_id(&id)
            .await?
            .ok_or(SpaceAccessError::NotFound)?
            .tenant_id
            .to_string(),
    };
    lock_tenant_for_write(write.transaction(), &tenant).await?;
    let space = spaces.by_id(&id).await?.ok_or(SpaceAccessError::NotFound)?;
    open_locked_space(write, &tenant, &space, entry)?;
    Ok(space)
}

/// Checks a space loaded under a tenant lock that excludes archive and restore.
pub(super) fn open_locked_space(
    write: &Write<'_>,
    tenant: &str,
    space: &space::Model,
    entry: SpaceEntry,
) -> Result<(), SpaceAccessError> {
    if Some(space.tenant_id) != stored_id(tenant) {
        return Err(SpaceAccessError::NotFound);
    }
    write.check_space(&space.id.to_string())?;
    if matches!(entry, SpaceEntry::Target(_) | SpaceEntry::Private(_)) {
        write.check_planned_space(space.id)?;
    }
    if space.state == "archived" && !allows_archived(write.current_operation(), entry) {
        return Err(SpaceAccessError::Archived {
            space: space.name.clone(),
        });
    }
    write.mark_space_open(space.id)?;
    Ok(())
}

pub(super) async fn open_job_space(
    write: &Write<'_>,
    space: Uuid,
) -> Result<bool, SpaceAccessError> {
    match open_space(write, space, SpaceEntry::Job).await {
        Ok(_) => Ok(true),
        Err(SpaceAccessError::Archived { .. } | SpaceAccessError::NotFound) => Ok(false),
        Err(error) => Err(error),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
pub(crate) const fn archive_rule(operation: WriteOperation) -> ArchiveRule {
    use WriteOperation::*;

    match operation {
        AddExportContents
        | AddPerson
        | ArchiveSpace
        | ChangeNotificationSettings
        | ChangePerson
        | ChangePersonGrants
        | ChangeProfile
        | ChangeTenant
        | CreateAccount
        | CreateAgentSignIn
        | CreateCliSignIn
        | CreateExport
        | CreateSession
        | CreateSetupLink
        | CreateConfirmLink
        | CreateTenant
        | DeleteAccount
        | DeleteExpiredAuthorizationCodes
        | DeleteExpiredConsentHandOffs
        | DeleteExpiredDeviceSignInRequests
        | DeleteExpiredSignIns
        | DeleteReadyExports
        | DeleteReplacedRefreshTokens
        | DeleteSession
        | DeleteTenant
        | DeleteUnusedClients
        | DisconnectAgent
        | DisconnectSignIn
        | EndAbandonedStores
        | MarkInboxRead
        | MarkUnusedAgentSignIn
        | RemovePerson
        | RestoreSpace => ArchiveRule::Through,
        // The tenant cap governs archived memberships because the effective Owner can restore.
        ChangeSpaceRoleCap => ArchiveRule::Allowed,
        DeleteAgentFile => ArchiveRule::OwnerOnly,
        ApprovePersonalContextProposal
        | DeclinePersonalContextProposal
        | DeletePersonalContext
        | ProposePersonalContext
        | SetPersonalContext
        | SubmitPersonRequest => ArchiveRule::Private,
        AcceptTask
        | AddCheckpoint
        | AddComment
        | AddMember
        | AddRequestReminders
        | AnswerRequest
        | ApprovePersonRequest
        | ApproveRequest
        | AskApproval
        | AskQuestion
        | BindAgentSession
        | CancelTask
        | ChangeKnowledgeEntry
        | ChangeLapsedClaims
        | ChangeMember
        | ChangeQuietFlags
        | ChangeSpace
        | ChangeTask
        | ClaimTask
        | CompleteAgentFile
        | CreateKnowledgeEntry
        | CreateSpace
        | CreateTask
        | DeclineAgent
        | DeclineRequest
        | DeclineTask
        | DeleteComment
        | DeleteKnowledgeEntry
        | DeleteTask
        | EditComment
        | FinishTask
        | JoinSpace
        | JoinSpaceAsOwner
        | LinkFile
        | OkAgent
        | PassPersonRequest
        | RecordRequestPickup
        | RecordSpaceContextDelivery
        | RefuseAgentFile
        | RegisterAgentFile
        | RejectPersonRequest
        | RemoveAgent
        | RemoveMember
        | ReturnTask
        | ReviewTask
        | RevisePersonRequest
        | RollBackKnowledgeEntry
        | RotateJoinCode
        | RuleKnowledge
        | StartTask
        | VerifyTask
        | WithdrawPersonRequest
        | WithdrawRequest => ArchiveRule::Refuse,
    }
}

const fn allows_archived(operation: Option<WriteOperation>, entry: SpaceEntry) -> bool {
    let Some(operation) = operation else {
        return false;
    };
    match archive_rule(operation) {
        ArchiveRule::OwnerOnly => matches!(entry, SpaceEntry::Target(SpaceRole::Owner)),
        ArchiveRule::Private => {
            matches!(entry, SpaceEntry::Private(_))
                && matches!(
                    operation,
                    WriteOperation::DeclinePersonalContextProposal
                        | WriteOperation::DeletePersonalContext
                )
        }
        ArchiveRule::Refuse => false,
        ArchiveRule::Allowed | ArchiveRule::Through => true,
    }
}
