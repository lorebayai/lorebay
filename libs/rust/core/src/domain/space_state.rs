use std::collections::{BTreeSet, HashMap};

use serde_json::Value;
use uuid::Uuid;

use super::control_members::stored_member;
use super::control_operations::ControlRequest;
use super::space_access::AuthorizedSpace;
use super::spaces::{SpaceChangeArguments, SpaceChanges};
use crate::domain::stored::stored_id;
use crate::entity::{space, space_hold, space_person_request};
use crate::repository::{SpaceRepository, active_space_holds};
use crate::{
    Caller, LibrarySettings, SpaceAccessError, SpaceRole, SpaceVisibility, Write, WriteOperation,
    lock_tenant_for_write,
};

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

/// The requests a hold on their space lets through, by what each carries.
#[derive(Clone, Copy)]
pub(crate) enum HeldRequest {
    /// An Approval for an operation that can bring the space back within a limit.
    Control,
    /// An Approval whose only change makes a Private space Open.
    MakesOpen,
    /// A request the server raises toward lifting the hold.
    Server,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpaceEntry {
    Job,
    Other,
    Private(SpaceRole),
    Target(SpaceRole),
}

impl HeldRequest {
    /// `None` for a request a hold refuses.
    pub(super) fn of(
        settings: &LibrarySettings,
        operation: Option<&str>,
        arguments: Option<&Value>,
        host_kind: Option<&str>,
    ) -> Option<Self> {
        match operation {
            // Deleting a space is only a person's to ask, and the other held-allowed operations have no Approval.
            Some("archive_space" | "erase_knowledge" | "delete_file" | "remove_member") => {
                Some(Self::Control)
            }
            Some("change_space") => only_opens(arguments?).then_some(Self::MakesOpen),
            Some(_) => None,
            None => settings
                .request_kinds
                .get(host_kind?)?
                .lifts_hold()
                .then_some(Self::Server),
        }
    }

    pub(super) fn of_row(
        settings: &LibrarySettings,
        row: &space_person_request::Model,
    ) -> Option<Self> {
        // Removing the person the agent asked for is their leaving, which a hold refuses.
        if row.operation.as_deref() == Some("remove_member")
            && stored_member(&ControlRequest::from(row))
                .is_some_and(|member| member.person == row.requested_by)
        {
            return None;
        }
        Self::of(
            settings,
            row.operation.as_deref(),
            row.arguments.as_ref(),
            row.host_kind.as_deref(),
        )
    }

