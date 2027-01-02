use std::collections::HashMap;

use lorebay_messages::{Value, message};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use crate::decode_task_id;
use crate::domain::stored::stored_id;
use crate::repository::{
    AgentFileRepository, GoalRepository, KnowledgeProposalRepository, KnowledgeRepository,
    MemberSuggestionRepository, PersonRequestRepository, SpaceRepository, TaskRepository,
};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, CallerPolicy, Refusal, RefusalKind,
    TargetKind, TokenGrant, TokenIdentity, WriteOperation, messages, space_of_target,
};

impl TokenIdentity {
    pub fn security(&self) -> Refusal {
        refusal(
            "inbox.security_token",
            message!(
                messages,
                "inbox-security-token",
                name = Value::Text(self.name.clone())
            ),
        )
    }

    pub fn control(&self) -> Refusal {
        refusal(
            "token.control",
            message!(
                messages,
                "token-control",
                name = Value::Text(self.name.clone())
            ),
        )
    }

    pub(crate) fn personal_context() -> Refusal {
        refusal(
            "token.personal_context_not_allowed",
            message!(messages, "token-personal-context-not-allowed"),
        )
    }

    pub fn space_only(&self, space: &str) -> Refusal {
        refusal(
            "token.space_only",
            message!(
                messages,
                "token-space-only",
                name = Value::Text(self.name.clone()),
                space = Value::Text(space.into())
            ),
        )
    }
}

fn refusal(code: &'static str, sentence: lorebay_messages::Message) -> Refusal {
    Refusal::builder()
        .kind(RefusalKind::Rule)
        .code(code)
        .sentence(sentence)
        .build()
}

