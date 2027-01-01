use std::collections::BTreeMap;
use std::error::Error as StdError;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallerError, CheckpointStepsError, CommentError, HomeError, KnowledgeError,
    KnowledgeInputError, MemberPreviewKind, PersonRequestError, PersonalContextError, PinError,
    Refusal, SearchError, SpaceAccessError, SpaceError, SpaceInputError, SpaceLayoutError,
    SpaceMemberError, TaskAccessError, TaskChangeError, TaskError, TaskFilterError, TaskGroupError,
    TaskPassageError, TaskStateError, TaskTextError, TenantError, ViewChoiceError,
    WebTaskGroupError, mark_general_role_refusal,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    AUTH_UNAUTHORIZED, NOT_FOUND_GENERIC, ProblemNotice, ProblemResponse, invalid_cursor,
    invalid_limit, server_internal, server_timeout, validation_failed,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{ErrorCode, InvalidField, PreviewItem, Problem, ProblemMembers};
use serde_json::{Map, Value, json};

use crate::messages;
use crate::spaces::ArchivePreviewRecord;

pub(crate) const ACCESS_ROLE_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "access.role_not_allowed",
    status: 403,
    title: "Role not allowed",
    exit_code: 1,
};

pub(crate) const FIGURES_SUBJECT_NOT_OFFERED: ErrorCode = ErrorCode {
    code: "figures.subject_not_offered",
    status: 422,
    title: "Not offered",
    exit_code: 2,
};
pub(crate) const KNOWLEDGE_CONFIRM_MISMATCH: ErrorCode = ErrorCode {
    code: "knowledge.confirm_mismatch",
    status: 422,
    title: "Name does not match",
    exit_code: 2,
};
pub(crate) const KNOWLEDGE_ENTRY_REMOVED: ErrorCode = ErrorCode {
    code: "knowledge.entry_removed",
    status: 409,
    title: "Entry removed",
    exit_code: 1,
};
pub(crate) const KNOWLEDGE_PATH_TAKEN: ErrorCode = ErrorCode {
    code: "knowledge.path_taken",
    status: 409,
    title: "Path taken",
    exit_code: 1,
};
pub(crate) const KNOWLEDGE_PROPOSAL_OPEN: ErrorCode = ErrorCode {
    code: "knowledge.proposal_open",
    status: 409,
    title: "Proposal is still open",
    exit_code: 1,
};
pub(crate) const KNOWLEDGE_PROPOSAL_OUT_OF_DATE: ErrorCode = ErrorCode {
    code: "knowledge.proposal_out_of_date",
    status: 409,
    title: "Proposal out of date",
    exit_code: 1,
};
pub(crate) const KNOWLEDGE_PROPOSAL_STALE: ErrorCode = ErrorCode {
    code: "knowledge.proposal_stale",
    status: 409,
    title: "Proposal stale",
    exit_code: 1,
};
pub(crate) const KNOWLEDGE_RULES_LIMIT_REACHED: ErrorCode = ErrorCode {
    code: "knowledge.rules_limit_reached",
    status: 409,
    title: "Rules limit reached",
    exit_code: 1,
};
const KNOWLEDGE_STEP_UP_REQUIRED: ErrorCode = ErrorCode {
    code: "knowledge.step_up_required",
    status: 409,
    title: "Step-up required",
    exit_code: 1,
};
pub(crate) const KNOWLEDGE_VERSION_CHANGED: ErrorCode = ErrorCode {
    code: "knowledge.version_changed",
    status: 409,
    title: "Version changed",
    exit_code: 1,
};
pub(crate) const MEMBER_NOT_IN_TENANT: ErrorCode = ErrorCode {
    code: "member.not_in_tenant",
    status: 409,
    title: "Not in the namespace",
    exit_code: 1,
};
pub(crate) const REQUEST_ALREADY_DECIDED: ErrorCode = ErrorCode {
    code: "request.already_decided",
    status: 409,
    title: "Already decided",
    exit_code: 1,
};
pub(crate) const REQUEST_ALREADY_WITHDRAWN: ErrorCode = ErrorCode {
    code: "request.already_withdrawn",
    status: 409,
    title: "Already withdrawn",
    exit_code: 1,
};
pub(crate) const REQUEST_PREVIEW_CHANGED: ErrorCode = ErrorCode {
    code: "request.preview_changed",
    status: 409,
    title: "Preview changed",
    exit_code: 1,
};
pub(crate) const SPACE_LAST_OWNER: ErrorCode = ErrorCode {
    code: "space.last_owner",
    status: 409,
    title: "Last owner",
    exit_code: 1,
};
pub(crate) const SPACE_NAME_CHANGED: ErrorCode = ErrorCode {
    code: "space.name_changed",
    status: 409,
    title: "Space name changed",
    exit_code: 1,
};
pub(crate) const SPACE_NOT_ARCHIVED: ErrorCode = ErrorCode {
    code: "space.not_archived",
    status: 409,
    title: "Space is active",
    exit_code: 1,
};
pub(crate) const SPACE_SLUG_TAKEN: ErrorCode = ErrorCode {
    code: "space.slug_taken",
    status: 409,
    title: "Slug taken",
    exit_code: 1,
};

