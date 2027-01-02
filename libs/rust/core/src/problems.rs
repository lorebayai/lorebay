use std::collections::BTreeMap;

use lorebay_http::{ApiTime, NOT_FOUND_GENERIC, SESSION_FRESH_SIGN_IN_REQUIRED, server_timeout};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{
    ErrorCode, InvalidField, PreviewItem, PreviewWords, Problem, ProblemMembers, Redacted,
};
use serde_json::{Value, json};

use crate::{
    AgentMembershipError, CallerError, CommentError, HomeError, KnowledgeError, KnowledgeProposal,
    PassingGoalPreview, PersonalContextError, PersonalContextSharePreview, PinError, Refusal,
    RefusalKind, SearchError, SpaceAccessError, SpaceLayoutError, SpaceRoleCapError,
    SpaceRoleCapPreview, SuggestionError, TaskAccessError, TaskError, TenantError, ViewChoiceError,
    messages,
};

impl crate::ExportError {
    /// Maps export refusals for Hosts. Storage failures remain typed.
    pub fn problem(&self) -> Option<Problem> {
        let code = match self {
            Self::Caller(error) => return Some(error.problem()),
            Self::Access(error) => return error.problem(),
            Self::Tenant(TenantError::Caller(error)) => return Some(error.problem()),
            Self::IdempotencyKeyRequired => {
                return Some(lorebay_http::validation_failed(vec![
                    InvalidField::builder()
                        .field("Idempotency-Key")
                        .code("required")
                        .detail(self.message())
                        .build(),
                ]));
            }
            Self::Expired => lorebay_problem::EXPORT_EXPIRED,
            Self::Running { .. } => lorebay_problem::EXPORT_RUNNING,
            Self::Voided { .. } => lorebay_problem::EXPORT_VOIDED,
            Self::VoidedSpaceDeleted => {
                let mut problem = refusal(
                    lorebay_problem::EXPORT_VOIDED.code,
                    lorebay_problem::EXPORT_VOIDED.status,
                    lorebay_problem::EXPORT_VOIDED.title,
                    lorebay_problem::EXPORT_VOIDED.exit_code,
                    self.message(),
                );
                if let Ok(members) = ProblemMembers::try_from(serde_json::Map::from_iter([(
                    "cause".into(),
                    json!("space_deleted"),
                )])) {
                    problem.members = members;
                }
                return Some(problem);
            }
            Self::NotStarter { .. } => lorebay_problem::EXPORT_NOT_STARTER,
            Self::NotFound
            | Self::Tenant(TenantError::NotFound)
            | Self::Storage(
                lorebay_storage::StorageError::NotFound
                | lorebay_storage::StorageError::ScopeErased(_),
            )
            | Self::File(crate::AgentFileError::NotFound)
            | Self::File(crate::AgentFileError::Storage(
                lorebay_storage::StorageError::NotFound
                | lorebay_storage::StorageError::ScopeErased(_),
            )) => lorebay_http::NOT_FOUND_GENERIC,
            _ => return None,
        };
        Some(refusal(
            code.code,
            code.status,
            code.title,
            code.exit_code,
            self.message(),
        ))
    }
}

impl CallerError {
    /// The common refusal document used by Hosts and HTTP adapters.
    pub fn problem(&self) -> Problem {
        let (status, title, exit_code) = match self {
            Self::AccountDeleted => (401, "Account deleted", 3),
            Self::AccountStopped => (401, "Account stopped", 3),
            Self::AgentDisconnected(_) => (403, "Agent connection refused", 3),
            Self::AgentNoSpace(_) => (403, "Agent in no space", 1),
            Self::AgentNotFound => (404, "Not found", 4),
            Self::AgentNotNamed => (422, "Agent connection refused", 2),
            Self::AgentRequired => (403, "Agents only", 1),
            Self::AgentSignInEnded { .. } | Self::AgentSponsorDeparted(_) => {
                (401, "Agent connection refused", 3)
            }
            Self::AgentTooManyWrites { .. } => (429, "Too many writes", 1),
            Self::CliSignInEnded { .. } | Self::SessionEnded => (401, "Sign-in ended", 3),
            Self::SecondStepRequired => (403, "Second step required", 3),
            Self::TokenExpired { .. } | Self::TokenRevoked { .. } | Self::TokenStopped { .. } => {
                (401, "Token ended", 3)
            }
            Self::TokensOff => return lorebay_http::feature_unsupported("tokens"),
            Self::TokenHeld { .. } => (403, "Token held", 3),
            Self::TokenWaiting { .. } => (403, "Token waiting", 5),
            Self::FreshSignInRequired { challenge }
            | Self::CliConfirmationReplaced { challenge } => {
                let suggestion = matches!(self, Self::CliConfirmationReplaced { .. })
                    .then(|| message!(messages, "core-session-fresh-sign-in-required-replaced"));
                return Problem::builder()
                    .code(SESSION_FRESH_SIGN_IN_REQUIRED)
                    .detail(self.message())
                    .suggestion(suggestion)
                    .challenge(
                        challenge
                            .as_ref()
                            .map(|value| Redacted::from(value.expose().clone())),
                    )
                    .build();
            }
            Self::InvalidSession => {
                return join_validation("session_id", "too_long", self.message());
            }
            Self::InvalidCallerHeader { header, too_long } => {
                let code = if *too_long { "too_long" } else { "invalid" };
                return join_validation(header, code, self.message());
            }
            Self::OtherNamespace { .. } => {
                return Problem::builder()
                    .code(NOT_FOUND_GENERIC)
                    .detail(self.message())
                    .build();
            }
            Self::PersonRequired => (403, "People only", 1),
            Self::Refused(refusal) => return refusal.problem(),
        };
        let mut problem = refusal(self.code(), status, title, exit_code, self.message());
        if let Self::AgentTooManyWrites { retry_after, .. } = self {
            problem.retry_after = Some(*retry_after);
        }
        problem
    }
}

