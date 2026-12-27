use std::collections::{BTreeSet, HashMap};

use uuid::Uuid;

use super::space_access::AuthorizedSpace;
use crate::domain::stored::stored_id;
use crate::entity::{space, space_hold};
use crate::repository::{SpaceRepository, active_space_holds};
use crate::{Caller, SpaceAccessError, SpaceRole, Write, WriteOperation, lock_tenant_for_write};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ArchiveRule {
    Allowed,
    OwnerOnly,
    Private,
    Refuse,
    Through,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum HoldRule {
    Allowed,
    LeadOnly,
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
            .live_by_id(&id)
            .await?
            .ok_or(SpaceAccessError::NotFound)?
            .tenant_id
            .to_string(),
    };
    lock_tenant_for_write(write.transaction(), &tenant).await?;
    let space = spaces
        .live_by_id(&id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let hold = space_hold_at(write.transaction(), &space).await?;
    open_locked_space(write, &tenant, &space, hold.as_ref(), entry)?;
    Ok(space)
}

/// A lead can switch a held Private space to Open to bring it within a limit.
pub(super) async fn open_space_for_visibility_change(
    write: &Write<'_>,
    caller: &Caller,
    authorized: &AuthorizedSpace,
) -> Result<(), SpaceAccessError> {
    let space = &authorized.space;
    let hold = if write.current_operation() == Some(WriteOperation::ChangeSpace)
        && space.visibility.as_deref() == Some(crate::SpaceVisibility::Private.as_str())
    {
        None
    } else {
        space_hold_at(write.transaction(), space).await?
    };
    open_locked_space(
        write,
        &caller.tenant_id,
        space,
        hold.as_ref(),
        SpaceEntry::Target(authorized.role),
    )
}

pub(crate) async fn space_hold_at<C: sea_orm::ConnectionTrait>(
    connection: &C,
    space: &space::Model,
) -> Result<Option<space_hold::Model>, sea_orm::DbErr> {
    Ok(
        active_space_holds(connection, [(space.tenant_id, space.id)])
            .await?
            .remove(&space.id),
    )
}

pub(crate) async fn open_spaces(
    write: &Write<'_>,
    ids: &[Uuid],
    entry: SpaceEntry,
) -> Result<(), SpaceAccessError> {
    open_spaces_for(write, ids, entry, None).await
}

pub(super) async fn open_spaces_for(
    write: &Write<'_>,
    ids: &[Uuid],
    entry: SpaceEntry,
    caller: Option<&Caller>,
) -> Result<(), SpaceAccessError> {
    if ids.is_empty() {
        return Ok(());
    }
    let repo = SpaceRepository::builder()
        .connection(write.transaction())
        .build();
    let tenants = match write.caller() {
        Some(caller) => BTreeSet::from([caller.tenant_id.clone()]),
        None => repo
            .live_by_ids(ids.iter().map(ToString::to_string).collect())
            .await?
            .into_iter()
            .map(|space| space.tenant_id.to_string())
            .collect(),
    };
    for tenant in &tenants {
        lock_tenant_for_write(write.transaction(), tenant).await?;
    }
    let mut spaces: HashMap<_, _> = repo
        .live_by_ids(ids.iter().map(ToString::to_string).collect())
        .await?
        .into_iter()
        .map(|space| (space.id, space))
        .collect();
    let holds = active_space_holds(
        write.transaction(),
        spaces.values().map(|row| (row.tenant_id, row.id)),
    )
    .await?;
    for id in ids.iter().copied().collect::<BTreeSet<_>>() {
        let row = spaces.remove(&id).ok_or(SpaceAccessError::NotFound)?;
        let tenant = row.tenant_id.to_string();
        if !tenants.contains(&tenant) {
            return Err(SpaceAccessError::NotFound);
        }
        match open_locked_space(write, &tenant, &row, holds.get(&id), entry) {
            Err(SpaceAccessError::Held { reason, sentence }) => {
                return match caller {
                    Some(caller) => visible_hold_refusal(write, caller, ids, &holds).await,
                    None => Err(SpaceAccessError::Held { reason, sentence }),
                };
            }
            result => result?,
        }
    }
    Ok(())
}

async fn visible_hold_refusal(
    write: &Write<'_>,
    caller: &Caller,
    ids: &[Uuid],
    holds: &HashMap<Uuid, space_hold::Model>,
) -> Result<(), SpaceAccessError> {
    let blocked: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| holds.contains_key(id))
        .collect();
    let roles =
        super::space_access::readable_space_roles(write.transaction(), caller, &blocked).await?;
    Err(blocked
        .iter()
        .find(|id| roles.contains_key(id))
        .map_or(SpaceAccessError::NotFound, |id| {
            holds[id].refusal(&write.state().settings().catalogs)
        }))
}