pub(crate) const TASK_CLAIM_LAPSED: ErrorCode = ErrorCode {
    code: "task.claim_lapsed",
    status: 409,
    title: "Claim lapsed",
    exit_code: 1,
};
pub(crate) const TASK_NOT_ABANDONED: ErrorCode = ErrorCode {
    code: "task.not_abandoned",
    status: 409,
    title: "Task not abandoned",
    exit_code: 1,
};
pub(crate) const TASK_HELD: ErrorCode = ErrorCode {
    code: "task.held",
    status: 409,
    title: "Task held",
    exit_code: 1,
};
pub(crate) const TASK_NOT_HOLDER: ErrorCode = ErrorCode {
    code: "task.not_holder",
    status: 409,
    title: "Not the holder",
    exit_code: 1,
};
pub(crate) const TASK_FAILED: ErrorCode = ErrorCode {
    code: "task.failed",
    status: 409,
    title: "Task failed",
    exit_code: 1,
};
pub(crate) const TASK_CANCELED: ErrorCode = ErrorCode {
    code: "task.canceled",
    status: 409,
    title: "Task canceled",
    exit_code: 1,
};
pub(crate) const TASK_STATE_INVALID: ErrorCode = ErrorCode {
    code: "task.state_invalid",
    status: 409,
    title: "Wrong task state",
    exit_code: 1,
};
pub(crate) const TASK_GOAL_NOT_IN_FORCE: ErrorCode = ErrorCode {
    code: "task.goal_not_in_force",
    status: 409,
    title: "Goal not in force",
    exit_code: 1,
};
pub(crate) const TASK_OTHER_SPONSOR: ErrorCode = ErrorCode {
    code: "task.other_sponsor",
    status: 403,
    title: "Other sponsor",
    exit_code: 1,
};
pub(crate) const TASK_TAKEN: ErrorCode = ErrorCode {
    code: "task.taken",
    status: 409,
    title: "Task taken",
    exit_code: 1,
};
pub(crate) const TASK_RESULT_CHANGED: ErrorCode = ErrorCode {
    code: "task.result_changed",
    status: 409,
    title: "Result changed",
    exit_code: 1,
};
pub(crate) const TASK_REVIEW_OPEN: ErrorCode = ErrorCode {
    code: "task.review_open",
    status: 409,
    title: "Review already open",
    exit_code: 1,
};
pub(crate) const TENANT_PERSONAL_NAMESPACE: ErrorCode = ErrorCode {
    code: "tenant.personal_namespace",
    status: 409,
    title: "A person's own org",
    exit_code: 1,
};
pub(crate) const TASK_PASSAGE_NOT_DELIVERABLE: ErrorCode = ErrorCode {
    code: "task.passage_not_deliverable",
    status: 422,
    title: "Passage file not delivered",
    exit_code: 2,
};
pub(crate) const TASK_PASSAGE_NOT_TEXT: ErrorCode = ErrorCode {
    code: "task.passage_not_text",
    status: 422,
    title: "Passage file has no lines",
    exit_code: 2,
};
pub(crate) const TASK_PASSAGE_VERSION_MISMATCH: ErrorCode = ErrorCode {
    code: "task.passage_version_mismatch",
    status: 422,
    title: "Passage version mismatch",
    exit_code: 2,
};
pub(crate) const TASK_PASSAGE_OUT_OF_RANGE: ErrorCode = ErrorCode {
    code: "task.passage_out_of_range",
    status: 422,
    title: "Passage lines out of range",
    exit_code: 2,
};
pub(crate) const TASK_PASSAGE_QUOTE_MISSING: ErrorCode = ErrorCode {
    code: "task.passage_quote_missing",
    status: 422,
    title: "Passage quote not found",
    exit_code: 2,
};
pub(crate) const TASK_PASSAGE_AMBIGUOUS: ErrorCode = ErrorCode {
    code: "task.passage_ambiguous",
    status: 422,
    title: "Passage quote ambiguous",
    exit_code: 2,
};

pub(crate) const PREVIEWS_NOT_READY: ErrorCode = ErrorCode {
    code: "previews.not_ready",
    status: 409,
    title: "Preview not ready",
    exit_code: 1,
};

/// A Web API refusal; the server's `apply_problems` layer renders it.
#[derive(Debug)]
pub(crate) struct ApiProblem(ProblemResponse, bool, Option<String>, bool);

impl ApiProblem {
    pub(crate) fn hide_not_found(self) -> Self {
        let Self(response, stale_plan, departure, record_refusal) = self;
        let problem = response.into_problem();
        if problem.code.status == 404 {
            Self(Self::not_found().0, false, None, record_refusal)
        } else {
            Self(problem.into(), stale_plan, departure, record_refusal)
        }
    }

    pub(crate) fn not_found_refusal() -> Self {
        Self(Self::not_found().0, false, None, true)
    }

    pub(crate) fn records_refusal(&self) -> bool {
        self.3
    }

    pub(crate) fn is_stale_plan(&self) -> bool {
        self.1
    }

    pub(crate) fn retry_smaller_batch(self, batch: &mut u64) -> Result<(), Self> {
        let Self(response, stale_plan, departure, record_refusal) = self;
        let problem = response.into_problem();
        if *batch > 1 && problem.code.code == server_timeout().code.code {
            *batch /= 2;
            Ok(())
        } else {
            Err(Self(problem.into(), stale_plan, departure, record_refusal))
        }
    }

    pub(crate) fn new(code: ErrorCode, detail: impl Into<Message>) -> Self {
        Problem::builder().code(code).detail(detail).build().into()
    }

    pub(crate) fn into_response_inner(self) -> ProblemResponse {
        self.0
    }

    pub(crate) fn problem(&self) -> &Problem {
        self.0.problem()
    }

    pub(crate) fn with_departure(mut self, notice: Option<&str>) -> Self {
        self.2 = notice.map(str::to_owned);
        self
    }

    pub(crate) fn unauthorized() -> Self {
        Self::new(
            AUTH_UNAUTHORIZED,
            message!(messages, "web-api-auth-unauthorized"),
        )
    }

    pub(crate) fn not_found() -> Self {
        Self::new(
            NOT_FOUND_GENERIC,
            message!(messages, "web-api-not-found-generic"),
        )
    }