impl Refusal {
    /// Renders the refusal at the end of a confirmation preview.
    pub fn preview_item(&self) -> PreviewItem {
        self.preview_record("refusal")
    }

    /// Renders the optional host refusal after the account deletion preview's host lines.
    pub fn account_deletion_preview_item(&self) -> PreviewItem {
        self.preview_record("host_refusal")
    }

    fn problem(&self) -> Problem {
        let (status, title) = self.kind.status_and_title();
        let exit_code = if self.code == "agent.disconnected" {
            3
        } else {
            1
        };
        let mut problem = refusal(self.code, status, title, exit_code, self.sentence.clone());
        problem.members = self.members.clone();
        problem
    }

    fn preview_record(&self, kind: &'static str) -> PreviewItem {
        let (status, _) = self.kind.status_and_title();
        let mut record = BTreeMap::from([
            ("kind".into(), json!(kind)),
            ("code".into(), json!(self.code)),
            ("status".into(), json!(status)),
        ]);
        if !self.members.as_map().is_empty() {
            record.insert(
                "members".into(),
                Value::Object(self.members.as_map().clone()),
            );
        }
        let words = BTreeMap::from([("sentence", PreviewWords::Line(self.sentence.clone()))]);
        PreviewItem::Worded { record, words }
    }
}

impl PassingGoalPreview {
    /// The `goal` record of a confirmation preview: the goal and who takes it.
    pub fn preview_record(&self) -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("kind".into(), json!("goal")),
            ("goal_id".into(), json!(self.goal_id)),
            ("key".into(), json!(self.key)),
            ("title".into(), json!(self.title)),
            (
                "recipient".into(),
                json!({
                    "id": self.recipient.id,
                    "username": self.recipient.username,
                    "name": self.recipient.name,
                }),
            ),
        ])
    }
}

impl CommentError {
    /// The common comment refusal document. Database failures use the host's error mapper.
    pub fn problem(&self) -> Option<Problem> {
        let detail = self.message();
        let problem = match self {
            Self::Access(error) => return error.problem(),
            Self::Blank => join_validation("body", "required", detail),
            Self::ConfirmRequired { number, label } => {
                let mut problem = join_validation("confirm", "required", detail);
                let preview = message!(
                    messages,
                    "core-validation-failed-comment-confirm-preview",
                    number = MessageValue::Count(*number),
                    label = MessageValue::Message(label.clone()),
                );
                problem.preview = Some(vec![PreviewItem::Line(preview)]);
                problem
            }
            Self::TextRemoved { .. } => Problem::builder()
                .code(lorebay_problem::COMMENT_TEXT_REMOVED)
                .detail(detail)
                .build(),
            Self::Caller(error) => error.problem(),
            Self::Database(_) | Self::Internal(_) => return None,
            Self::InvalidCursor => join_validation(
                "cursor",
                "invalid",
                message!(messages, "core-validation-failed-cursor"),
            ),
            Self::NotAuthor { .. } => {
                refusal("comment.not_author", 403, "Comment author only", 1, detail)
            }
            Self::NotFound => refusal("not_found.generic", 404, "Not found", 4, detail),
            Self::NotOffered => refusal(
                "comment.not_offered",
                422,
                "Comments unavailable",
                2,
                detail,
            ),
            Self::Nul => join_validation("body", "invalid", detail),
            Self::TooLong { .. } => refusal("comment.too_long", 403, "Comment too long", 1, detail),
            Self::Unsupported => lorebay_http::feature_unsupported("comments"),
            Self::ViewerWrite { .. } => refusal(
                "access.role_not_allowed",
                403,
                "Role not allowed",
                1,
                detail,
            ),
        };
        Some(problem)
    }
}

