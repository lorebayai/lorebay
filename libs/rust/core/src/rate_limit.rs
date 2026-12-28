use std::time::Duration;

use crate::WriteOperation;

pub const AGENT_WRITE_WINDOW: Duration = Duration::from_secs(60);
pub(crate) const AGENT_WRITE_PREFIX: &str = "agent-write";

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive write-operation registry keeps every operation explicit"
)]
pub(crate) const fn counts_toward_agent_write_limit(operation: WriteOperation) -> bool {
    match operation {
        WriteOperation::AskApproval
        | WriteOperation::AskQuestion
        | WriteOperation::AddCheckpoint
        | WriteOperation::AddFinding
        | WriteOperation::AddRound
        | WriteOperation::AddGoalUpdate
        | WriteOperation::AddSpendReport
        | WriteOperation::RevisePlan
        | WriteOperation::JoinGoal
        | WriteOperation::CancelTask
        | WriteOperation::ChangeTask
        | WriteOperation::ClaimTask
        | WriteOperation::CreateSpace
        | WriteOperation::CreateTask
        | WriteOperation::FinishTask
        | WriteOperation::JoinOrg
        | WriteOperation::JoinSpace
        | WriteOperation::LinkFile
        | WriteOperation::ProposePersonalContext
        | WriteOperation::PursueGoal
        | WriteOperation::RegisterAgentFile
        | WriteOperation::BindGoal
        | WriteOperation::ReleaseGoal
        | WriteOperation::ReviewTask
        | WriteOperation::WithdrawRequest
        | WriteOperation::RevisePersonRequest
        | WriteOperation::SetPersonalContext
        | WriteOperation::StartTask
        | WriteOperation::SubmitPersonRequest
        | WriteOperation::VerifyTask => true,
        WriteOperation::AnswerRequest
        | WriteOperation::AskSponsor
        | WriteOperation::ApproveRequest
        | WriteOperation::DeclineRequest
        | WriteOperation::RecordRequestPickup
        | WriteOperation::MarkRequestOpened
        | WriteOperation::RecordSpaceContextDelivery
        | WriteOperation::CreateStepUp
        | WriteOperation::RecordKnowledgeReads
        | WriteOperation::RecordStepUpOpener
        | WriteOperation::AddMember
        | WriteOperation::AddPerson
        | WriteOperation::AddRequestReminders
        | WriteOperation::ApprovePersonRequest
        | WriteOperation::ApprovePersonalContextProposal
        | WriteOperation::BindAgentSession
        | WriteOperation::ChangeAccountStop
        | WriteOperation::ChangeAppearance
        | WriteOperation::ChangeKnowledgeEntry
        | WriteOperation::ChangeMember
        | WriteOperation::ChangePerson
        | WriteOperation::ChangePersonGrants
        | WriteOperation::ChangePassword
        | WriteOperation::ChangeProfile
        | WriteOperation::ChangeNotificationSettings
        | WriteOperation::ChangeSpace
        | WriteOperation::ChangeSpaceRoleCap
        | WriteOperation::ChangeTenant
        | WriteOperation::CompleteAgentFile
        | WriteOperation::RemoveFile
        | WriteOperation::RestoreFile
        | WriteOperation::CreateAccount
        | WriteOperation::AddRun
        | WriteOperation::CreateAgentSignIn
        | WriteOperation::CreateCliSignIn
        | WriteOperation::DeleteCliSignIn
        | WriteOperation::AddComment
        | WriteOperation::AddPin
        | WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates
        | WriteOperation::AddFileTexts
        | WriteOperation::AddRenditions
        | WriteOperation::ChangeGoalHealth
        | WriteOperation::DropGoal
        | WriteOperation::ApproveGoal
        | WriteOperation::DeclineGoal
        | WriteOperation::ProposeGoal
        | WriteOperation::ProposeGoalChange
        | WriteOperation::ConfirmGoal
        | WriteOperation::NotYetGoal
        | WriteOperation::ReopenGoal
        | WriteOperation::SetGoal
        | WriteOperation::MovePin
        | WriteOperation::RemovePin
        | WriteOperation::ChangeSpaceLayout
        | WriteOperation::ChangeSpaceTemplate
        | WriteOperation::RestoreSpaceLayout
        | WriteOperation::HideSetupCard
        | WriteOperation::DismissSetupCard
        | WriteOperation::EraseKnowledge
        | WriteOperation::RemoveComment
        | WriteOperation::DeleteComment
        | WriteOperation::EditComment
        | WriteOperation::CreateKnowledgeEntry
        | WriteOperation::CreateSession
        | WriteOperation::CreateSetupLink
        | WriteOperation::CreateConfirmLink
        | WriteOperation::CreateTenant
        | WriteOperation::JoinSpaceAsOwner
        | WriteOperation::LeaveSpace
        | WriteOperation::AcceptTask
        | WriteOperation::DeclineAgent
        | WriteOperation::DeclinePersonalContextProposal
        | WriteOperation::DeclineTask
        | WriteOperation::DeleteAccount
        | WriteOperation::DeleteAgentFile
        | WriteOperation::DeleteExpiredAccountLinks
        | WriteOperation::DeleteExpiredAuthorizationCodes
        | WriteOperation::DeleteExpiredHandOffs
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
        | WriteOperation::DisconnectAgent
        | WriteOperation::DisconnectSignIn
        | WriteOperation::ChangeLapsedClaims
        | WriteOperation::ChangeQuietFlags
        | WriteOperation::EndAbandonedStores
        | WriteOperation::AddExportContents
        | WriteOperation::CreateExport
        | WriteOperation::DeleteReadyExports
        | WriteOperation::RevokeExports
        | WriteOperation::MarkInboxRead
        | WriteOperation::MarkSeen
        | WriteOperation::AddHomeOpen
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeViewChoice
        | WriteOperation::ChangeConnectTool
        | WriteOperation::ChangeHomePins
        | WriteOperation::ChangeHomeTemplate
        | WriteOperation::CreateHomeLayout
        | WriteOperation::HideHomeSuggestion
        | WriteOperation::RestoreHomeLayout
        | WriteOperation::MarkUnusedAgentSignIn
        | WriteOperation::OkAgent
        | WriteOperation::PassPersonRequest
        | WriteOperation::RefuseAgentFile
        | WriteOperation::RejectPersonRequest
        | WriteOperation::DismissKnowledge
        | WriteOperation::NotMeKnowledge
        | WriteOperation::NotMeRequest
        | WriteOperation::NotMeTask
        | WriteOperation::RemoveAgent
        | WriteOperation::RemoveMember
        | WriteOperation::RemovePerson
        | WriteOperation::ReturnTask
        | WriteOperation::RollBackKnowledgeEntry
        | WriteOperation::ArchiveSpace
        | WriteOperation::ChangeSpaceHold
        | WriteOperation::RestoreSpace
        | WriteOperation::ReviewDateKnowledge
        | WriteOperation::RotateJoinCode
        | WriteOperation::RuleKnowledge
        | WriteOperation::UpToDateKnowledge
        | WriteOperation::WithdrawPersonRequest => false,
    }
}