    pub(crate) fn invalid(field: &str, code: &str, detail: impl Into<Message>) -> Self {
        validation_failed(vec![
            InvalidField::builder()
                .field(field)
                .code(code)
                .detail(detail)
                .build(),
        ])
        .into()
    }

    pub(crate) fn internal(error: &(dyn StdError + 'static)) -> Self {
        if is_database_timeout(error) {
            tracing::warn!(%error, "web api operation timed out");
            server_timeout().into()
        } else {
            tracing::error!(%error, "web api operation failed");
            server_internal().into()
        }
    }
}

impl From<Problem> for ApiProblem {
    fn from(problem: Problem) -> Self {
        Self(problem.into(), false, None, false)
    }
}

impl From<ProblemResponse> for ApiProblem {
    fn from(problem: ProblemResponse) -> Self {
        Self(problem, false, None, false)
    }
}

impl IntoResponse for ApiProblem {
    fn into_response(self) -> Response {
        let mut response = self.0.into_response();
        if let Some(notice) = self.2 {
            #[expect(
                clippy::disallowed_methods,
                reason = "Departure notices are agent-only text outside the catalogs"
            )]
            let notice = Message::verbatim(notice);
            response.extensions_mut().insert(ProblemNotice(notice));
        }
        if response.status() == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

impl From<CommentError> for ApiProblem {
    fn from(error: CommentError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Into::into)
    }
}

impl From<PinError> for ApiProblem {
    fn from(error: PinError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Into::into)
    }
}

impl From<SearchError> for ApiProblem {
    fn from(error: SearchError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Into::into)
    }
}

impl From<HomeError> for ApiProblem {
    fn from(error: HomeError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Into::into)
    }
}

impl From<ViewChoiceError> for ApiProblem {
    fn from(error: ViewChoiceError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Into::into)
    }
}

impl From<SpaceLayoutError> for ApiProblem {
    fn from(error: SpaceLayoutError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Into::into)
    }
}

impl From<CallerError> for ApiProblem {
    fn from(error: CallerError) -> Self {
        error.problem().into()
    }
}

impl From<Refusal> for ApiProblem {
    fn from(refusal: Refusal) -> Self {
        CallerError::Refused(refusal).problem().into()
    }
}

