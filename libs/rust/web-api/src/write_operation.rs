use axum::http::{Method, Uri};
use lorebay_core::WriteOperation;

/// Maps a Web API route template, method, and request URI to its fallback write operation.
pub fn write_operation_for_route(
    method: &Method,
    template: &str,
    uri: &Uri,
) -> Option<WriteOperation> {
    if !matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return None;
    }
    if template == "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{*rest}" {
        return knowledge_write_operation(method, uri.path());
    }
    if template == "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload" {
        return upload_write_operation(method, uri);
    }
    static_write_operation(method, template)
}

fn upload_write_operation(method: &Method, uri: &Uri) -> Option<WriteOperation> {
    if *method != Method::POST {
        return None;
    }
    let query = uri.query()?;
    let mut has_sent = false;
    let mut has_offset = false;
    for pair in query.split('&') {
        let key = pair.split('=').next().unwrap_or(pair);
        if key == "sent" {
            has_sent = true;
        } else if key == "offset" {
            has_offset = true;
        }
    }
    (has_sent && !has_offset).then_some(WriteOperation::CompleteAgentFile)
}

fn knowledge_write_operation(method: &Method, path: &str) -> Option<WriteOperation> {
    let (_, rest) = path.split_once("/knowledge/")?;
    let rest = rest.trim_end_matches('/');
    if rest.contains("/comments/") {
        return match *method {
            Method::PATCH => Some(WriteOperation::EditComment),
            Method::DELETE => Some(WriteOperation::RemoveComment),
            _ => None,
        };
    }
    if rest.ends_with("/comments") {
        return (*method == Method::POST).then_some(WriteOperation::AddComment);
    }
    if *method == Method::PATCH {
        return Some(WriteOperation::ChangeKnowledgeEntry);
    }
    if *method == Method::DELETE {
        return Some(WriteOperation::DeleteKnowledgeEntry);
    }
    if *method != Method::POST {
        return None;
    }
    let (_, suffix) = rest.rsplit_once('/')?;
    match suffix {
        "attach" => Some(WriteOperation::AttachKnowledge),
        "move" => Some(WriteOperation::ChangeKnowledgeEntry),
        "not-me" => Some(WriteOperation::NotMeKnowledge),
        "restore" => Some(WriteOperation::RollBackKnowledgeEntry),
        "review-date" => Some(WriteOperation::ReviewDateKnowledge),
        "rule" => Some(WriteOperation::RuleKnowledge),
        "up-to-date" => Some(WriteOperation::UpToDateKnowledge),
        _ => None,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive Web API write route map keeps every fallback explicit"
)]
fn static_write_operation(method: &Method, template: &str) -> Option<WriteOperation> {
    match (method.as_str(), template) {
        ("POST", "/v1/namespaces/{namespace}/spaces") => Some(WriteOperation::CreateSpace),
        ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}") => Some(WriteOperation::ChangeSpace),
        ("DELETE", "/v1/namespaces/{namespace}/spaces/{space}") => {
            Some(WriteOperation::DeleteSpace)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/archive") => {
            Some(WriteOperation::ArchiveSpace)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/restore") => {
            Some(WriteOperation::RestoreSpace)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code") => {
            Some(WriteOperation::RotateJoinCode)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/leave") => {
            Some(WriteOperation::LeaveSpace)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/members") => {
            Some(WriteOperation::AddMember)
        }
        ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/members/{member}") => {
            Some(WriteOperation::ChangeMember)
        }
        ("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/members/{member}") => {
            Some(WriteOperation::RemoveMember)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks") => {
            Some(WriteOperation::CreateTask)
        }
        ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}") => {
            Some(WriteOperation::ChangeTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints") => {
            Some(WriteOperation::AddCheckpoint)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim") => {
            Some(WriteOperation::ClaimTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel") => {
            Some(WriteOperation::CancelTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish") => {
            Some(WriteOperation::FinishTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review") => {
            Some(WriteOperation::ReviewTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept") => {
            Some(WriteOperation::AcceptTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return") => {
            Some(WriteOperation::ReturnTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline") => {
            Some(WriteOperation::DeclineTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me") => {
            Some(WriteOperation::NotMeTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer") => {
            Some(WriteOperation::AskQuestion)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor") => {
            Some(WriteOperation::AskSponsor)
        }
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify",
        ) => Some(WriteOperation::VerifyTask),
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload") => {
            Some(WriteOperation::RegisterAgentFile)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link") => {
            Some(WriteOperation::LinkFile)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/suggestions") => {
            Some(WriteOperation::SuggestTask)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/withdraw") => {
            Some(WriteOperation::WithdrawSuggestion)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/address") => {
            Some(WriteOperation::AddressSuggestion)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/decline") => {
            Some(WriteOperation::DeclineSuggestion)
        }
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/read-back",
        ) => Some(WriteOperation::ReadBackSuggestion),
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/correct") => {
            Some(WriteOperation::CorrectSuggestion)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals") => {
            Some(WriteOperation::SetGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/propose") => {
            Some(WriteOperation::ProposeGoal)
        }
        ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}") => {
            Some(WriteOperation::ChangeGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/offer") => {
            Some(WriteOperation::OfferGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/accept") => {
            Some(WriteOperation::AcceptGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve") => {
            Some(WriteOperation::ApproveGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline") => {
            Some(WriteOperation::DeclineGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm") => {
            Some(WriteOperation::ConfirmGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop") => {
            Some(WriteOperation::DropGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen") => {
            Some(WriteOperation::ReopenGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet") => {
            Some(WriteOperation::NotYetGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/join") => {
            Some(WriteOperation::JoinGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue") => {
            Some(WriteOperation::PursueGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/release") => {
            Some(WriteOperation::ReleaseGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bind") => {
            Some(WriteOperation::BindGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/block") => {
            Some(WriteOperation::BlockGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ack") => {
            Some(WriteOperation::AckGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/answer") => {
            Some(WriteOperation::AnswerGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes") => {
            Some(WriteOperation::ProposeGoalChange)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/findings") => {
            Some(WriteOperation::AddFinding)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/rounds") => {
            Some(WriteOperation::AddRound)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/updates") => {
            Some(WriteOperation::AddGoalUpdate)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/spend") => {
            Some(WriteOperation::AddSpendReport)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/plans") => {
            Some(WriteOperation::RevisePlan)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/suggestions") => {
            Some(WriteOperation::SuggestGoal)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ask-sponsor") => {
            Some(WriteOperation::AskSponsor)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing") => {
            Some(WriteOperation::MakeGoalStanding)
        }
        ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates") => {
            Some(WriteOperation::ChangeGoalGates)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/ask") => {
            Some(WriteOperation::AskQuestion)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval")
        | ("POST", "/v1/namespaces/{namespace}/requests/ask-approval") => {
            Some(WriteOperation::AskApproval)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer")
        | ("POST", "/v1/namespaces/{namespace}/requests/{request}/answer") => {
            Some(WriteOperation::AnswerRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve")
        | ("POST", "/v1/namespaces/{namespace}/requests/{request}/approve") => {
            Some(WriteOperation::ApproveRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline")
        | ("POST", "/v1/namespaces/{namespace}/requests/{request}/decline") => {
            Some(WriteOperation::DeclineRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me") => {
            Some(WriteOperation::NotMeRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw")
        | ("POST", "/v1/namespaces/{namespace}/requests/{request}/withdraw") => {
            Some(WriteOperation::WithdrawRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign") => {
            Some(WriteOperation::ReassignRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off")
        | ("POST", "/v1/namespaces/{namespace}/requests/{request}/hand-off") => {
            Some(WriteOperation::HandOffRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions") => {
            Some(WriteOperation::RevisePersonRequest)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge") => {
            Some(WriteOperation::CreateKnowledgeEntry)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose") => {
            Some(WriteOperation::SubmitPersonRequest)
        }
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
        ) => Some(WriteOperation::ApprovePersonRequest),
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
        ) => Some(WriteOperation::RejectPersonRequest),
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss",
        ) => Some(WriteOperation::DismissKnowledge),
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context") => {
            Some(WriteOperation::SetPersonalContext)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals") => {
            Some(WriteOperation::ProposePersonalContext)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose") => {
            Some(WriteOperation::SubmitPersonRequest)
        }
        ("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}") => {
            Some(WriteOperation::DeleteFile)
        }
        ("DELETE", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}") => {
            Some(WriteOperation::RemoveFile)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/restore") => {
            Some(WriteOperation::RestoreFile)
        }
        ("POST", "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/report") => {
            Some(WriteOperation::ReportFile)
        }
        _ => None,
    }
}