/// Checks a space loaded under a tenant lock that excludes archive and restore.
pub(super) fn open_locked_space(
    write: &Write<'_>,
    tenant: &str,
    space: &space::Model,
    active_hold: Option<&space_hold::Model>,
    entry: SpaceEntry,
) -> Result<(), SpaceAccessError> {
    if Some(space.tenant_id) != stored_id(tenant) {
        return Err(SpaceAccessError::NotFound);
    }
    write.check_space(&space.id.to_string())?;
    if matches!(entry, SpaceEntry::Target(_) | SpaceEntry::Private(_)) {
        write.check_planned_space(space.id)?;
    }
    if space.state == "archived"
        && write.archived_removal != Some(space.id)
        && !allows_archived(write.current_operation(), entry)
    {
        return Err(SpaceAccessError::Archived {
            space: space.name.clone(),
        });
    }
    if let Some(hold) = active_hold
        && !allows_held(write.current_operation(), entry)
    {
        return Err(hold.refusal(&write.state().settings().catalogs));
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
        Err(
            SpaceAccessError::Archived { .. }
            | SpaceAccessError::Held { .. }
            | SpaceAccessError::NotFound,
        ) => Ok(false),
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
        | ChangeAppearance
        | ChangeNotificationSettings
        | ChangePerson
        | ChangePersonGrants
        | ChangePassword
        | ChangeProfile
        | ChangeSpaceHold
        | ChangeTenant
        | CreateAccount
        | AddRun
        | CreateAgentSignIn
        | CreateCliSignIn
        | DeleteCliSignIn
        | CreateExport
        | CreateSession
        | CreateSetupLink
        | CreateConfirmLink
        | CreateTenant
        | DeleteAccount
        | DeleteExpiredAccountLinks
        | DeleteExpiredAuthorizationCodes
        | DeleteExpiredConsentHandOffs
        | DeleteExpiredDeviceSignInRequests
        | DeleteExpiredSignIns
        | DeleteReadyExports
        | RevokeExports
        | DeleteReplacedRefreshTokens
        | AddAccountEvent
        | ChangeSession
        | DeleteSession
        | DeleteTenant
        | DeleteUnusedClients
        | DisconnectAgent
        | DisconnectSignIn
        | EndAbandonedStores
        | AddRenditions
        | MarkInboxRead
        | MarkSeen
        | AddHomeOpen
        | ChangeHomeLayout
        | ChangeViewChoice
        | ChangeConnectTool
        | ChangeHomePins
        | ChangeHomeTemplate
        | CreateHomeLayout
        | HideHomeSuggestion
        | RestoreHomeLayout
        | MarkUnusedAgentSignIn
        | RemovePerson
        | RestoreSpace => ArchiveRule::Through,
        DeleteSpace => ArchiveRule::Allowed,
        // The tenant cap governs archived memberships because the effective Owner can restore.
        ChangeSpaceRoleCap => ArchiveRule::Allowed,
        DeleteAgentFile | RemoveComment => ArchiveRule::OwnerOnly,
        ApprovePersonalContextProposal
        | DeclinePersonalContextProposal
        | DeletePersonalContext
        | ProposePersonalContext
        | SetPersonalContext
        | SubmitPersonRequest => ArchiveRule::Private,
        AcceptTask
        | AddCheckpoint
        | AddComment
        | AddPin
        | ChangeGoal
        | ChangeGoalGates
        | ChangeGoalHealth
        | DropGoal
        | ApproveGoal
        | DeclineGoal
        | ProposeGoal
        | ConfirmGoal
        | NotYetGoal
        | AddFinding
        | AddRound
        | RevisePlan
        | JoinGoal
        | PursueGoal
        | BindGoal
        | ReleaseGoal
        | ReopenGoal
        | SetGoal
        | MovePin
        | RemovePin
        | ChangeSpaceLayout
        | ChangeSpaceTemplate
        | RestoreSpaceLayout
        | HideSetupCard
        | DismissSetupCard
        | AddMember
        | AddRequestReminders
        | AnswerRequest
        | ApprovePersonRequest
        | ApproveRequest
        | AskApproval
        | AskQuestion
        | BindAgentSession
        | CancelTask
        | ChangeAccountStop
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
        | LeaveSpace
        | LinkFile
        | OkAgent
        | PassPersonRequest
        | RecordRequestPickup
        | MarkRequestOpened
        | RecordSpaceContextDelivery
        | CreateStepUp
        | RecordStepUpOpener
        | RefuseAgentFile
        | RegisterAgentFile
        | RejectPersonRequest
        | DismissKnowledge
        | NotMeKnowledge
        | NotMeRequest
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

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
pub(crate) const fn hold_rule(operation: WriteOperation) -> HoldRule {
    use WriteOperation::*;
    match operation {
        AddExportContents
        | AddPerson
        | ChangeAppearance
        | ChangeNotificationSettings
        | ChangePerson
        | ChangePersonGrants
        | ChangePassword
        | ChangeProfile
        | ChangeSpaceHold
        | ChangeTenant
        | CreateAccount
        | AddRun
        | CreateAgentSignIn
        | CreateCliSignIn
        | DeleteCliSignIn
        | CreateConfirmLink
        | CreateSession
        | CreateSetupLink
        | CreateTenant
        | DeleteAccount
        | DeleteExpiredAccountLinks
        | DeleteExpiredAuthorizationCodes
        | DeleteExpiredConsentHandOffs
        | DeleteExpiredDeviceSignInRequests
        | DeleteExpiredSignIns
        | DeleteReadyExports
        | RevokeExports
        | DeleteReplacedRefreshTokens
        | AddAccountEvent
        | ChangeSession
        | DeleteSession
        | DeleteTenant
        | DeleteUnusedClients
        | DisconnectAgent
        | DisconnectSignIn
        | EndAbandonedStores
        | AddRenditions
        | MarkInboxRead
        | MarkSeen
        | AddHomeOpen
        | ChangeHomeLayout
        | ChangeViewChoice
        | ChangeConnectTool
        | ChangeHomePins
        | ChangeHomeTemplate
        | CreateHomeLayout
        | HideHomeSuggestion
        | RestoreHomeLayout
        | MarkUnusedAgentSignIn
        | RemovePerson => HoldRule::Through,
        ArchiveSpace
        | BindAgentSession
        | ChangeSpaceRoleCap
        | CreateExport
        | DeleteSpace
        | RecordSpaceContextDelivery
        | RemoveComment
        | RemoveMember => HoldRule::Allowed,
        DeleteAgentFile => HoldRule::LeadOnly,
        ApprovePersonalContextProposal
        | DeclinePersonalContextProposal
        | DeletePersonalContext
        | ProposePersonalContext
        | SetPersonalContext
        | SubmitPersonRequest => HoldRule::Private,
        AcceptTask
        | AddCheckpoint
        | AddComment
        | AddMember
        | AddPin
        | ChangeGoal
        | ChangeGoalGates
        | ChangeGoalHealth
        | DropGoal
        | ApproveGoal
        | DeclineGoal
        | ProposeGoal
        | ConfirmGoal
        | NotYetGoal
        | AddFinding
        | AddRound
        | RevisePlan
        | JoinGoal
        | PursueGoal
        | BindGoal
        | ReleaseGoal
        | ReopenGoal
        | SetGoal
        | AddRequestReminders
        | AnswerRequest
        | ApprovePersonRequest
        | ApproveRequest
        | AskApproval
        | AskQuestion
        | CancelTask
        | ChangeAccountStop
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
        | LeaveSpace
        | LinkFile
        | MovePin
        | OkAgent
        | PassPersonRequest
        | RecordRequestPickup
        | MarkRequestOpened
        | CreateStepUp
        | RecordStepUpOpener
        | RefuseAgentFile
        | RegisterAgentFile
        | RejectPersonRequest
        | DismissKnowledge
        | NotMeKnowledge
        | NotMeRequest
        | RemoveAgent
        | RemovePin
        | ChangeSpaceLayout
        | ChangeSpaceTemplate
        | RestoreSpaceLayout
        | HideSetupCard
        | DismissSetupCard
        | RestoreSpace
        | ReturnTask
        | ReviewTask
        | RevisePersonRequest
        | RollBackKnowledgeEntry
        | RotateJoinCode
        | RuleKnowledge
        | StartTask
        | VerifyTask
        | WithdrawPersonRequest
        | WithdrawRequest => HoldRule::Refuse,
    }
}

const fn allows_held(operation: Option<WriteOperation>, entry: SpaceEntry) -> bool {
    let Some(operation) = operation else {
        return false;
    };
    match hold_rule(operation) {
        HoldRule::Allowed | HoldRule::Through => true,
        HoldRule::LeadOnly => matches!(
            entry,
            SpaceEntry::Target(SpaceRole::Owner | SpaceRole::Admin)
        ),
        HoldRule::Private => {
            matches!(entry, SpaceEntry::Private(_))
                && matches!(
                    operation,
                    WriteOperation::DeclinePersonalContextProposal
                        | WriteOperation::DeletePersonalContext
                )
        }
        HoldRule::Refuse => false,
    }
}