impl From<TenantError> for ApiProblem {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Caller(error) => error.into(),
            TenantError::NotFound => Self::not_found(),
            TenantError::PersonalNamespace { .. }
            | TenantError::PersonalNamespaceDeletion { .. } => {
                Self::new(TENANT_PERSONAL_NAMESPACE, error.message())
            }
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceAccessError> for ApiProblem {
    fn from(error: SpaceAccessError) -> Self {
        if let Some(problem) = error.problem() {
            return Self(
                problem.into(),
                matches!(error, SpaceAccessError::StalePlan),
                None,
                false,
            );
        }
        match error {
            SpaceAccessError::Tenant(error) => error.into(),
            error => Self::internal(&error),
        }
    }
}

impl From<lorebay_core::AgentMembershipError> for ApiProblem {
    fn from(error: lorebay_core::AgentMembershipError) -> Self {
        if let Some(problem) = error.problem() {
            return problem.into();
        }
        match error {
            lorebay_core::AgentMembershipError::Space(error) => error.into(),
            lorebay_core::AgentMembershipError::Idempotency(error) => error.into(),
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceInputError> for ApiProblem {
    fn from(error: SpaceInputError) -> Self {
        let field = InvalidField::builder()
            .field(error.field())
            .code(error.field_code())
            .detail(error.message())
            .build();
        let mut problem = validation_failed(vec![field]);
        if let SpaceInputError::SlugRequired { suggestion } = error {
            #[expect(
                clippy::disallowed_methods,
                reason = "the suggestion is a space slug, not a sentence"
            )]
            let suggestion = Message::verbatim(suggestion);
            problem.suggestion = Some(suggestion);
        }
        problem.into()
    }
}

impl From<PersonalContextError> for ApiProblem {
    fn from(error: PersonalContextError) -> Self {
        error
            .problem()
            .map_or_else(|| Self::internal(&error), Self::from)
    }
}

impl From<lorebay_core::ExportError> for ApiProblem {
    fn from(error: lorebay_core::ExportError) -> Self {
        if let Some(problem) = error.problem() {
            return problem.into();
        }
        match error {
            lorebay_core::ExportError::File(error) => error.into(),
            lorebay_core::ExportError::Storage(error) => {
                lorebay_core::AgentFileError::Storage(error).into()
            }
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceError> for ApiProblem {
    fn from(error: SpaceError) -> Self {
        let detail = error.message();
        match error {
            SpaceError::Access(error) => error.into(),
            SpaceError::ArchiveConfirm(preview) => {
                archive_problem(validation_failed(Vec::new()), detail, preview)
            }
            SpaceError::PreviewChanged(preview) => archive_problem(
                Problem::builder()
                    .code(REQUEST_PREVIEW_CHANGED)
                    .detail(detail.clone())
                    .build(),
                detail,
                *preview,
            ),
            SpaceError::DeleteConfirm(preview) => delete_space_preview(preview, detail),
            SpaceError::NameChanged { .. } => Problem::builder()
                .code(SPACE_NAME_CHANGED)
                .detail(detail)
                .build()
                .into(),
            SpaceError::NotArchived => Problem::builder()
                .code(SPACE_NOT_ARCHIVED)
                .detail(detail)
                .build()
                .into(),
            SpaceError::Caller(error) => error.into(),
            SpaceError::Tenant(error) => error.into(),
            SpaceError::Input(error) => error.into(),
            SpaceError::KeywordTooLong(_) => Self::invalid("q", "invalid", detail),
            SpaceError::InvalidCursor => invalid_cursor().into(),
            SpaceError::InvalidPageSize(error) => invalid_limit(error.largest).into(),
            SpaceError::SlugTaken { ref suggestion, .. } => {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the suggestion is a space slug, not a sentence"
                )]
                let suggestion = Message::verbatim(suggestion.clone());
                Problem::builder()
                    .code(SPACE_SLUG_TAKEN)
                    .detail(detail)
                    .suggestion(Some(suggestion))
                    .build()
                    .into()
            }
            SpaceError::FeatureUnsupported => {
                lorebay_http::feature_unsupported("personal_spaces").into()
            }
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceMemberError> for ApiProblem {
    fn from(error: SpaceMemberError) -> Self {
        let detail = error.message();
        match error {
            SpaceMemberError::Access(error) => error.into(),
            SpaceMemberError::Caller(error) => error.into(),
            SpaceMemberError::ConfirmLeavePreview(preview) => {
                confirm_member_preview_problem(MemberPreviewKind::Leave, *preview, detail)
            }
            SpaceMemberError::ConfirmPreview(preview) => {
                confirm_member_preview_problem(MemberPreviewKind::Removal, *preview, detail)
            }
            SpaceMemberError::ConfirmViewerPreview(preview) => {
                confirm_member_preview_problem(MemberPreviewKind::Viewer, *preview, detail)
            }
            SpaceMemberError::PreviewChanged { kind, preview } => {
                preview_changed_member_problem(kind, *preview, detail)
            }
            SpaceMemberError::KeywordTooLong(_) => Self::invalid("q", "invalid", detail),
            SpaceMemberError::InvalidCursor => invalid_cursor().into(),
            SpaceMemberError::InvalidInput {
                field,
                code,
                detail,
            } => Self::invalid(field, code, detail),
            SpaceMemberError::InvalidPageSize(error) => invalid_limit(error.largest).into(),
            SpaceMemberError::JoinPreview { space_name } => {
                let mut problem = validation_failed(vec![
                    InvalidField::builder()
                        .field("confirm")
                        .code("required")
                        .detail(detail)
                        .build(),
                ]);
                problem.preview = Some(vec![PreviewItem::Line(message!(
                    messages,
                    "web-api-validation-failed-member-join-preview",
                    space = MessageValue::Text(space_name)
                ))]);
                problem.into()
            }
            SpaceMemberError::GoalOfferNotAllowed(detail) => {
                lorebay_core::GoalError::OfferNotAllowed(detail).into()
            }
            SpaceMemberError::GoalStateInvalid(detail) => {
                lorebay_core::GoalError::StateInvalid(detail).into()
            }
            SpaceMemberError::LastOwner => Self::new(SPACE_LAST_OWNER, detail),
            SpaceMemberError::NotFound => Self::not_found(),
            SpaceMemberError::RemovedByLead { .. } => Self::new(ACCESS_ROLE_NOT_ALLOWED, detail),
            SpaceMemberError::UserNotFound => Self::new(MEMBER_NOT_IN_TENANT, detail),
            error => Self::internal(&error),
        }
    }
}

fn render_member_preview_items(
    kind: MemberPreviewKind,
    preview: lorebay_core::MemberRemovalPreview,
) -> (Vec<PreviewItem>, String) {
    let confirmation = preview.confirmation.clone();
    let items = match kind {
        MemberPreviewKind::Leave => render_member_leave_preview(preview),
        MemberPreviewKind::Removal => render_member_removal_preview(preview),
        MemberPreviewKind::Viewer => render_member_effects(preview),
    };
    (items, confirmation)
}

fn confirm_member_preview_problem(
    kind: MemberPreviewKind,
    preview: lorebay_core::MemberRemovalPreview,
    detail: Message,
) -> ApiProblem {
    let (items, confirmation) = render_member_preview_items(kind, preview);
    confirm_member_change(detail, items, Some(confirmation))
}

fn preview_changed_member_problem(
    kind: MemberPreviewKind,
    preview: lorebay_core::MemberRemovalPreview,
    detail: Message,
) -> ApiProblem {
    let (items, confirmation) = render_member_preview_items(kind, preview);
    let mut problem = Problem::builder()
        .code(REQUEST_PREVIEW_CHANGED)
        .detail(detail)
        .build();
    problem.preview = Some(items);
    problem.confirmation = Some(confirmation);
    problem.into()
}

impl From<TaskAccessError> for ApiProblem {
    fn from(error: TaskAccessError) -> Self {
        let detail = error.message();
        match error {
            TaskAccessError::Held(_) | TaskAccessError::HeldByAnotherParty(_) => {
                Self::new(TASK_HELD, detail)
            }
            TaskAccessError::ClaimLapsed(_) => Self::new(TASK_CLAIM_LAPSED, detail),
            TaskAccessError::Canceled(_) => Self::new(TASK_CANCELED, detail),
            TaskAccessError::Failed(_) => Self::new(TASK_FAILED, detail),
            TaskAccessError::NotFound => Self::not_found(),
            TaskAccessError::NotHolder(_) => Self::new(TASK_NOT_HOLDER, detail),
            TaskAccessError::PermissionRequired => {
                let mut problem = Problem::builder()
                    .code(ACCESS_ROLE_NOT_ALLOWED)
                    .detail(detail)
                    .build();
                mark_general_role_refusal(&mut problem);
                problem.into()
            }
            TaskAccessError::Space(error) => error.into(),
            TaskAccessError::StateInvalid(_)
            | TaskAccessError::StateOperationInvalid { .. }
            | TaskAccessError::StateRefused(_)
            | TaskAccessError::Waiting { .. } => Self::new(TASK_STATE_INVALID, detail),
            error => Self::internal(&error),
        }
    }
}

impl From<TaskChangeError> for ApiProblem {
    fn from(error: TaskChangeError) -> Self {
        Self::invalid(
            TaskChangeError::FIELD,
            TaskChangeError::FIELD_CODE,
            error.message(),
        )
    }
}

impl From<TaskStateError> for ApiProblem {
    fn from(error: TaskStateError) -> Self {
        Self::invalid(
            TaskStateError::FIELD,
            TaskStateError::FIELD_CODE,
            error.message(),
        )
    }
}

impl From<TaskFilterError> for ApiProblem {
    fn from(error: TaskFilterError) -> Self {
        Self::invalid(error.field(), "invalid", error.message())
    }
}

impl From<TaskGroupError> for ApiProblem {
    fn from(error: TaskGroupError) -> Self {
        Self::invalid(TaskGroupError::FIELD, "invalid", error.message())
    }
}

impl From<WebTaskGroupError> for ApiProblem {
    fn from(error: WebTaskGroupError) -> Self {
        Self::invalid(WebTaskGroupError::FIELD, "invalid", error.message())
    }
}

impl From<TaskError> for ApiProblem {
    fn from(error: TaskError) -> Self {
        match error {
            TaskError::Goal(error) => error.into(),
            TaskError::Access(error) => error.into(),
            TaskError::Caller(error) => error.into(),
            TaskError::NotAbandoned(_) => Self::new(TASK_NOT_ABANDONED, error.message()),
            TaskError::CancelPreview(preview) => {
                let mut problem = validation_failed(vec![
                    InvalidField::builder()
                        .field("confirm")
                        .code("required")
                        .detail(message!(
                            messages,
                            "web-api-validation-failed-cancel-confirm"
                        ))
                        .build(),
                ]);
                problem.preview = Some(vec![PreviewItem::Line(preview)]);
                problem.into()
            }
            TaskError::CheckpointNotFound
            | TaskError::NotFound
            | TaskError::VerifiedItemNotFound => Self::not_found(),
            TaskError::AlreadyDecided(_) => Self::new(REQUEST_ALREADY_DECIDED, error.message()),
            TaskError::GoalNotInForce(_) => Self::new(TASK_GOAL_NOT_IN_FORCE, error.message()),
            TaskError::OtherSponsor(_) => Self::new(TASK_OTHER_SPONSOR, error.message()),
            TaskError::Taken(_) => Self::new(TASK_TAKEN, error.message()),
            TaskError::NeedsClick(_) => {
                Self::new(lorebay_http::CALLER_BROWSER_ONLY, error.message())
            }
            TaskError::OwnPartyAccept(_) => Self::new(ACCESS_ROLE_NOT_ALLOWED, error.message()),
            TaskError::RelayNotAllowed(_) => Self::new(REQUEST_RELAY_NOT_ALLOWED, error.message()),
            TaskError::ResultChanged { .. } => Self::new(TASK_RESULT_CHANGED, error.message()),
            TaskError::ReviewOpen(_) => Self::new(TASK_REVIEW_OPEN, error.message()),
            TaskError::Passage(error) => task_passage_problem(&error),
            TaskError::VersionChanged(_) => Self::new(REQUEST_VERSION_CHANGED, error.message()),
            TaskError::CheckpointTooLong { .. } => {
                Self::invalid("body", "too_long", error.message())
            }
            TaskError::ResultSectionTooLong { section, .. } => {
                Self::invalid(section.field_name(), "too_long", error.message())
            }
            TaskError::Filter(error) => error.into(),
            TaskError::InvalidCursor => invalid_cursor().into(),
            TaskError::InvalidPageSize(error) => invalid_limit(error.largest).into(),
            TaskError::NoChanges(error) => error.into(),
            TaskError::Text { field, error } => text_problem(field, error),
            TaskError::Validation {
                field,
                code,
                detail,
            } => Self::invalid(field, code, detail),
            error => Self::internal(&error),
        }
    }
}

fn task_passage_problem(error: &TaskPassageError) -> ApiProblem {
    let code = match error.code() {
        "task.passage_not_deliverable" => TASK_PASSAGE_NOT_DELIVERABLE,
        "task.passage_not_text" => TASK_PASSAGE_NOT_TEXT,
        "task.passage_version_mismatch" => TASK_PASSAGE_VERSION_MISMATCH,
        "task.passage_out_of_range" => TASK_PASSAGE_OUT_OF_RANGE,
        "task.passage_quote_missing" => TASK_PASSAGE_QUOTE_MISSING,
        "task.passage_ambiguous" => TASK_PASSAGE_AMBIGUOUS,
        _ => return ApiProblem::internal(error),
    };
    ApiProblem::new(code, error.message())
}

impl From<KnowledgeInputError> for ApiProblem {
    fn from(error: KnowledgeInputError) -> Self {
        let field = match error {
            KnowledgeInputError::RollbackVersion => "from",
            _ => error.field(),
        };
        Self::invalid(field, "invalid", error.message())
    }
}

impl From<KnowledgeError> for ApiProblem {
    fn from(error: KnowledgeError) -> Self {
        let detail = error.message();
        match error {
            KnowledgeError::Access(error) => error.into(),
            KnowledgeError::Caller(error) => error.into(),
            KnowledgeError::EntryRemoved => Self::new(KNOWLEDGE_ENTRY_REMOVED, detail),
            KnowledgeError::Input(error) => error.into(),
            KnowledgeError::File(error) => error.into(),
            KnowledgeError::ProposalOpen { .. } => Self::new(KNOWLEDGE_PROPOSAL_OPEN, detail),
            KnowledgeError::ConfirmMismatch => {
                Self::new(KNOWLEDGE_CONFIRM_MISMATCH, error.message())
            }
            KnowledgeError::EraseConfirm(ref preview) => confirm_member_change(
                error.message(),
                preview.words().into_iter().map(PreviewItem::Line).collect(),
                Some(preview.confirmation.clone()),
            ),
            KnowledgeError::PreviewChanged(ref preview) => preview_changed_problem(detail, preview),
            KnowledgeError::KeywordTooLong(_) => Self::invalid("keyword", "invalid", detail),
            KnowledgeError::InvalidCursor => invalid_cursor().into(),
            KnowledgeError::InvalidFilter => Self::invalid("keyword", "invalid", detail),
            KnowledgeError::InvalidHealthFlag => Self::invalid("flag", "invalid", detail),
            KnowledgeError::InvalidHealthFolder => Self::invalid("folder", "invalid", detail),
            KnowledgeError::InvalidInput { field, code, .. } => Self::invalid(field, code, detail),
            KnowledgeError::InvalidMarkBatch { .. }
            | KnowledgeError::InvalidMarkVersionConflict => {
                Self::invalid("entries", "invalid", detail)
            }
            KnowledgeError::InvalidReviewDate => Self::invalid("on", "invalid", detail),
            KnowledgeError::InvalidPageSize(error) => invalid_limit(error.largest).into(),
            KnowledgeError::NameTaken { .. } => Self::new(KNOWLEDGE_PATH_TAKEN, detail),
            KnowledgeError::NameTakenByProposal {
                request_key,
                request_id,
            } => proposal_conflict(detail, request_key, request_id),
            KnowledgeError::NotFound => Self::not_found(),
            KnowledgeError::OwnVersionMark => Self::new(ACCESS_ROLE_NOT_ALLOWED, detail),
            KnowledgeError::RelayNotAllowed(_) => Self::new(REQUEST_RELAY_NOT_ALLOWED, detail),
            KnowledgeError::RulesLimitReached { .. } => {
                Self::new(KNOWLEDGE_RULES_LIMIT_REACHED, detail)
            }
            KnowledgeError::Unsupported => {
                Self::new(lorebay_http::SERVER_FEATURE_UNSUPPORTED, detail)
            }
            KnowledgeError::VersionChanged { .. } => Self::new(KNOWLEDGE_VERSION_CHANGED, detail),
            KnowledgeError::MergeAvailable(current_version, merged) => Problem::builder()
                .code(KNOWLEDGE_VERSION_CHANGED)
                .detail(detail)
                .members(
                    ProblemMembers::try_from(Map::from_iter([
                        ("merged".into(), json!(merged)),
                        ("current_version".into(), json!(current_version)),
                    ]))
                    .unwrap_or_default(),
                )
                .build()
                .into(),
            error => Self::internal(&error),
        }
    }
}

fn preview_changed_problem(
    detail: Message,
    preview: &lorebay_core::EraseKnowledgePreview,
) -> ApiProblem {
    let mut problem = Problem::builder()
        .code(REQUEST_PREVIEW_CHANGED)
        .detail(detail)
        .build();
    problem.preview = Some(preview.words().into_iter().map(PreviewItem::Line).collect());
    problem.confirmation = Some(preview.confirmation.clone());
    problem.into()
}

impl From<lorebay_core::CompleteUploadError> for ApiProblem {
    fn from(error: lorebay_core::CompleteUploadError) -> Self {
        use lorebay_core::CompleteUploadError;
        match error {
            CompleteUploadError::File(error) => error.into(),
            CompleteUploadError::Goal(error) => error.into(),
            CompleteUploadError::Knowledge(error) => error.into(),
            error => Self::internal(&error),
        }
    }
}

fn proposal_conflict(detail: Message, request_key: String, request_id: String) -> ApiProblem {
    let mut problem = Problem::builder()
        .code(KNOWLEDGE_PATH_TAKEN)
        .detail(detail)
        .build();
    if let Ok(members) = ProblemMembers::try_from(Map::from_iter([
        ("request_key".into(), json!(request_key)),
        ("request_id".into(), json!(request_id)),
    ])) {
        problem.members = members;
    }
    problem.into()
}

impl From<PersonRequestError> for ApiProblem {
    fn from(error: PersonRequestError) -> Self {
        if let Some(code) = person_request_code(&error) {
            return Self::new(code, error.message());
        }
        match error {
            error @ (PersonRequestError::BatchNotViewed { .. }
            | PersonRequestError::ConfirmRequired { .. }
            | PersonRequestError::LeavePreviewChanged { .. }
            | PersonRequestError::PreviewChanged { .. }
            | PersonRequestError::ProposalChanged { .. }) => error
                .problem()
                .map(Into::into)
                .unwrap_or_else(|| Self::internal(&error)),
            PersonRequestError::Access(error) => error.into(),
            PersonRequestError::AgentFile(error) => error.into(),
            PersonRequestError::StalePlan => Self(server_timeout().into(), true, None, false),
            PersonRequestError::Caller(error) => error.into(),
            PersonRequestError::Input(error) => error.into(),
            PersonRequestError::Space(error) => error.into(),
            PersonRequestError::Member(error) => error.into(),
            PersonRequestError::InvalidCursor => invalid_cursor().into(),
            PersonRequestError::InvalidPageSize(error) => invalid_limit(error.largest).into(),
            PersonRequestError::InvalidOptionLabel { index } => Self::invalid(
                &format!("options[{index}].label"),
                "invalid",
                error.message(),
            ),
            error @ (PersonRequestError::TooManyCharacters { .. }
            | PersonRequestError::Validation { .. }
            | PersonRequestError::AmbiguousKey
            | PersonRequestError::InvalidProposal
            | PersonRequestError::InvalidFilter
            | PersonRequestError::KeywordTooLong(_)
            | PersonRequestError::EmptyBatch
            | PersonRequestError::InvalidReason(_)
            | PersonRequestError::InvalidHash
            | PersonRequestError::InvalidDuplicateOf) => invalid_request_input(error),
            PersonRequestError::Knowledge(error) => error.into(),
            PersonRequestError::AlreadyVoided => Self::not_found_refusal(),
            PersonRequestError::NotFound => Self::not_found(),
            PersonRequestError::Problem(problem) => (*problem).into(),
            PersonRequestError::Task(error) => error.into(),
            error => Self::internal(&error),
        }
    }
}

fn person_request_code(error: &PersonRequestError) -> Option<ErrorCode> {
    Some(match error {
        PersonRequestError::AlreadyDecided(_) | PersonRequestError::Decided => {
            REQUEST_ALREADY_DECIDED
        }
        PersonRequestError::AlreadyStale(_) => REQUEST_ALREADY_STALE,
        PersonRequestError::GoalStateInvalid(_) => GOAL_STATE_INVALID,
        PersonRequestError::HeldChanged(_) => REQUEST_HELD_CHANGED,
        PersonRequestError::Withdrawn(_) => REQUEST_ALREADY_WITHDRAWN,
        PersonRequestError::NotDecider(_) => REQUEST_NOT_DECIDER,
        PersonRequestError::RelayNotAllowed(_) => REQUEST_RELAY_NOT_ALLOWED,
        PersonRequestError::VersionChanged(_) => REQUEST_VERSION_CHANGED,
        PersonRequestError::BrowserOnly | PersonRequestError::NeedsClick(_) => {
            lorebay_http::CALLER_BROWSER_ONLY
        }
        PersonRequestError::NoApprovalPage(_) => lorebay_http::SERVER_FEATURE_UNSUPPORTED,
        PersonRequestError::NameTaken => KNOWLEDGE_PATH_TAKEN,
        PersonRequestError::Outdated { .. } | PersonRequestError::RevisionNeedsContent { .. } => {
            KNOWLEDGE_PROPOSAL_OUT_OF_DATE
        }
        PersonRequestError::OwnParty { .. } => ACCESS_ROLE_NOT_ALLOWED,
        PersonRequestError::ProposalStale => KNOWLEDGE_PROPOSAL_STALE,
        PersonRequestError::StepUpRequired => KNOWLEDGE_STEP_UP_REQUIRED,
        _ => return None,
    })
}

pub(crate) fn text_problem(field: &str, error: TaskTextError) -> ApiProblem {
    let code = match error {
        TaskTextError::Empty => "required",
        TaskTextError::TooLong(_) => "too_long",
        _ => "invalid",
    };
    ApiProblem::invalid(field, code, error.message())
}

impl From<CheckpointStepsError> for ApiProblem {
    fn from(error: CheckpointStepsError) -> Self {
        Self::invalid("steps", "invalid", error.message())
    }
}

impl From<lorebay_http::IdempotencyError> for ApiProblem {
    fn from(error: lorebay_http::IdempotencyError) -> Self {
        ProblemResponse::from(error).into()
    }
}
impl From<anyhow::Error> for ApiProblem {
    fn from(error: anyhow::Error) -> Self {
        Self::internal(error.as_ref())
    }
}

const REQUEST_ALREADY_STALE: ErrorCode = ErrorCode {
    code: "request.already_stale",
    status: 409,
    title: "Request already stale",
    exit_code: 1,
};

const REQUEST_HELD_CHANGED: ErrorCode = ErrorCode {
    code: "request.held_changed",
    status: 409,
    title: "Held answer changed",
    exit_code: 1,
};

pub(crate) const REQUEST_RELAY_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "request.relay_not_allowed",
    status: 403,
    title: "Relay not allowed",
    exit_code: 1,
};

const REQUEST_NOT_DECIDER: ErrorCode = ErrorCode {
    code: "request.not_decider",
    status: 403,
    title: "Request waits on someone else",
    exit_code: 1,
};

const REQUEST_VERSION_CHANGED: ErrorCode = ErrorCode {
    code: "request.version_changed",
    status: 409,
    title: "Request version changed",
    exit_code: 1,
};

fn delete_space_preview(preview: lorebay_core::DeletePreview, detail: Message) -> ApiProblem {
    let mut problem = validation_failed(vec![
        InvalidField::builder()
            .field("confirm")
            .code("required")
            .detail(message!(
                messages,
                "web-api-validation-failed-delete-confirm"
            ))
            .build(),
    ]);
    problem.detail = detail;
    problem.preview = Some(vec![PreviewItem::Record(BTreeMap::from([
        ("goals".into(), preview.goals.into()),
        ("tasks".into(), preview.tasks.into()),
        ("knowledge_entries".into(), preview.knowledge_entries.into()),
        ("files".into(), preview.files.into()),
    ]))]);
    problem.into()
}

fn invalid_request_input(error: PersonRequestError) -> ApiProblem {
    let (field, code) = match &error {
        PersonRequestError::InvalidReason(_) => ("text", "invalid"),
        PersonRequestError::InvalidHash => ("hash", "invalid"),
        PersonRequestError::InvalidDuplicateOf => ("duplicate_of", "invalid"),
        PersonRequestError::TooManyCharacters { field, .. } => (*field, "too_long"),
        PersonRequestError::Validation {
            field: field @ ("Idempotency-Key" | "preview"),
            ..
        } => (*field, "required"),
        PersonRequestError::Validation { field, .. } => (*field, "invalid"),
        PersonRequestError::AmbiguousKey => ("request", "ambiguous"),
        PersonRequestError::InvalidProposal => ("proposal", "invalid"),
        PersonRequestError::InvalidFilter | PersonRequestError::KeywordTooLong(_) => {
            ("keyword", "invalid")
        }
        PersonRequestError::EmptyBatch => ("proposals", "required"),
        _ => return ApiProblem::internal(&error),
    };
    ApiProblem::invalid(field, code, error.message())
}

fn archive_problem(
    mut problem: Problem,
    detail: Message,
    preview: lorebay_core::ArchivePreview,
) -> ApiProblem {
    problem.detail = detail;
    problem.confirmation = Some(preview.confirmation.clone());
    let record = ArchivePreviewRecord::from(preview);
    let map = match serde_json::to_value(record) {
        Ok(Value::Object(map)) => map.into_iter().collect(),
        Ok(_) => BTreeMap::new(),
        Err(error) => return ApiProblem::internal(&error),
    };
    problem.preview = Some(vec![PreviewItem::Record(map)]);
    problem.into()
}

fn confirm_member_change(
    detail: Message,
    preview: Vec<PreviewItem>,
    confirmation: Option<String>,
) -> ApiProblem {
    let mut problem = validation_failed(vec![
        InvalidField::builder()
            .field("confirm")
            .code("required")
            .detail(detail)
            .build(),
    ]);
    problem.preview = Some(preview);
    problem.confirmation = confirmation;
    problem.into()
}

fn render_member_leave_preview(preview: lorebay_core::MemberRemovalPreview) -> Vec<PreviewItem> {
    let mut items: Vec<_> = preview
        .leave_lines()
        .into_iter()
        .map(PreviewItem::Line)
        .collect();
    items.extend(render_member_effects(preview));
    items
}

fn render_member_removal_preview(preview: lorebay_core::MemberRemovalPreview) -> Vec<PreviewItem> {
    let mut items: Vec<_> = preview
        .departure_lines()
        .into_iter()
        .map(PreviewItem::Line)
        .collect();
    items.extend(render_member_effects(preview));
    items
}

fn render_member_effects(preview: lorebay_core::MemberRemovalPreview) -> Vec<PreviewItem> {
    let person = |person: lorebay_core::PreviewPerson| {
        let (id, username, name) = (person.id, person.username, person.name);
        json!({"id": id, "username": username, "name": name})
    };
    let mut items: Vec<_> = preview
        .goals
        .iter()
        .map(|goal| PreviewItem::Record(goal.preview_record()))
        .collect();
    items.extend(preview.agents.into_iter().map(|agent| {
        PreviewItem::Record(
            [
                ("kind".into(), json!("agent")),
                ("agent_id".into(), json!(agent.agent_id)),
                ("agent_name".into(), json!(agent.agent_name)),
                ("tasks_canceled".into(), json!(agent.tasks_canceled)),
                (
                    "planned_tasks_returned".into(),
                    json!(agent.planned_tasks_returned),
                ),
                ("requests_withdrawn".into(), json!(agent.requests_withdrawn)),
                ("goals_released".into(), json!(agent.goals_released)),
                ("canceled_tasks".into(), json!(agent.canceled_tasks)),
                ("returned_tasks".into(), json!(agent.returned_tasks)),
                ("withdrawn_requests".into(), json!(agent.withdrawn_requests)),
            ]
            .into(),
        )
    }));
    items.extend(preview.requests.into_iter().map(|group| {
        PreviewItem::Record(
            [
                ("kind".into(), json!("requests")),
                ("count".into(), json!(group.count)),
                ("recipient".into(), person(group.recipient)),
            ]
            .into(),
        )
    }));
    if preview.requests_withdrawn > 0 {
        items.push(PreviewItem::Record(
            [
                ("kind".into(), json!("withdrawn_requests")),
                ("count".into(), json!(preview.requests_withdrawn)),
            ]
            .into(),
        ));
    }
    items
}

impl From<lorebay_core::GoalError> for ApiProblem {
    fn from(error: lorebay_core::GoalError) -> Self {
        match error {
            lorebay_core::GoalError::UnitMismatch { .. } => {
                Self::new(GOAL_UNIT_MISMATCH, error.message())
            }
            lorebay_core::GoalError::DeciderNotAllowed(_) => {
                Self::new(GOAL_DECIDER_NOT_ALLOWED, error.message())
            }
            lorebay_core::GoalError::File(file_error) => file_error.into(),
            lorebay_core::GoalError::Suggestion(error) => (*error).into(),
            _ => error
                .problem()
                .map_or_else(|| Self::internal(&error), Into::into),
        }
    }
}
const GOAL_STATE_INVALID: ErrorCode = ErrorCode {
    code: "goal.state_invalid",
    status: 409,
    title: "Goal state invalid",
    exit_code: 1,
};

const GOAL_UNIT_MISMATCH: ErrorCode = ErrorCode {
    code: "goal.unit_mismatch",
    status: 409,
    title: "Unit mismatch",
    exit_code: 1,
};
const GOAL_DECIDER_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "goal.decider_not_allowed",
    status: 409,
    title: "Decider not allowed",
    exit_code: 1,
};

impl From<lorebay_core::SuggestionError> for ApiProblem {
    fn from(error: lorebay_core::SuggestionError) -> Self {
        use lorebay_core::SuggestionError;
        match error {
            SuggestionError::Goal(error) => error.into(),
            SuggestionError::Task(error) => error.into(),
            SuggestionError::Access(error) => error.into(),
            SuggestionError::Caller(error) => error.into(),
            _ => error
                .problem()
                .map_or_else(|| Self::internal(&error), Into::into),
        }
    }
}