pub(crate) fn search_problem(error: &SearchError) -> Option<Problem> {
    Some(match error {
        SearchError::Access(error) => return error.problem(),
        SearchError::Busy => server_timeout(),
        SearchError::Caller(error) => error.problem(),
        SearchError::TooLong(_) => join_validation("q", "invalid", error.message()),
        SearchError::InvalidQuery => join_validation("q", "invalid", error.message()),
        SearchError::Unsupported => lorebay_http::feature_unsupported("search"),
        SearchError::Database(_) | SearchError::Internal(_) => return None,
    })
}

impl ViewChoiceError {
    /// Maps public view-choice refusals. Internal failures use the Host's error mapper.
    pub fn problem(&self) -> Option<Problem> {
        let detail = self.message();
        Some(match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => error.problem(),
            Self::Tenant(TenantError::Caller(error)) => error.problem(),
            Self::Tenant(TenantError::NotFound) => {
                let detail = Self::NotFound.message();
                refusal("not_found.generic", 404, "Not found", 4, detail)
            }
            Self::Tenant(_) | Self::Database(_) | Self::Internal(_) => return None,
            Self::BrowserOnly(_) => Problem::builder()
                .code(lorebay_http::CALLER_BROWSER_ONLY)
                .detail(detail)
                .build(),
            Self::NotFound => refusal("not_found.generic", 404, "Not found", 4, detail),
            Self::Unsupported => lorebay_http::feature_unsupported("live_view"),
        })
    }
}

impl HomeError {
    /// Maps public Home refusals. Internal failures use the Host's error mapper.
    pub fn problem(&self) -> Option<Problem> {
        let detail = self.message();
        Some(match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => error.problem(),
            Self::Tenant(TenantError::Caller(error)) => error.problem(),
            Self::Tenant(TenantError::NotFound) => {
                let detail = Self::NotFound.message();
                refusal("not_found.generic", 404, "Not found", 4, detail)
            }
            Self::Tenant(_) | Self::Database(_) | Self::Internal(_) => return None,
            Self::BrowserOnly(_) => Problem::builder()
                .code(lorebay_http::CALLER_BROWSER_ONLY)
                .detail(detail)
                .build(),
            Self::NotFound => refusal("not_found.generic", 404, "Not found", 4, detail),
            Self::LayoutChanged => refusal("home.layout_changed", 409, "Home changed", 1, detail),
            Self::TooManyWidgets(_) => {
                refusal("home.too_many_widgets", 409, "Too many widgets", 1, detail)
            }
            Self::TooManyPins(_) => refusal("home.too_many_pins", 409, "Too many pins", 1, detail),
            Self::Invalid { field, .. } => join_validation(field, "invalid", detail),
            Self::Unsupported => lorebay_http::feature_unsupported("home"),
        })
    }
}

impl PinError {
    /// Maps public pin refusals. Internal failures use the Host's error mapper.
    pub fn problem(&self) -> Option<Problem> {
        let detail = self.message();
        Some(match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => error.problem(),
            Self::Database(_) | Self::Internal(_) => return None,
            Self::EntryRemoved => {
                refusal("knowledge.entry_removed", 409, "Entry removed", 1, detail)
            }
            Self::InvalidCursor => join_validation("cursor", "invalid", detail),
            Self::InvalidLimit(_) => join_validation("limit", "invalid", detail),
            Self::InvalidTarget(_) => join_validation("target", "invalid", detail),
            Self::InvalidVersion => join_validation("version", "invalid", detail),
            Self::NotOffered => refusal("pin.not_offered", 422, "Pin not offered", 2, detail),
            Self::InOpenProposal { name } => {
                let mut problem = refusal(
                    "pin.in_open_proposal",
                    409,
                    "File is in an open proposal",
                    1,
                    detail,
                );
                problem.members = serde_json::Map::from_iter([("name".into(), json!(name))])
                    .try_into()
                    .ok()?;
                problem
            }
            Self::NotPinned { .. } => {
                refusal("pin.not_pinned", 409, "Record not pinned", 1, detail)
            }
            Self::PlaceOutOfRange { .. } => refusal(
                "pin.place_out_of_range",
                422,
                "Pin place out of range",
                2,
                detail,
            ),
            Self::NotFound => refusal("not_found.generic", 404, "Not found", 4, detail),
            Self::Unsupported => lorebay_http::feature_unsupported("pins"),
        })
    }
}