#[expect(
    clippy::too_many_lines,
    reason = "every write must be classified explicitly"
)]
fn local(call: &CallContext<'_>) -> Result<bool, Refusal> {
    let Some(token) = call.caller.token.as_ref() else {
        return Ok(false);
    };
    if call.operation == CallOperation::Read("get_export_content") {
        return Err(token.control());
    }
    let CallOperation::Write(operation) = call.operation else {
        return Ok(false);
    };
    let namespace = match operation {
        WriteOperation::ApprovePersonalContextProposal
        | WriteOperation::DeclinePersonalContextProposal
        | WriteOperation::DeletePersonalContext
        | WriteOperation::ProposePersonalContext
        | WriteOperation::SetPersonalContext => return Err(TokenIdentity::personal_context()),
        WriteOperation::AddAccountEvent
        | WriteOperation::AddExportContents
        | WriteOperation::AddFileTexts
        | WriteOperation::AddGoalPeriods
        | WriteOperation::AddHomeOpen
        | WriteOperation::AddMember
        | WriteOperation::AddPerson
        | WriteOperation::AddRenditions
        | WriteOperation::AddRequestReminders
        | WriteOperation::AddRun
        | WriteOperation::ArchiveSpace
        | WriteOperation::BindAgentSession
        | WriteOperation::ChangeAccountStop
        | WriteOperation::ChangeAppearance
        | WriteOperation::ChangeConnectTool
        | WriteOperation::ChangeHomeLayout
        | WriteOperation::ChangeHomePins
        | WriteOperation::ChangeHomeTemplate
        | WriteOperation::ChangeLapsedClaims
        | WriteOperation::ChangeMember
        | WriteOperation::ChangeNotificationSettings
        | WriteOperation::ChangePassword
        | WriteOperation::ChangePerson
        | WriteOperation::ChangePersonGrants
        | WriteOperation::ChangeProfile
        | WriteOperation::ChangeQuietFlags
        | WriteOperation::ChangeSession
        | WriteOperation::ChangeSpace
        | WriteOperation::ChangeSpaceHold
        | WriteOperation::ChangeSpaceLayout
        | WriteOperation::ChangeSpaceRoleCap
        | WriteOperation::ChangeSpaceTemplate
        | WriteOperation::ChangeTenant
        | WriteOperation::ChangeViewChoice
        | WriteOperation::CompleteAgentFile
        | WriteOperation::CreateAccount
        | WriteOperation::CreateAgentSignIn
        | WriteOperation::CreateToken
        | WriteOperation::RevokeToken
        | WriteOperation::CreateCliSignIn
        | WriteOperation::CreateConfirmLink
        | WriteOperation::CreateExport
        | WriteOperation::CreateHomeLayout
        | WriteOperation::CreateSession
        | WriteOperation::CreateSetupLink
        | WriteOperation::CreateStepUp
        | WriteOperation::CreateTenant
        | WriteOperation::DeclineAgent
        | WriteOperation::DeleteAccount
        | WriteOperation::DeleteFile
        | WriteOperation::DeleteCliSignIn
        | WriteOperation::DeleteExpiredAccountLinks
        | WriteOperation::DeleteExpiredAuthorizationCodes
        | WriteOperation::DeleteExpiredDeviceSignInRequests
        | WriteOperation::DeleteExpiredHandOffs
        | WriteOperation::DeleteExpiredSignIns
        | WriteOperation::DeleteReadyExports
        | WriteOperation::DeleteReplacedRefreshTokens
        | WriteOperation::DeleteSession
        | WriteOperation::DeleteSpace
        | WriteOperation::DeleteTenant
        | WriteOperation::DeleteUnusedClients
        | WriteOperation::DisconnectAgent
        | WriteOperation::DisconnectSignIn
        | WriteOperation::DismissSetupCard
        | WriteOperation::EndAbandonedStores
        | WriteOperation::EraseKnowledge
        | WriteOperation::EraseRecordField
        | WriteOperation::HideHomeSuggestion
        | WriteOperation::HideSetupCard
        | WriteOperation::JoinSpaceAsOwner
        | WriteOperation::JoinOrg
        | WriteOperation::LeaveSpace
        | WriteOperation::MarkUnusedAgentSignIn
        | WriteOperation::OkAgent
        | WriteOperation::RecordKeyOutcome
        | WriteOperation::RecordSpaceContextDelivery
        | WriteOperation::RecordStepUpOpener
        | WriteOperation::RefuseAgentFile
        | WriteOperation::RegisterAgentFile
        | WriteOperation::RemoveAgent
        | WriteOperation::RemoveComment
        | WriteOperation::RemoveFile
        | WriteOperation::RemoveMember
        | WriteOperation::RemovePerson
        | WriteOperation::RestoreHomeLayout
        | WriteOperation::RestoreSpace
        | WriteOperation::RestoreSpaceLayout
        | WriteOperation::RevokeExports
        | WriteOperation::RotateJoinCode => return Err(token.control()),
        WriteOperation::AcceptGoal
        | WriteOperation::AcceptTask
        | WriteOperation::AckGoal
        | WriteOperation::AddCheckpoint
        | WriteOperation::AddComment
        | WriteOperation::AddFinding
        | WriteOperation::AddGoalUpdate
        | WriteOperation::AddPin
        | WriteOperation::AddRound
        | WriteOperation::AddSpendReport
        | WriteOperation::AddressSuggestion
        | WriteOperation::AnswerGoal
        | WriteOperation::AnswerRequest
        | WriteOperation::ApproveGoal
        | WriteOperation::ApprovePersonRequest
        | WriteOperation::ApproveRequest
        | WriteOperation::AskApproval
        | WriteOperation::AskQuestion
        | WriteOperation::AskSponsor
        | WriteOperation::AttachKnowledge
        | WriteOperation::BindGoal
        | WriteOperation::BlockGoal
        | WriteOperation::CancelTask
        | WriteOperation::RemoveTaskBlocker
        | WriteOperation::ChangeGoal
        | WriteOperation::ChangeGoalGates
        | WriteOperation::ChangeGoalHealth
        | WriteOperation::ChangeKnowledgeEntry
        | WriteOperation::ChangeTask
        | WriteOperation::ClaimTask
        | WriteOperation::ConfirmGoal
        | WriteOperation::CorrectSuggestion
        | WriteOperation::CreateKnowledgeEntry
        | WriteOperation::CreateTask
        | WriteOperation::DeclineGoal
        | WriteOperation::DeclineRequest
        | WriteOperation::DeclineSuggestion
        | WriteOperation::DeclineTask
        | WriteOperation::DeleteComment
        | WriteOperation::DeleteKnowledgeEntry
        | WriteOperation::DeleteTask
        | WriteOperation::DismissKnowledge
        | WriteOperation::DropGoal
        | WriteOperation::EditComment
        | WriteOperation::FinishTask
        | WriteOperation::HandOffRequest
        | WriteOperation::JoinGoal
        | WriteOperation::LinkFile
        | WriteOperation::MakeGoalStanding
        | WriteOperation::MarkInboxRead
        | WriteOperation::MarkRequestOpened
        | WriteOperation::MarkSeen
        | WriteOperation::MovePin
        | WriteOperation::NotMeKnowledge
        | WriteOperation::NotMeRequest
        | WriteOperation::NotMeTask
        | WriteOperation::NotYetGoal
        | WriteOperation::OfferGoal
        | WriteOperation::PassPersonRequest
        | WriteOperation::ProposeGoal
        | WriteOperation::ProposeGoalChange
        | WriteOperation::PursueGoal
        | WriteOperation::ReadBackSuggestion
        | WriteOperation::ReassignRequest
        | WriteOperation::RecordRequestPickup
        | WriteOperation::RecordKnowledgeReads
        | WriteOperation::RecordSuggestionPickup
        | WriteOperation::RejectPersonRequest
        | WriteOperation::ReleaseGoal
        | WriteOperation::RemovePin
        | WriteOperation::ReopenGoal
        | WriteOperation::ReportFile
        | WriteOperation::RestoreFile
        | WriteOperation::ReturnTask
        | WriteOperation::ReviewDateKnowledge
        | WriteOperation::ReviewTask
        | WriteOperation::RevisePersonRequest
        | WriteOperation::RevisePlan
        | WriteOperation::RollBackKnowledgeEntry
        | WriteOperation::RuleKnowledge
        | WriteOperation::SetGoal
        | WriteOperation::StartTask
        | WriteOperation::SubmitPersonRequest
        | WriteOperation::SuggestGoal
        | WriteOperation::SuggestTask
        | WriteOperation::UpToDateKnowledge
        | WriteOperation::VerifyTask
        | WriteOperation::ViewKnowledge
        | WriteOperation::WithdrawPersonRequest
        | WriteOperation::WithdrawReport
        | WriteOperation::WithdrawRequest
        | WriteOperation::WithdrawSuggestion => false,
        WriteOperation::AddMute
        | WriteOperation::CreateSpace
        | WriteOperation::JoinSpace
        | WriteOperation::RemoveMute => true,
    };
    if token.can == TokenGrant::Read {
        return Err(refusal(
            "token.read_only",
            message!(
                messages,
                "token-read-only",
                name = Value::Text(token.name.clone())
            ),
        ));
    }
    Ok(namespace)
}