    /// Opening a space passes only while it is Private.
    pub(super) const fn passes(self, private: bool) -> bool {
        private || !matches!(self, Self::MakesOpen)
    }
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
        && !request_passes_hold(write, space)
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

/// Lets the write's decision or ask of this request through a hold on its own space alone.
pub(super) fn carry_request(write: &mut Write<'_>, row: &space_person_request::Model) {
    if let Some(space) = row.space_id {
        let request = HeldRequest::of_row(write.state().settings(), row);
        write.carry_request(space, request);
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
        | CreateToken
        | RevokeToken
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
        | DeleteExpiredHandOffs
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
        | AddFileTexts
        | AddRenditions
        | MarkInboxRead
        | MarkSeen
        | AddMute
        | RemoveMute
        | AddHomeOpen
        | ChangeHomeLayout
        | ChangeViewChoice
        | ChangeConnectTool
        | ChangeHomePins
        | ChangeHomeTemplate
        | CreateHomeLayout
        | RecordSuggestionPickup
        | HideHomeSuggestion
        | RestoreHomeLayout
        | MarkUnusedAgentSignIn
        | RemovePerson
        | RestoreSpace => ArchiveRule::Through,
        DeleteSpace | RecordKeyOutcome | RecordRequestPickup => ArchiveRule::Allowed,
        // The tenant cap governs archived memberships because the effective Owner can restore.
        ChangeSpaceRoleCap => ArchiveRule::Allowed,
        DeleteFile | EraseKnowledge | EraseRecordField | RemoveComment => ArchiveRule::OwnerOnly,
        ApprovePersonalContextProposal
        | DeclinePersonalContextProposal
        | DeletePersonalContext
        | ProposePersonalContext
        | SetPersonalContext
        | SubmitPersonRequest => ArchiveRule::Private,
        CorrectSuggestion
        | ReadBackSuggestion
        | SuggestGoal
        | SuggestTask
        | WithdrawSuggestion
        | AddressSuggestion
        | DeclineSuggestion
        | AcceptTask
        | AddCheckpoint
        | AddComment
        | AddPin
        | ChangeGoal
        | MakeGoalStanding
        | ChangeGoalGates
        | ChangeGoalHealth
        | AddGoalPeriods
        | DropGoal
        | ApproveGoal
        | DeclineGoal
        | ProposeGoal
        | ProposeGoalChange
        | ConfirmGoal
        | AckGoal
        | AnswerGoal
        | AcceptGoal
        | OfferGoal
        | BlockGoal
        | NotYetGoal
        | AddFinding
        | AddRound
        | AddGoalUpdate
        | AddSpendReport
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
        | AskSponsor
        | BindAgentSession
        | CancelTask
        | RemoveTaskBlocker
        | ChangeAccountStop
        | ChangeKnowledgeEntry
        | AttachKnowledge
        | ChangeLapsedClaims
        | ChangeMember
        | ChangeQuietFlags
        | ChangeSpace
        | ChangeTask
        | ClaimTask
        | CompleteAgentFile
        | RemoveFile
        | RestoreFile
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
        | JoinOrg
        | JoinSpace
        | JoinSpaceAsOwner
        | LeaveSpace
        | LinkFile
        | ReportFile
        | WithdrawReport
        | OkAgent
        | PassPersonRequest
        | HandOffRequest
        | ReassignRequest
        | ViewKnowledge
        | MarkRequestOpened
        | RecordSpaceContextDelivery
        | CreateStepUp
        | RecordKnowledgeReads
        | RecordStepUpOpener
        | RefuseAgentFile
        | RegisterAgentFile
        | RejectPersonRequest
        | DismissKnowledge
        | NotMeKnowledge
        | NotMeRequest
        | NotMeTask
        | RemoveAgent
        | RemoveMember
        | ReturnTask
        | ReviewDateKnowledge
        | ReviewTask
        | RevisePersonRequest
        | RollBackKnowledgeEntry
        | RotateJoinCode
        | RuleKnowledge
        | StartTask
        | UpToDateKnowledge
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
        | CreateToken
        | RevokeToken
        | CreateCliSignIn
        | DeleteCliSignIn
        | CreateConfirmLink
        | CreateSession
        | CreateSetupLink
        | CreateTenant
        | DeleteAccount
        | DeleteExpiredAccountLinks
        | DeleteExpiredAuthorizationCodes
        | DeleteExpiredHandOffs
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
        | AddFileTexts
        | AddRenditions
        | MarkInboxRead
        | MarkSeen
        | AddMute
        | RemoveMute
        | AddHomeOpen
        | ChangeHomeLayout
        | ChangeViewChoice
        | ChangeConnectTool
        | ChangeHomePins
        | ChangeHomeTemplate
        | CreateHomeLayout
        | RecordSuggestionPickup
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
        | EraseKnowledge
        | EraseRecordField
        | RemoveComment
        | RemoveMember => HoldRule::Allowed,
        DeleteFile => HoldRule::LeadOnly,
        ApprovePersonalContextProposal
        | DeclinePersonalContextProposal
        | DeletePersonalContext
        | ProposePersonalContext
        | SetPersonalContext
        | SubmitPersonRequest => HoldRule::Private,
        CorrectSuggestion
        | ReadBackSuggestion
        | SuggestGoal
        | SuggestTask
        | WithdrawSuggestion
        | AddressSuggestion
        | DeclineSuggestion
        | AcceptTask
        | AddCheckpoint
        | AddComment
        | AddMember
        | AddPin
        | ChangeGoal
        | MakeGoalStanding
        | ChangeGoalGates
        | ChangeGoalHealth
        | AddGoalPeriods
        | DropGoal
        | ApproveGoal
        | DeclineGoal
        | ProposeGoal
        | ProposeGoalChange
        | ConfirmGoal
        | AckGoal
        | AnswerGoal
        | AcceptGoal
        | OfferGoal
        | BlockGoal
        | NotYetGoal
        | AddFinding
        | AddRound
        | AddGoalUpdate
        | AddSpendReport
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
        | AskSponsor
        | CancelTask
        | RemoveTaskBlocker
        | ChangeAccountStop
        | ChangeKnowledgeEntry
        | AttachKnowledge
        | ChangeLapsedClaims
        | ChangeMember
        | ChangeQuietFlags
        | ChangeSpace
        | ChangeTask
        | ClaimTask
        | CompleteAgentFile
        | RemoveFile
        | RestoreFile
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
        | JoinOrg
        | JoinSpace
        | JoinSpaceAsOwner
        | LeaveSpace
        | LinkFile
        | ReportFile
        | WithdrawReport
        | MovePin
        | OkAgent
        | PassPersonRequest
        | HandOffRequest
        | ReassignRequest
        | ViewKnowledge
        | RecordKeyOutcome
        | RecordRequestPickup
        | MarkRequestOpened
        | CreateStepUp
        | RecordKnowledgeReads
        | RecordStepUpOpener
        | RefuseAgentFile
        | RegisterAgentFile
        | RejectPersonRequest
        | DismissKnowledge
        | NotMeKnowledge
        | NotMeRequest
        | NotMeTask
        | RemoveAgent
        | RemovePin
        | ChangeSpaceLayout
        | ChangeSpaceTemplate
        | RestoreSpaceLayout
        | HideSetupCard
        | DismissSetupCard
        | RestoreSpace
        | ReturnTask
        | ReviewDateKnowledge
        | ReviewTask
        | RevisePersonRequest
        | RollBackKnowledgeEntry
        | RotateJoinCode
        | RuleKnowledge
        | StartTask
        | UpToDateKnowledge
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

fn only_opens(arguments: &Value) -> bool {
    serde_json::from_value::<SpaceChangeArguments>(arguments.clone())
        .ok()
        .and_then(|arguments| SpaceChanges::try_from(arguments).ok())
        .is_some_and(|changes| changes.only_open_visibility())
}

/// Only asking and deciding pass by what they carry; reminders, pickups and withdrawals wait.
fn request_passes_hold(write: &Write<'_>, space: &space::Model) -> bool {
    use WriteOperation::*;

    let private = space.visibility.as_deref() == Some(SpaceVisibility::Private.as_str());
    matches!(
        write.current_operation(),
        Some(AnswerRequest | ApproveRequest | AskApproval | AskQuestion | DeclineRequest)
    ) && write
        .carried_request(space.id)
        .is_some_and(|request| request.passes(private))
}