impl SpaceLayoutError {
    /// Maps public layout refusals. Internal failures use the Host's error mapper.
    pub fn problem(&self) -> Option<Problem> {
        let detail = self.message();
        Some(match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => error.problem(),
            Self::Database(_) | Self::Internal(_) => return None,
            Self::BrowserOnly(_) => Problem::builder()
                .code(lorebay_http::CALLER_BROWSER_ONLY)
                .detail(detail)
                .build(),
            Self::Invalid { field, .. } => join_validation(field, "invalid", detail),
            Self::LayoutChanged {
                saved_by,
                saved_at,
                revision,
                ..
            } => {
                let members = serde_json::Map::from_iter([
                    ("saved_by".to_owned(), json!(saved_by)),
                    ("saved_at".to_owned(), json!(saved_at)),
                    ("revision".to_owned(), json!(revision)),
                ]);
                let mut problem = refusal("layout.changed", 409, "Layout changed", 1, detail);
                problem.members = members.try_into().ok()?;
                problem
            }
            Self::SuggestionsUnsupported => lorebay_http::feature_unsupported("suggestions"),
            Self::Unsupported => lorebay_http::feature_unsupported("overview"),
        })
    }
}

impl SpaceAccessError {
    /// A shared caller or membership refusal; storage and tenant errors stay typed.
    pub fn problem(&self) -> Option<Problem> {
        let (code, status, title, exit_code) = match self {
            Self::Caller(error) => return Some(error.problem()),
            Self::Tenant(crate::TenantError::Caller(error)) => return Some(error.problem()),
            Self::AgentDeclined { .. } | Self::AgentJoinWithdrawn { .. } => {
                (self.code(), 403, "Agent membership refused", 1)
            }
            Self::AgentDisconnected { .. } => (self.code(), 403, "Agent membership refused", 3),
            Self::AgentJoinWaiting { .. } => (self.code(), 403, "Agent membership refused", 5),
            Self::Archived { .. } => (self.code(), 409, "Space archived", 1),
            Self::GoalPersonRequired { .. } => (self.code(), 403, "Person required", 1),
            Self::GoalDecisionOwnerRequired(_) | Self::GoalEditOwnerRequired { .. } => {
                (self.code(), 403, "Role not allowed", 1)
            }
            Self::GoalOwnerRequired => (self.code(), 409, "Goal owner required", 1),
            Self::Held { reason, .. } => return Some(held_problem(reason, self.message())),
            Self::NotFound | Self::Tenant(crate::TenantError::NotFound) => {
                ("not_found.generic", 404, "Not found", 4)
            }
            Self::PermissionRequired
            | Self::ViewerOnly { .. }
            | Self::LayoutRoleRequired { .. }
            | Self::PinRoleRequired { .. }
            | Self::GoalRoleRequired { .. }
            | Self::CommentRemovalRoleRequired { .. }
            | Self::KnowledgeEraseRoleRequired { .. } => (self.code(), 403, "Role not allowed", 1),
            Self::RelayNotAllowed(_) => (self.code(), 403, "Relay not allowed", 1),
            Self::SponsorRemoved(_) => (self.code(), 403, "Agent membership refused", 1),
            Self::StalePlan => return Some(server_timeout()),
            _ => return None,
        };
        let mut problem = refusal(code, status, title, exit_code, self.message());
        if matches!(self, Self::PermissionRequired) {
            mark_general_role_refusal(&mut problem);
        }
        Some(problem)
    }
}

impl SpaceRoleCapError {
    /// Maps the cap's preview and refusals for a Host's transport.
    pub fn problem(&self) -> Option<Problem> {
        match self {
            Self::Access(error) => error.problem(),
            Self::Caller(error) | Self::Tenant(TenantError::Caller(error)) => Some(error.problem()),
            Self::Invalid { field, detail } => {
                Some(join_validation(field, "invalid", detail.clone()))
            }
            Self::NotFound | Self::Tenant(TenantError::NotFound) => Some(refusal(
                "not_found.generic",
                404,
                "Not found",
                4,
                self.message(),
            )),
            Self::Preview(preview) => {
                let mut problem = join_validation("confirm", "required", self.message());
                problem.preview = Some(render_space_role_cap_preview(preview));
                problem.confirmation = Some(preview.confirmation.clone());
                Some(problem)
            }
            Self::PreviewChanged(preview) => {
                let mut problem = refusal(
                    "request.preview_changed",
                    409,
                    "Preview changed",
                    1,
                    self.message(),
                );
                problem.preview = Some(render_space_role_cap_preview(preview));
                problem.confirmation = Some(preview.confirmation.clone());
                Some(problem)
            }
            Self::Database(_) | Self::Internal(_) | Self::Tenant(_) => None,
        }
    }
}