pub(crate) async fn single(
    tx: &DatabaseTransaction,
    call: &CallContext<'_>,
) -> anyhow::Result<Option<Refusal>> {
    let namespace_work = match local(call) {
        Ok(namespace_work) => namespace_work,
        Err(refusal) => return Ok(Some(refusal)),
    };
    let Some(token) = call.caller.token.as_ref().filter(|t| t.space.is_some()) else {
        return Ok(None);
    };
    let space = match &call.space {
        Some(space) => Some((*space).clone()),
        None => space_of_target(tx, call.caller, call.target).await?,
    };
    let outside = match space {
        Some(s) => stored_id(&s.id) != token.space,
        None => namespace_work,
    };
    if outside {
        return Ok(Some(space_refusal(tx, token).await?));
    }
    Ok(None)
}

pub(crate) async fn space_refusal(
    tx: &DatabaseTransaction,
    token: &TokenIdentity,
) -> anyhow::Result<Refusal> {
    let id = token
        .space
        .ok_or_else(|| anyhow::anyhow!("A token's space refusal needs a space"))?;
    let space = SpaceRepository::builder()
        .connection(tx)
        .build()
        .by_id_including_deleted(id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Token space is missing"))?;
    Ok(token.space_only(&space.name))
}

pub(crate) async fn batch(
    policy: &dyn CallerPolicy,
    tx: &DatabaseTransaction,
    calls: &[CallContext<'_>],
) -> anyhow::Result<Vec<Allowance>> {
    if !calls.iter().any(|c| c.caller.token.is_some()) {
        return policy.allow_batch(tx, calls).await;
    }
    let objects = object_spaces(tx, calls).await?;
    let refusals: Vec<_> = calls
        .iter()
        .map(|call| match local(call) {
            Err(refusal) => Some(refusal),
            Ok(namespace_work) => outside_batch(call, &objects, namespace_work),
        })
        .collect();
    let kept: Vec<_> = calls
        .iter()
        .zip(&refusals)
        .filter(|(_, r)| r.is_none())
        .map(|(call, _)| *call)
        .collect();
    let answers = if kept.is_empty() {
        Vec::new()
    } else {
        policy.allow_batch(tx, &kept).await?
    };
    anyhow::ensure!(
        answers.len() == kept.len(),
        "Unexpected caller policy batch size"
    );
    let mut answers = answers.into_iter();
    refusals
        .into_iter()
        .map(|r| match r {
            Some(r) => Ok(Allowance::Refused(r)),
            None => answers
                .next()
                .ok_or_else(|| anyhow::anyhow!("Missing caller policy answer")),
        })
        .collect()
}

fn outside_batch(
    call: &CallContext<'_>,
    objects: &HashMap<(Uuid, String, Uuid), Option<Uuid>>,
    namespace_work: bool,
) -> Option<Refusal> {
    let token = call.caller.token.as_ref()?;
    let space = token.space?;
    let outside = if let Some(target) = &call.space {
        stored_id(&target.id) != Some(space)
    } else {
        match call.target {
            CallTarget::Space(id) | CallTarget::AgentJoin { space: id, .. } => {
                stored_id(id) != Some(space)
            }
            CallTarget::Object(kind, id) => (if kind == TargetKind::Task {
                decode_task_id(id)
            } else {
                stored_id(id)
            })
            .and_then(|id| {
                stored_id(&call.caller.tenant_id)
                    .and_then(|tenant| objects.get(&(tenant, format!("{kind:?}"), id)))
            })
            .is_some_and(|id| *id != Some(space)),
            CallTarget::None | CallTarget::ShortLink(_) => namespace_work,
        }
    };
    outside.then(|| token.space_only(&token.space.map(|id| id.to_string()).unwrap_or_default()))
}

async fn object_spaces(
    tx: &DatabaseTransaction,
    calls: &[CallContext<'_>],
) -> anyhow::Result<HashMap<(Uuid, String, Uuid), Option<Uuid>>> {
    let mut result = HashMap::new();
    for kind in [
        TargetKind::File,
        TargetKind::Goal,
        TargetKind::KnowledgeEntry,
        TargetKind::KnowledgeProposal,
        TargetKind::Request,
        TargetKind::Suggestion,
        TargetKind::Task,
    ] {
        let ids: Vec<_> = calls
            .iter()
            .filter(|c| {
                c.caller.token.as_ref().is_some_and(|t| t.space.is_some()) && local(c).is_ok()
            })
            .filter_map(|c| match c.target {
                CallTarget::Object(k, id) if k == kind => {
                    if kind == TargetKind::Task {
                        decode_task_id(id)
                    } else {
                        stored_id(id)
                    }
                }
                _ => None,
            })
            .collect();
        if ids.is_empty() {
            continue;
        }
        let rows = target_rows(tx, kind, &ids).await?;
        for (id, tenant, space) in rows {
            if calls
                .iter()
                .any(|c| stored_id(&c.caller.tenant_id) == Some(tenant))
            {
                result.insert((tenant, format!("{kind:?}"), id), space);
            }
        }
    }
    Ok(result)
}

async fn target_rows(
    tx: &DatabaseTransaction,
    kind: TargetKind,
    ids: &[Uuid],
) -> anyhow::Result<Vec<(Uuid, Uuid, Option<Uuid>)>> {
    Ok(match kind {
        TargetKind::File => AgentFileRepository::builder()
            .connection(tx)
            .build()
            .by_ids(ids)
            .await?
            .into_iter()
            .map(|r| (r.id, r.tenant_id, Some(r.space_id)))
            .collect(),
        TargetKind::Goal => GoalRepository::builder()
            .connection(tx)
            .build()
            .by_ids(ids)
            .await?
            .into_iter()
            .map(|r| (r.id, r.tenant_id, Some(r.space_id)))
            .collect(),
        TargetKind::KnowledgeEntry => KnowledgeRepository::builder()
            .connection(tx)
            .build()
            .by_ids(ids)
            .await?
            .into_iter()
            .map(|r| (r.id, r.tenant_id, Some(r.space_id)))
            .collect(),
        TargetKind::KnowledgeProposal => KnowledgeProposalRepository::builder()
            .connection(tx)
            .build()
            .by_ids(ids)
            .await?
            .into_iter()
            .map(|r| (r.id, r.tenant_id, Some(r.space_id)))
            .collect(),
        TargetKind::Request => PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .by_ids(ids)
            .await?
            .into_iter()
            .map(|r| (r.id, r.tenant_id, r.space_id))
            .collect(),
        TargetKind::Suggestion => MemberSuggestionRepository::builder()
            .connection(tx)
            .build()
            .by_ids(ids)
            .await?
            .into_iter()
            .map(|r| (r.id, r.tenant_id, Some(r.space_id)))
            .collect(),
        TargetKind::Task => TaskRepository::builder()
            .connection(tx)
            .build()
            .by_random_ids_in_tenants(ids)
            .await?
            .into_iter()
            .map(|r| (r.random_id, r.tenant_id, Some(r.space_id)))
            .collect(),
    })
}