impl AgentMembershipError {
    /// A shared agent-join refusal; storage errors remain with the Host's mapper.
    pub fn problem(&self) -> Option<Problem> {
        match self {
            Self::Withdrawn(detail) => Some(withdrawn_request(detail.clone())),
            Self::Caller(error) => Some(error.problem()),
            Self::Space(error) => error.problem(),
            Self::NotFound => Some(refusal(
                "not_found.generic",
                404,
                "Not found",
                4,
                self.message(),
            )),
            Self::PermissionRequired => {
                SpaceAccessError::PermissionRequired
                    .problem()
                    .map(|mut problem| {
                        problem.detail = self.message();
                        problem.members = ProblemMembers::default();
                        problem
                    })
            }
            Self::NotJoined => Some(join_validation("code", "invalid", self.message())),
            Self::NotWaiting { .. } => Some(refusal(
                "agent.not_waiting",
                409,
                "Agent not waiting",
                1,
                self.message(),
            )),
            Self::SeveralWaiting(detail) => {
                Some(join_validation("space", "required", detail.clone()))
            }
            Self::AmbiguousAgent(detail) => {
                Some(join_validation("agent", "ambiguous", detail.clone()))
            }
            Self::SponsorNotMember => Some(refusal(
                "space.sponsor_not_member",
                403,
                "Sponsor not a member",
                1,
                self.message(),
            )),
            Self::InvalidCode => Some(refusal(
                "space.join_code_invalid",
                409,
                "Invalid join code",
                1,
                self.message(),
            )),
            Self::InvalidTool => Some(refusal(
                "validation.failed",
                422,
                "Choose a tool",
                2,
                self.message(),
            )),
            _ => None,
        }
    }
}

impl PersonalContextError {
    /// Converts structured Personal context domain failures into Lorebay HTTP/CLI problems.
    pub fn problem(&self) -> Option<Problem> {
        let (code, status, title, exit_code) = match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => return Some(error.problem()),
            Self::Archived(_) => (self.code(), 409, "Conflict", 1),
            Self::ConfirmRequired(preview) => {
                let mut problem = join_validation("confirm", "required", self.message());
                problem.preview = Some(vec![PreviewItem::Worded {
                    record: BTreeMap::from([("space".to_owned(), json!(preview.space))]),
                    words: BTreeMap::from([("effect", PreviewWords::Line(preview.effect.clone()))]),
                }]);
                return Some(problem);
            }
            Self::Database(_) | Self::Internal(_) => return None,
            Self::Held { reason, .. } => return Some(held_problem(reason, self.message())),
            Self::Knowledge(error) => {
                return match error {
                    KnowledgeError::Access(error) => error.problem(),
                    KnowledgeError::Caller(error) => Some(error.problem()),
                    _ => None,
                };
            }
            Self::NotFound => ("not_found.generic", 404, "Not found", 4),
            Self::PathTaken { .. } => (self.code(), 409, "Conflict", 1),
            Self::ProposalNotFound => {
                return Some(
                    Problem::builder()
                        .code(ErrorCode {
                            code: "not_found.generic",
                            status: 404,
                            title: "Not found",
                            exit_code: 4,
                        })
                        .detail(self.message())
                        .build(),
                );
            }
            Self::ProposalPending { .. } | Self::RevisionChanged => {
                (self.code(), 409, "Conflict", 1)
            }
            Self::ShareConfirmRequired(preview) => {
                return Some(share_confirm_preview_problem(preview, self.message()));
            }
            Self::Validation {
                code,
                detail,
                field,
                removed,
            } => {
                let mut problem = join_validation(field, code, detail.clone());
                if !removed.is_empty() {
                    problem.removed = Some(removed.iter().map(|item| json!(item)).collect());
                }
                return Some(problem);
            }
        };
        Some(refusal(code, status, title, exit_code, self.message()))
    }
}

impl RefusalKind {
    fn status_and_title(self) -> (u16, &'static str) {
        match self {
            Self::Conflict => (409, "Conflict"),
            Self::Limit => (402, "Limit reached"),
            Self::Rule => (403, "Not allowed"),
        }
    }
}

fn share_confirm_preview_problem(
    preview: &PersonalContextSharePreview,
    detail: Message,
) -> Problem {
    let mut problem = join_validation("confirm", "required", detail);
    problem.preview = Some(vec![PreviewItem::Worded {
        record: BTreeMap::from([
            ("path".to_owned(), json!(preview.path)),
            ("name".to_owned(), json!(preview.name)),
            ("summary".to_owned(), json!(preview.summary)),
            ("body".to_owned(), json!(preview.body)),
            ("removed".to_owned(), json!(preview.removed)),
        ]),
        words: BTreeMap::from([("audience", PreviewWords::Line(preview.audience.clone()))]),
    }]);
    problem
}

fn render_space_role_cap_preview(preview: &SpaceRoleCapPreview) -> Vec<PreviewItem> {
    let mut items = Vec::new();
    for space in &preview.spaces {
        let new_owners: Vec<_> = space
            .new_owners
            .iter()
            .map(
                |person| json!({"id": person.id, "username": person.username, "name": person.name}),
            )
            .collect();
        items.push(PreviewItem::Record(BTreeMap::from([
            ("kind".into(), json!("space")),
            ("space_id".into(), json!(space.space_id)),
            ("space_name".into(), json!(space.space_name)),
            ("from".into(), json!(space.from)),
            ("to".into(), json!(space.to)),
            ("new_owners".into(), json!(new_owners)),
        ])));
        items.extend(space.goals.iter().map(|goal| {
            let mut record = goal.preview_record();
            record.insert("space_id".into(), json!(space.space_id));
            PreviewItem::Record(record)
        }));
        items.extend(
            space
                .agents
                .iter()
                .map(|agent| cap_agent_preview(&space.space_id, agent)),
        );
        items.extend(space.requests.iter().map(|group| PreviewItem::Record(BTreeMap::from([
            ("kind".into(), json!("requests")),
            ("space_id".into(), json!(space.space_id)),
            ("count".into(), json!(group.count)),
            ("recipient".into(), json!({
                "id": group.recipient.id, "username": group.recipient.username, "name": group.recipient.name,
            })),
        ]))));
        if space.requests_withdrawn > 0 {
            items.push(PreviewItem::Record(BTreeMap::from([
                ("kind".into(), json!("withdrawn_requests")),
                ("space_id".into(), json!(space.space_id)),
                ("count".into(), json!(space.requests_withdrawn)),
            ])));
        }
    }
    items.extend(preview.lines.iter().cloned().map(PreviewItem::Line));
    if let Some(refusal) = &preview.refusal {
        items.push(refusal.preview_item());
    }
    items
}

fn cap_agent_preview(space_id: &str, agent: &crate::AgentRemovalPreview) -> PreviewItem {
    PreviewItem::Record(BTreeMap::from([
        ("kind".into(), json!("agent")),
        ("space_id".into(), json!(space_id)),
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
    ]))
}

fn join_validation(field: &'static str, code: &'static str, detail: impl Into<Message>) -> Problem {
    let detail = detail.into();
    let mut problem = refusal(
        "validation.failed",
        422,
        "Validation failed",
        2,
        detail.clone(),
    );
    problem.errors.push(
        InvalidField::builder()
            .field(field)
            .code(code)
            .detail(detail)
            .build(),
    );
    problem
}

fn held_problem(reason: &str, detail: impl Into<Message>) -> Problem {
    let mut problem = refusal("space.held", 409, "Space held", 1, detail);
    problem.reason = Some(reason.into());
    problem
}

fn preview_line(line: &Message) -> PreviewItem {
    PreviewItem::Line(line.clone())
}

fn refusal(
    code: &'static str,
    status: u16,
    title: &'static str,
    exit_code: u8,
    detail: impl Into<Message>,
) -> Problem {
    // Generic absence must not reveal which lookup or access check failed.
    let detail = if code == "not_found.generic" {
        message!(messages, "core-not-found-generic")
    } else {
        detail.into()
    };
    Problem::builder()
        .code(ErrorCode {
            code,
            status,
            title,
            exit_code,
        })
        .detail(detail)
        .build()
}

fn withdrawn_request(detail: impl Into<Message>) -> Problem {
    refusal(
        "request.already_withdrawn",
        409,
        "Already withdrawn",
        1,
        detail,
    )
}

fn goal_preview_item(preview: &BTreeMap<String, Value>, effects: &[Message]) -> PreviewItem {
    PreviewItem::Worded {
        record: preview.clone(),
        words: BTreeMap::from([("effects", PreviewWords::Lines(effects.to_vec()))]),
    }
}

impl crate::GoalError {
    /// Maps goal refusals while leaving internal failures to the Host.
    pub fn problem(&self) -> Option<Problem> {
        Some(match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => error.problem(),
            Self::Tenant(TenantError::Caller(error)) => error.problem(),
            Self::NotFound | Self::Tenant(TenantError::NotFound) => {
                refusal("not_found.generic", 404, "Not found", 4, self.message())
            }
            Self::DropPreview {
                preview,
                effects,
                confirmation,
                ..
            } => drop_preview_problem(self.message(), preview, effects, confirmation, false),
            Self::DropPreviewChanged {
                preview,
                effects,
                confirmation,
                ..
            } => drop_preview_problem(self.message(), preview, effects, confirmation, true),
            Self::File(_) => return None,
            Self::Validation { field, detail } => lorebay_http::validation_failed(vec![
                InvalidField::builder()
                    .field(field.clone())
                    .code("invalid")
                    .detail(detail.clone())
                    .build(),
            ]),
            Self::ConfirmPreview {
                preview, effects, ..
            } => {
                let mut problem = join_validation("confirm", "required", self.message());
                problem.preview = Some(vec![goal_preview_item(preview, effects)]);
                problem
            }
            Self::ChecksChanged {
                preview, effects, ..
            } => {
                let (code, status, title) = self.conflict()?;
                let mut problem = refusal(code, status, title, 1, self.message());
                problem.preview = Some(vec![goal_preview_item(preview, effects)]);
                problem
            }
            Self::RoundFinding { index, source } => round_finding_problem(*index, source)?,
            Self::Suggestion(error) => return error.problem(),
            _ => {
                let (code, status, title) = self.conflict()?;
                refusal(code, status, title, 1, self.message())
            }
        })
    }

    fn conflict(&self) -> Option<(&'static str, u16, &'static str)> {
        Some(match self {
            Self::CheckChanged(_) | Self::ChecksChanged { .. } => {
                ("goal.check_changed", 409, "Check changed")
            }
            Self::DeciderNotAllowed(_) => ("goal.decider_not_allowed", 409, "Decider not allowed"),
            Self::ChangeStale { .. } => ("goal.change_stale", 409, "Change stale"),
            Self::GatesOwnerOnly(_) => ("goal.gates_owner_only", 403, "Gates owner only"),
            Self::NeedsClick(_) => ("caller.browser_only", 403, "Browser required"),
            Self::NotJoined(_) => ("goal.not_joined", 409, "Not joined"),
            Self::NotReady(_) => ("goal.not_ready", 409, "Goal not ready"),
            Self::NotDecider(_) => ("request.not_decider", 403, "Not the decider"),
            Self::RequestDecided(_) => ("request.already_decided", 409, "Already decided"),
            Self::RequestStale(_) => ("request.already_stale", 409, "Already stale"),
            Self::RequestWithdrawn(_) => ("request.already_withdrawn", 409, "Already withdrawn"),
            Self::OfferNotAllowed(_) => ("goal.offer_not_allowed", 409, "Offer not allowed"),
            Self::NotPursuer(_) => ("goal.not_pursuer", 409, "Not the pursuer"),
            Self::NotTargetCheck { .. } => ("goal.not_target_check", 409, "Not a target check"),
            Self::PlanChanged { .. } => ("goal.plan_changed", 409, "Plan changed"),
            Self::Pursued(_) => ("goal.pursued", 409, "Goal pursued"),
            Self::RelayNotAllowed(_) | Self::StepUpRelay { .. } => {
                ("request.relay_not_allowed", 403, "Relay not allowed")
            }
            Self::RoleHeld(_) => ("goal.role_held", 409, "Role held"),
            Self::RoleNotAllowed(_) => ("access.role_not_allowed", 403, "Role not allowed"),
            Self::StateInvalid(_) => ("goal.state_invalid", 409, "Goal state invalid"),
            Self::ReadingUnit { .. } | Self::UnitMismatch { .. } => {
                ("goal.unit_mismatch", 409, "Unit mismatch")
            }
            Self::VersionChanged { .. }
            | Self::ProposalVersionChanged { .. }
            | Self::RevisionChanged { .. } => ("goal.version_changed", 409, "Goal version changed"),
            _ => return None,
        })
    }
}

fn drop_preview_problem(
    detail: Message,
    preview: &[Message],
    effects: &crate::DropEffects,
    confirmation: &str,
    changed: bool,
) -> Problem {
    let mut problem = if changed {
        refusal("request.preview_changed", 409, "Preview changed", 1, detail)
    } else {
        lorebay_http::validation_failed(vec![
            InvalidField::builder()
                .field("confirm")
                .code("required")
                .detail(detail)
                .build(),
        ])
    };
    let lines = preview.iter().cloned().map(PreviewItem::Line);
    problem.preview = Some(lines.collect());
    problem.confirmation = Some(confirmation.to_owned());
    if let Ok(value) = serde_json::to_value(effects)
        && let Ok(members) =
            ProblemMembers::try_from(serde_json::Map::from_iter([("effects".into(), value)]))
    {
        problem.members = members;
    }
    problem
}

impl crate::PersonRequestError {
    /// Preview of the effect of taking back a relayed decision.
    pub fn problem(&self) -> Option<Problem> {
        match self {
            Self::BatchNotViewed { viewed, of } => {
                let mut problem = refusal(
                    "knowledge.batch_not_viewed",
                    409,
                    "Batch not viewed",
                    1,
                    self.message(),
                );
                if let Ok(members) = ProblemMembers::try_from(serde_json::Map::from_iter([
                    ("viewed".into(), json!(viewed)),
                    ("of".into(), json!(of)),
                ])) {
                    problem.members = members;
                }
                Some(problem)
            }
            Self::ConfirmRequired { preview, .. } => {
                let mut problem = join_validation("confirm", "required", self.message());
                problem.preview = Some(preview.iter().map(preview_line).collect());
                Some(problem)
            }
            Self::LeavePreviewChanged { preview, .. } | Self::PreviewChanged { preview, .. } => {
                let mut problem = refusal(
                    "request.preview_changed",
                    409,
                    "Preview changed",
                    1,
                    self.message(),
                );
                problem.preview = Some(preview.iter().map(preview_line).collect());
                Some(problem)
            }
            Self::GoalVersionChanged { .. } => Some(refusal(
                "goal.version_changed",
                409,
                "Version changed",
                1,
                self.message(),
            )),
            Self::ProposalChanged {
                proposal,
                difference,
            } => proposal_changed_problem(proposal, difference),
            Self::WordsRemoved(_) => Some(refusal(
                "request.words_removed",
                409,
                "Question removed",
                1,
                self.message(),
            )),
            _ => None,
        }
    }
}

/// Returns the shared refusal sentence for `request.preview_changed`.
pub fn preview_changed_message() -> Message {
    message!(messages, "core-preview-changed")
}

/// Marks `problem` as the general `access.role_not_allowed` refusal.
pub fn mark_general_role_refusal(problem: &mut Problem) {
    const GENERAL_ROLE_REFUSAL_CODE: &str = "access.role_not_allowed.general";
    let mut members = problem.members.as_map().clone();
    members.insert("message_code".into(), json!(GENERAL_ROLE_REFUSAL_CODE));
    if let Ok(members) = ProblemMembers::try_from(members) {
        problem.members = members;
    }
}

fn round_finding_problem(index: usize, source: &crate::GoalError) -> Option<Problem> {
    let mut problem = source.problem()?;
    if problem.errors.is_empty() {
        problem.errors.push(
            InvalidField::builder()
                .field(format!("findings.{index}"))
                .code(problem.code.code)
                .detail(problem.detail.clone())
                .build(),
        );
    }
    Some(problem)
}

impl SuggestionError {
    /// Maps suggestion refusals while leaving internal failures to the Host.
    pub fn problem(&self) -> Option<Problem> {
        match self {
            SuggestionError::Access(TaskAccessError::Space(error)) => error.problem(),
            SuggestionError::Access(TaskAccessError::PermissionRequired) => {
                SpaceAccessError::PermissionRequired.problem()
            }
            SuggestionError::Access(TaskAccessError::NotFound) | SuggestionError::NotFound => Some(
                refusal("not_found.generic", 404, "Not found", 4, self.message()),
            ),
            SuggestionError::AlreadyPickedUp(_) => Some(refusal(
                "suggestion.already_picked_up",
                409,
                "Suggestion already picked up",
                1,
                self.message(),
            )),
            SuggestionError::Caller(error) => Some(error.problem()),
            SuggestionError::Goal(error) => error.problem(),
            SuggestionError::NotRecipient(_) => Some(refusal(
                "suggestion.not_recipient",
                403,
                "Not the suggestion's recipient",
                1,
                self.message(),
            )),
            SuggestionError::StateInvalid(_) => Some(refusal(
                "suggestion.state_invalid",
                409,
                "Wrong suggestion state",
                1,
                self.message(),
            )),
            SuggestionError::Task(TaskError::Goal(error)) => error.problem(),
            SuggestionError::Task(TaskError::Validation {
                field,
                code,
                detail,
            }) => Some(join_validation(field, code, detail.clone())),
            SuggestionError::TooMany { retry_at, .. } => {
                let mut problem = refusal(
                    "suggestion.too_many",
                    429,
                    "Too many suggestions",
                    1,
                    self.message(),
                );
                if let Ok(members) = ProblemMembers::try_from(serde_json::Map::from_iter([(
                    "retry_at".into(),
                    json!(retry_at),
                )])) {
                    problem.members = members;
                }
                Some(problem)
            }
            SuggestionError::Unsupported => Some(lorebay_http::feature_unsupported("suggestions")),
            SuggestionError::Access(_)
            | SuggestionError::Database(_)
            | SuggestionError::Internal(_)
            | SuggestionError::Task(_) => None,
        }
    }
}

fn proposal_changed_problem(
    proposal: &KnowledgeProposal,
    difference: &[String],
) -> Option<Problem> {
    let mut value = serde_json::to_value(proposal).ok()?;
    let object = value.as_object_mut()?;
    for field in ["created_at", "revised_at", "decided_at"] {
        if let Some(millis) = object.get(field).and_then(Value::as_i64) {
            let formatted = serde_json::to_value(ApiTime::from_millis(millis)?).ok()?;
            object.insert(field.to_owned(), formatted);
        }
    }
    if !difference.is_empty() {
        object.insert("difference".into(), json!(difference));
    }
    let mut problem = refusal(
        "knowledge.proposal_changed",
        409,
        "Proposal changed",
        1,
        message!(messages, "knowledge-proposal-changed"),
    );
    problem.proposal = Some(value);
    Some(problem)
}
