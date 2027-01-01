use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, delete, get};
use axum::{Json, Router};
use futures_util::FutureExt;
use lorebay_core::RequestSizes;
use lorebay_core::{
    CallOperation, Caller, CallerError, KnowledgeChanges, KnowledgeEntry, KnowledgeEntryFile,
    KnowledgeEntryState, KnowledgeEntryWrite, KnowledgeErasedVersion, KnowledgeError,
    KnowledgeFilters, KnowledgeListItem, KnowledgeMarkRelayAgent, KnowledgeMarkSummary,
    KnowledgeProposalVendor, KnowledgeProvenance, KnowledgePutBack, KnowledgePutBackChange,
    KnowledgeRemoval, KnowledgeTarget, KnowledgeUpload, KnowledgeVersion, KnowledgeVersionKind,
    KnowledgeWriteOutcome, KnowledgeWriter, KnowledgeWriterAgent, LibraryState, NewKnowledgeEntry,
    PersonRequestPerson, SubmittedPersonRequest, VersionedKnowledgeTarget, change_knowledge_entry,
    create_knowledge_entry, delete_knowledge_entry, entry_comment_address, list_knowledge,
    list_knowledge_versions, move_knowledge_entry, read_knowledge_entry,
    read_knowledge_entry_plain_by_id, read_knowledge_version, read_space,
    read_submitted_person_requests, record_knowledge_reads, resolve_knowledge_target_id,
    resolve_readable_knowledge_target_id, roll_back_knowledge_entry, search_knowledge,
};
use lorebay_core::{CallTarget, WriteCall, WriteOperation, Written, write_once};
use lorebay_core::{Page as CorePage, PageOptions};
use lorebay_http::WriteOutcome;
use lorebay_http::WriteResult;
use lorebay_http::{ApiTime, Page, PageQuery, RequestLanguage, present};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_http::{RouteLimits, apply_body_limit, apply_limits, idempotency_layer};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::WebApiState;
use crate::comments::dispatch_entry as dispatch_entry_comments;
use crate::extract::{ApiJson, ApiPath, ApiQuery, CommentCaller, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::pagination::{api_page, page_options};
use crate::person_requests::SubmittedBatchResponse;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::tasks::TaskSpaceResponse;
use crate::times::api_time;

mod attach;
mod edit_files;
use attach::AttachRequest;
pub(crate) use attach::{__path_attach, KnowledgeAttachResponse, attach};
use edit_files::{FileItem, NewFileRequest};
mod erase;
use erase::EraseKnowledgeRequest;
pub(crate) use erase::{
    __path_erase, __path_erase_proposal, __path_erase_version, erase, erase_proposal, erase_version,
};
mod health;
mod marks;
mod not_me;
pub(crate) use health::{
    __path_health, __path_reads, AgentReadsResponse, KnowledgeFlagResponse, health, reads,
};
pub(crate) use marks::{
    __path_review_date, __path_up_to_date, ApiUpToDateOutcome, review_date, up_to_date,
};
pub(crate) use not_me::{__path_not_me, not_me};

pub(crate) use proposals::{__path_list_proposals, list_proposals};
pub(crate) use rules::{__path_list_rules, __path_rule, list_rules, rule};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateRequest {
    path: String,
    name: Option<String>,
    summary: String,
    content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    #[schema(nullable = false)]
    /// New files to attach; at most 10. The body shares the configured text, comment and inline-file bound.
    files: Option<Vec<NewFileRequest>>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeRequest {
    version: i64,
    #[serde(default, deserialize_with = "present")]
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    content: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    /// Kept file IDs and new files; at most 10 new files. The body shares the configured text, comment and inline-file bound.
    files: Option<Vec<FileItem>>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RestoreRequest {
    from: i64,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct MoveRequest {
    version: i64,
    to: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EntryPath {
    space: String,
    entry: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListQuery {
    prefix: Option<String>,
    keyword: Option<String>,
    /// A person's search words, answered where Knowledge search is released; not with `prefix` or `keyword`.
    q: Option<String>,
    /// The folder `q` searches; the whole space by default.
    folder: Option<String>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadQuery {
    r: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder, Serialize)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveQuery {
    version: i64,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiKnowledgeVersionKind {
    Content,
    Deletion,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListItemResponse {
    space: Option<TaskSpaceResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    id: Option<String>,
    path: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    key: Option<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    summary: Option<String>,
    /// The matching passage of the text, when a search word is in neither the name nor the summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    snippet: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeMarkSummaryResponse {
    by: PersonRequestPerson,
    at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    own_party_mark: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    relayed_by: Option<KnowledgeMarkRelayAgent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    not_me: Option<Box<lorebay_core::NotMe>>,
}

impl TryFrom<KnowledgeMarkSummary> for KnowledgeMarkSummaryResponse {
    type Error = ApiProblem;

    fn try_from(summary: KnowledgeMarkSummary) -> Result<Self, Self::Error> {
        Ok(Self {
            by: summary.by,
            at: api_time(summary.at)?,
            own_party_mark: summary.own_party_mark,
            relayed_by: summary.relayed_by,
            not_me: summary.not_me,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgePutBackResponse {
    change: KnowledgePutBackChange,
    version: i64,
    from_version: i64,
    by: PersonRequestPerson,
    at: ApiTime,
    line: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProvenanceResponse {
    #[schema(required = true)]
    written_by: Option<KnowledgeWriterResponse>,
    #[schema(required = true)]
    approved_by: Option<PersonRequestPerson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    edited_by: Option<PersonRequestPerson>,
    at: ApiTime,
    #[schema(required = true)]
    channel: Option<String>,
    #[schema(required = true)]
    channel_code: Option<String>,
    channel_values: serde_json::Map<String, serde_json::Value>,
    #[schema(required = true)]
    mark: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    marked_up_to_date: Option<KnowledgeMarkSummaryResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    put_back: Option<KnowledgePutBackResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    removed_by: Option<PersonRequestPerson>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeWriterResponse {
    person: PersonRequestPerson,
    #[schema(required = true)]
    agent: Option<KnowledgeWriterAgentResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeWriterAgentResponse {
    id: String,
    name: String,
    /// The mark of the tool the agent runs in.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    vendor: Option<KnowledgeProposalVendor>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeRemovalResponse {
    by: PersonRequestPerson,
    at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeEntryResponse {
    space: Option<TaskSpaceResponse>,
    rule: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    rule_notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    not_kept_notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    moved_notice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    effect: Option<String>,
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    path: String,
    name: String,
    #[schema(required = true)]
    version: Option<i64>,
    #[schema(required = true)]
    kind: Option<ApiKnowledgeVersionKind>,
    state: String,
    #[schema(required = true)]
    summary: Option<String>,
    #[schema(required = true)]
    content: Option<String>,
    files: Vec<KnowledgeEntryFile>,
    #[schema(required = true)]
    provenance: Option<KnowledgeProvenanceResponse>,
    #[schema(required = true)]
    removed: Option<KnowledgeRemovalResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Vec<String>>, nullable = false)]
    linked_from: Option<Vec<Uuid>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    flags: Option<Vec<KnowledgeFlagResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    review_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    can_mark: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_reads: Option<AgentReadsResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeErasedVersionResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    by: Option<PersonRequestPerson>,
    at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeVersionResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    erased: Option<KnowledgeErasedVersionResponse>,
    rule: bool,
    version: i64,
    kind: ApiKnowledgeVersionKind,
    provenance: KnowledgeProvenanceResponse,
    #[schema(required = true)]
    request_key: Option<String>,
    #[schema(required = true)]
    not_me: Option<lorebay_core::NotMe>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    taken_back: Option<lorebay_core::KnowledgeTakenBackVersion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    previous_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    previous_name: Option<String>,
}

impl From<KnowledgeVersionKind> for ApiKnowledgeVersionKind {
    fn from(kind: KnowledgeVersionKind) -> Self {
        match kind {
            KnowledgeVersionKind::Content => Self::Content,
            KnowledgeVersionKind::Deletion => Self::Deletion,
        }
    }
}

impl From<KnowledgeListItem> for KnowledgeListItemResponse {
    fn from(item: KnowledgeListItem) -> Self {
        Self::builder()
            .space(item.space.map(Into::into))
            .id(item.id)
            .path(item.path)
            .name(item.name)
            .key(item.key)
            .short_link(item.short_link)
            .summary(item.summary)
            .snippet(item.snippet)
            .build()
    }
}

impl EntryPath {
    fn target(&self) -> Result<KnowledgeTarget, ApiProblem> {
        KnowledgeTarget::from_reference(self.entry.clone()).map_err(Into::into)
    }
}

impl TryFrom<CreateRequest> for NewKnowledgeEntry {
    type Error = ApiProblem;

    fn try_from(request: CreateRequest) -> Result<Self, Self::Error> {
        Self::new(request.path, request.name, request.summary, request.content).map_err(Into::into)
    }
}

impl TryFrom<ChangeRequest> for KnowledgeChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeRequest) -> Result<Self, Self::Error> {
        let files = request
            .files
            .map(|ids| {
                ids.into_iter()
                    .filter_map(|item| match item {
                        FileItem::Kept(id) => Some(id),
                        FileItem::New(_) => None,
                    })
                    .map(|id| Uuid::parse_str(&id))
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()
            .map_err(|_| lorebay_core::KnowledgeInputError::InvalidFiles)?;
        Self::edit_with_files(request.name.into(), request.summary, request.content, files)
            .map_err(Into::into)
    }
}

impl TryFrom<KnowledgePutBack> for KnowledgePutBackResponse {
    type Error = ApiProblem;

    fn try_from(put_back: KnowledgePutBack) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .change(put_back.change)
            .version(put_back.version)
            .from_version(put_back.from_version)
            .by(put_back.by)
            .at(api_time(put_back.at)?)
            .line(put_back.line)
            .build())
    }
}

impl TryFrom<KnowledgeProvenance> for KnowledgeProvenanceResponse {
    type Error = ApiProblem;

    fn try_from(provenance: KnowledgeProvenance) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .written_by(provenance.written_by.map(Into::into))
            .approved_by(provenance.approved_by)
            .edited_by(provenance.edited_by)
            .at(api_time(provenance.at)?)
            .channel(provenance.channel)
            .channel_code(provenance.channel_code)
            .channel_values(provenance.channel_values)
            .mark(provenance.mark)
            .marked_up_to_date(
                provenance
                    .marked_up_to_date
                    .map(KnowledgeMarkSummaryResponse::try_from)
                    .transpose()?,
            )
            .put_back(
                provenance
                    .put_back
                    .map(KnowledgePutBackResponse::try_from)
                    .transpose()?,
            )
            .removed_by(provenance.removed_by)
            .build())
    }
}

impl From<KnowledgeWriter> for KnowledgeWriterResponse {
    fn from(writer: KnowledgeWriter) -> Self {
        Self::builder()
            .person(writer.person)
            .agent(writer.agent.map(Into::into))
            .build()
    }
}

impl From<KnowledgeWriterAgent> for KnowledgeWriterAgentResponse {
    fn from(agent: KnowledgeWriterAgent) -> Self {
        Self::builder()
            .id(agent.id)
            .name(agent.name)
            .vendor(agent.mark.map(|mark| mark.vendor))
            .build()
    }
}

impl TryFrom<KnowledgeRemoval> for KnowledgeRemovalResponse {
    type Error = ApiProblem;

    fn try_from(removal: KnowledgeRemoval) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .by(removal.by)
            .at(api_time(removal.at)?)
            .build())
    }
}

impl TryFrom<KnowledgeEntry> for KnowledgeEntryResponse {
    type Error = ApiProblem;

    fn try_from(entry: KnowledgeEntry) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .space(entry.space.map(Into::into))
            .rule(entry.rule)
            .rule_notice(entry.rule_notice)
            .not_kept_notice(entry.not_kept_notice.map(|notice| notice.english()))
            .moved_notice(entry.moved_notice.map(|notice| notice.english()))
            .effect(entry.effect.map(|notice| notice.english()))
            .id(entry.id)
            .key(entry.key)
            .short_link(entry.short_link)
            .path(entry.path)
            .name(entry.name)
            .version(entry.version)
            .kind(entry.kind.map(Into::into))
            .state(match entry.state {
                lorebay_core::KnowledgeEntryState::ChangeWaiting => "change_waiting",
                lorebay_core::KnowledgeEntryState::Proposed => "proposed",
                lorebay_core::KnowledgeEntryState::InForce => "in_force",
                lorebay_core::KnowledgeEntryState::Removed => "removed",
            })
            .summary(entry.summary)
            .content(entry.content)
            .files(entry.files)
            .provenance(
                entry
                    .provenance
                    .map(KnowledgeProvenanceResponse::try_from)
                    .transpose()?,
            )
            .removed(
                entry
                    .removed
                    .map(KnowledgeRemovalResponse::try_from)
                    .transpose()?,
            )
            .linked_from(entry.linked_from)
            .flags(
                entry
                    .flags
                    .map(|flags| flags.into_iter().map(Into::into).collect()),
            )
            .review_date(entry.review_date)
            .can_mark(entry.can_mark)
            .agent_reads(entry.agent_reads.map(Into::into))
            .build())
    }
}

impl TryFrom<KnowledgeErasedVersion> for KnowledgeErasedVersionResponse {
    type Error = ApiProblem;

    fn try_from(erased: KnowledgeErasedVersion) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .by(erased.by)
            .at(api_time(erased.at)?)
            .build())
    }
}

impl TryFrom<KnowledgeVersion> for KnowledgeVersionResponse {
    type Error = ApiProblem;

    fn try_from(version: KnowledgeVersion) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .rule(version.rule)
            .version(version.version)
            .kind(version.kind)
            .erased(
                version
                    .erased
                    .map(KnowledgeErasedVersionResponse::try_from)
                    .transpose()?,
            )
            .provenance(KnowledgeProvenanceResponse::try_from(version.provenance)?)
            .not_me(version.not_me)
            .taken_back(version.taken_back)
            .previous_path(version.previous_path)
            .previous_name(version.previous_name)
            .request_key(version.request_key)
            .build())
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
    operation_id = "list_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        KnowledgeListQuery,
    ),
    responses(
        (status = 200, body = Page<KnowledgeListItemResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<KnowledgeListQuery>,
) -> Result<Json<Page<KnowledgeListItemResponse>>, ApiProblem> {
    let target = (&caller, path.space.as_str());
    let page = listed(state.library(), target, page_options(&page), query).await?;
    Ok(Json(
        Page::builder()
            .items(
                page.items
                    .into_iter()
                    .map(KnowledgeListItemResponse::from)
                    .collect::<Vec<_>>(),
            )
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

async fn listed(
    library: &LibraryState,
    (caller, space): (&Caller, &str),
    options: PageOptions,
    query: KnowledgeListQuery,
) -> Result<CorePage<KnowledgeListItem>, KnowledgeError> {
    let by_folder_or_keyword = query.prefix.is_some() || query.keyword.is_some();
    match (query.q, query.folder) {
        (None, None) => {
            let filters = KnowledgeFilters::new(query.prefix, query.keyword)?;
            list_knowledge(library, caller, space, options, filters).await
        }
        (Some(words), folder) if !by_folder_or_keyword => {
            let filters = KnowledgeFilters::search(words, folder)?;
            search_knowledge(library, caller, space, options, filters).await
        }
        _ => Err(KnowledgeError::InvalidFilter),
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
    operation_id = "write_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = CreateRequest,
    responses(
        (status = 201, description = "The created entry, a Contributor proposal, or the call stores; staged stores remain open until the last report lands the entry or proposal.", body = KnowledgeCreateResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.path_taken; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; file.secret_found; file.scan_unfinished; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<CreateRequest>,
) -> Result<Response, ApiProblem> {
    if request
        .files
        .as_ref()
        .is_some_and(|files| !files.is_empty())
    {
        return edit_files::create_with_files(&state, &caller, &path, key, request).await;
    }
    create_existing(
        State(state),
        NamespaceCaller(caller),
        ApiPath(path),
        key,
        ApiJson(request),
    )
    .await
}

async fn create_existing<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<CreateRequest>,
) -> Result<Response, ApiProblem> {
    let input = NewKnowledgeEntry::try_from(request.clone())?;
    let space = if key.is_some() {
        read_space(state.library(), &caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        KNOWLEDGE_ROUTE,
        if key.is_some() {
            vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::CreateKnowledgeEntry,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let outcome = match write_once(state.library(), call, async |write| {
        let outcome = create_knowledge_entry(write, &caller, &space, input)
            .boxed()
            .await?;
        record_write_outcome(
            outcome,
            201_u16,
            |entry| &entry.entry.id,
            KnowledgeWriteResponse::try_from,
        )
    })
    .await?
    {
        Written::First(response) => response,
        Written::Repeated(outcome) => {
            replay_write_outcome(state.library(), &caller, &outcome, |entry| {
                KnowledgeWriteResponse::try_from(KnowledgeEntryWrite {
                    entry,
                    removed: Vec::new(),
                })
            })
            .await?
        }
    };
    let body = match outcome {
        KnowledgeOutcome::Direct(entry) => KnowledgeCreateResponse::Entry(Box::new(entry)),
        KnowledgeOutcome::Proposal(batch) => KnowledgeCreateResponse::Proposal(batch),
    };
    Ok((StatusCode::CREATED, Json(body)).into_response())
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    operation_id = "get_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
        ReadQuery,
    ),
    responses(
        (status = 200, description = "The requested version, or the current entry with not_kept_notice when the version is not kept", body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only (reading a past version with r requires a person); a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
#[expect(
    dead_code,
    reason = "utoipa path declaration for the dynamic entry dispatcher"
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiQuery(query): ApiQuery<ReadQuery>,
    language: RequestLanguage,
) -> Result<(HeaderMap, Json<KnowledgeEntryResponse>), ApiProblem> {
    read_entry_with_mode(
        state,
        caller,
        path,
        query,
        ReadMode {
            language,
            recording: ReadRecording::Record,
        },
    )
    .await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReadRecording {
    Record,
    Skip,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ReadMode {
    language: RequestLanguage,
    recording: ReadRecording,
}

async fn read_entry_with_mode<S: WebApiState>(
    state: S,
    caller: Caller,
    path: EntryPath,
    query: ReadQuery,
    mode: ReadMode,
) -> Result<(HeaderMap, Json<KnowledgeEntryResponse>), ApiProblem> {
    let ReadMode {
        language,
        recording,
    } = mode;
    let target = path.target()?;
    let mut entry = match query.r {
        Some(version) => {
            read_knowledge_version(state.library(), &caller, &path.space, target, version).await?
        }
        None => read_knowledge_entry(state.library(), &caller, &path.space, target).await?,
    };
    if recording == ReadRecording::Record
        && matches!(
            entry.state,
            KnowledgeEntryState::InForce | KnowledgeEntryState::ChangeWaiting
        )
        && let Some(space_id) = entry
            .space
            .as_ref()
            .and_then(|space| Uuid::parse_str(&space.id).ok())
        && let Ok(entry_id) = Uuid::parse_str(&entry.id)
    {
        record_knowledge_reads(state.library(), &caller, space_id, &[entry_id]).await;
    }
    let moved_notice = entry.moved_notice.take();
    let not_kept_notice = entry.not_kept_notice.take();
    let mut response = KnowledgeEntryResponse::try_from(entry)?;
    response.moved_notice = moved_notice
        .as_ref()
        .and_then(|notice| notice.render(&language.locale()));
    response.not_kept_notice = not_kept_notice
        .as_ref()
        .and_then(|notice| notice.render(&language.locale()));
    let mut headers = HeaderMap::new();
    if moved_notice.is_some() || not_kept_notice.is_some() {
        language.apply(&mut headers);
    }
    Ok((headers, Json(response)))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    operation_id = "edit_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = ChangeRequest,
    responses(
        (status = 200, body = KnowledgeWriteResponse),
        (status = 201, description = "A Contributor proposal, or the call stores; staged stores remain open until the last report lands the version or proposal.", body = edit_files::EditFilesAnswer),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.rules_limit_reached; knowledge.version_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; file.secret_found; file.scan_unfinished; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ChangeRequest>,
) -> Result<Response, ApiProblem> {
    if request
        .files
        .as_ref()
        .is_some_and(|files| files.iter().any(|item| matches!(item, FileItem::New(_))))
    {
        return edit_files::change_with_files(&state, &caller, &path, key, request).await;
    }
    change_existing(
        State(state),
        NamespaceCaller(caller),
        ApiPath(path),
        key,
        ApiJson(request),
    )
    .await
}

async fn change_existing<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ChangeRequest>,
) -> Result<Response, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let changes = KnowledgeChanges::try_from(request.clone())?;
    let space = if key.is_some() {
        read_space(state.library(), &caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let call = (
        "PATCH",
        ENTRY_ROUTE,
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.entry).map_err(anyhow::Error::from)?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeKnowledgeEntry,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let outcome = match write_once(state.library(), call, async |write| {
        let outcome = change_knowledge_entry(write, &caller, &space, target, changes)
            .boxed()
            .await?;
        record_write_outcome(
            outcome,
            200_u16,
            |entry| &entry.entry.id,
            KnowledgeWriteResponse::try_from,
        )
    })
    .await?
    {
        Written::First(response) => response,
        Written::Repeated(outcome) => {
            replay_write_outcome(state.library(), &caller, &outcome, |entry| {
                KnowledgeWriteResponse::try_from(KnowledgeEntryWrite {
                    entry,
                    removed: Vec::new(),
                })
            })
            .await?
        }
    };
    Ok(outcome.into_response_with(StatusCode::OK))
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    operation_id = "remove_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
        RemoveQuery,
    ),
    responses(
        (status = 200, description = "Removal version", body = WriteResult<KnowledgeEntryResponse>),
        (status = 201, description = "Proposal opened for a Contributor", body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.version_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiQuery(query): ApiQuery<RemoveQuery>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, query.version)?;
    let space = if key.is_some() {
        read_space(state.library(), &caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let call = (
        "DELETE",
        ENTRY_ROUTE,
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.entry).map_err(anyhow::Error::from)?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&query))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DeleteKnowledgeEntry,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let outcome = match write_once(state.library(), call, async |write| {
        let outcome = delete_knowledge_entry(write, &caller, &space, target)
            .boxed()
            .await?;
        record_write_outcome(outcome, 200_u16, |entry| &entry.id, direct_entry_result)
    })
    .await?
    {
        Written::First(response) => response,
        Written::Repeated(outcome) => {
            replay_write_outcome(state.library(), &caller, &outcome, direct_entry_result).await?
        }
    };
    Ok(outcome.into_response_with(StatusCode::OK))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
    operation_id = "get_knowledge_history",
    description = "Lists decided versions. People may read removed entries; agents may read only live entries with a decided version. Past-version content with r remains person-only.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<KnowledgeVersionResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn history<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    page: PageQuery,
) -> Result<Json<Page<KnowledgeVersionResponse>>, ApiProblem> {
    let page = list_knowledge_versions(
        state.library(),
        &caller,
        &path.space,
        path.target()?,
        page_options(&page),
    )
    .await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore",
    operation_id = "restore_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = RestoreRequest,
    responses(
        (status = 200, body = WriteResult<KnowledgeEntryResponse>),
        (status = 201, description = "Proposal opened for a Contributor", body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.rules_limit_reached; knowledge.version_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn restore<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<RestoreRequest>,
) -> Result<Response, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let space = if key.is_some() {
        read_space(state.library(), &caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        RESTORE_ROUTE,
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.entry).map_err(anyhow::Error::from)?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RollBackKnowledgeEntry,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let outcome = match write_once(state.library(), call, async |write| {
        let outcome =
            roll_back_knowledge_entry(write, &caller, &space, target, request.from).await?;
        record_write_outcome(outcome, 200_u16, |entry| &entry.id, direct_entry_result)
    })
    .await?
    {
        Written::First(response) => response,
        Written::Repeated(outcome) => {
            replay_write_outcome(state.library(), &caller, &outcome, direct_entry_result).await?
        }
    };
    Ok(outcome.into_response_with(StatusCode::OK))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move",
    operation_id = "move_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = MoveRequest,
    responses(
        (status = 200, body = WriteResult<KnowledgeEntryResponse>),
        (status = 201, description = "Proposal opened for a Contributor", body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.path_taken; knowledge.version_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn move_entry<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<MoveRequest>,
) -> Result<Response, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    KnowledgeTarget::new(Some(request.to.clone()), None)?;
    let space = if key.is_some() {
        read_space(state.library(), &caller, &path.space).await?.id
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        MOVE_ROUTE,
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.entry).map_err(anyhow::Error::from)?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeKnowledgeEntry,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let outcome = match write_once(state.library(), call, async |write| {
        let outcome = move_knowledge_entry(write, &caller, &space, target, request.to).await?;
        record_write_outcome(outcome, 200_u16, |entry| &entry.id, direct_entry_result)
    })
    .await?
    {
        Written::First(response) => response,
        Written::Repeated(outcome) => {
            replay_write_outcome(state.library(), &caller, &outcome, direct_entry_result).await?
        }
    };
    Ok(outcome.into_response_with(StatusCode::OK))
}

pub(crate) fn routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    apply_body_limit(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/health/reads",
                get(reads::<S>).fallback(async |request: Request| {
                    method_refusal(request.uri().path(), request.method(), "GET, HEAD")
                }),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/health",
                get(health::<S>).fallback(async |request: Request| {
                    method_refusal(request.uri().path(), request.method(), "GET, HEAD")
                }),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/text",
                delete(erase_proposal::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/proposals",
                get(list_proposals::<S>).fallback(async |request: Request| {
                    method_refusal(request.uri().path(), request.method(), "GET, HEAD")
                }),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/rules",
                get(list_rules::<S>).fallback(async |request: Request| {
                    method_refusal(request.uri().path(), request.method(), "GET, HEAD")
                }),
            ),
        sizes.knowledge.max(sizes.comment),
    )
}

/// Entry routes admit Knowledge listing, creation, entry reads, writes, comments and inline files through shared large-body accounting.
pub fn knowledge_entry_routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    let size = sizes.knowledge.max(sizes.comment).max(sizes.file_start);
    apply_limits(
        apply_body_limit(
            Router::new()
                .route(
                    "/namespaces/{namespace}/spaces/{space}/knowledge",
                    get(list::<S>).post(create::<S>),
                )
                .route(
                    "/namespaces/{namespace}/spaces/{space}/knowledge/{*rest}",
                    any(dispatch::<S>),
                ),
            size,
        ),
        RouteLimits::builder().body_limit(size).build(),
    )
    .layer(idempotency_layer())
}

pub(super) fn method_refusal(path: &str, method: &Method, allow: &'static str) -> Response {
    let mut response =
        lorebay_http::ProblemResponse::from(lorebay_http::method_not_allowed(path, method))
            .into_response();
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    response
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RestPath {
    space: String,
    rest: String,
}

#[derive(Clone, Copy, Debug)]
enum EntryOperation {
    Attach,
    Entry,
    History,
    Move,
    NotMe,
    Restore,
    ReviewDate,
    Rule,
    UpToDate,
    Version(i64),
}

#[derive(Clone, Copy, Debug)]
enum EntryAction {
    Attach,
    Change,
    EraseEntry,
    EraseVersion(i64),
    History,
    Move,
    NotMe,
    Read,
    Remove,
    Restore,
    ReviewDate,
    Rule,
    UpToDate,
}

impl EntryOperation {
    const fn allow(self) -> &'static str {
        match self {
            Self::Entry => "GET, HEAD, PATCH, DELETE",
            Self::History => "GET, HEAD, DELETE",
            Self::Version(_) => "DELETE",
            Self::Attach
            | Self::Move
            | Self::NotMe
            | Self::Restore
            | Self::ReviewDate
            | Self::Rule
            | Self::UpToDate => "POST",
        }
    }
}

impl EntryAction {
    const fn is_read(self) -> bool {
        matches!(self, Self::Read | Self::History)
    }

    fn resolve(operation: EntryOperation, method: &Method) -> Option<Self> {
        let verb = if *method == Method::HEAD {
            Method::GET
        } else {
            method.clone()
        };
        match (operation, verb) {
            (EntryOperation::Entry, Method::GET) => Some(Self::Read),
            (EntryOperation::Entry, Method::PATCH) => Some(Self::Change),
            (EntryOperation::Entry, Method::DELETE) => Some(Self::Remove),
            (EntryOperation::History, Method::GET) => Some(Self::History),
            (EntryOperation::History, Method::DELETE) => Some(Self::EraseEntry),
            (EntryOperation::Attach, Method::POST) => Some(Self::Attach),
            (EntryOperation::Version(number), Method::DELETE) => Some(Self::EraseVersion(number)),
            (EntryOperation::Move, Method::POST) => Some(Self::Move),
            (EntryOperation::NotMe, Method::POST) => Some(Self::NotMe),
            (EntryOperation::Restore, Method::POST) => Some(Self::Restore),
            (EntryOperation::ReviewDate, Method::POST) => Some(Self::ReviewDate),
            (EntryOperation::Rule, Method::POST) => Some(Self::Rule),
            (EntryOperation::UpToDate, Method::POST) => Some(Self::UpToDate),
            _ => None,
        }
    }
}

enum PreparedInput {
    Attach(ApiJson<AttachRequest>),
    Change(ApiJson<ChangeRequest>),
    Erase(ApiJson<EraseKnowledgeRequest>),
    HistoryOrRead {
        parts: Parts,
        read_query: Result<ApiQuery<ReadQuery>, ApiProblem>,
    },
    Move(ApiJson<MoveRequest>),
    NotMe(ApiJson<lorebay_core::NotMeKnowledgeInput>),
    Read(ApiQuery<ReadQuery>),
    Remove(ApiQuery<RemoveQuery>),
    RemoveOrErase {
        remove: Result<ApiQuery<RemoveQuery>, ApiProblem>,
        erase: Result<ApiJson<EraseKnowledgeRequest>, ApiProblem>,
    },
    Restore(ApiJson<RestoreRequest>),
    ReviewDate(ApiJson<marks::ReviewDateRequest>),
    Rule(ApiJson<rules::RuleRequest>),
    UpToDate(ApiJson<marks::UpToDateRequest>),
}

fn suffix_pair(entry: &str) -> Option<(&str, EntryOperation)> {
    if let Some((prefix, number)) = entry.rsplit_once("/versions/")
        && let Ok(number) = number.parse::<i64>()
        && number > 0
    {
        return Some((prefix, EntryOperation::Version(number)));
    }
    entry
        .rsplit_once('/')
        .and_then(|(prefix, suffix)| match suffix {
            "history" => Some((prefix, EntryOperation::History)),
            "attach" => Some((prefix, EntryOperation::Attach)),
            "not-me" => Some((prefix, EntryOperation::NotMe)),
            "restore" => Some((prefix, EntryOperation::Restore)),
            "review-date" => Some((prefix, EntryOperation::ReviewDate)),
            "move" => Some((prefix, EntryOperation::Move)),
            "rule" => Some((prefix, EntryOperation::Rule)),
            "up-to-date" => Some((prefix, EntryOperation::UpToDate)),
            _ => None,
        })
}

fn call_operation(
    action: EntryAction,
    has_version: bool,
    caller: &lorebay_core::Caller,
) -> CallOperation {
    match action {
        EntryAction::Attach => CallOperation::Write(WriteOperation::AttachKnowledge),
        EntryAction::EraseEntry | EntryAction::EraseVersion(_) => {
            CallOperation::Write(if caller.is_agent() {
                WriteOperation::AskApproval
            } else {
                WriteOperation::EraseKnowledge
            })
        }
        EntryAction::Read if has_version => CallOperation::Read("get_knowledge_history"),
        EntryAction::Read => CallOperation::Read("get_knowledge"),
        EntryAction::History => CallOperation::Read("get_knowledge_history"),
        EntryAction::Change | EntryAction::Move => {
            CallOperation::Write(WriteOperation::ChangeKnowledgeEntry)
        }
        EntryAction::NotMe => CallOperation::Write(WriteOperation::NotMeKnowledge),
        EntryAction::Remove => CallOperation::Write(WriteOperation::DeleteKnowledgeEntry),
        EntryAction::Restore => CallOperation::Write(WriteOperation::RollBackKnowledgeEntry),
        EntryAction::ReviewDate => CallOperation::Write(WriteOperation::ReviewDateKnowledge),
        EntryAction::Rule => CallOperation::Write(WriteOperation::RuleKnowledge),
        EntryAction::UpToDate => CallOperation::Write(WriteOperation::UpToDateKnowledge),
    }
}

async fn prepare_input<S: WebApiState>(
    state: &S,
    primary_action: Option<EntryAction>,
    secondary_action: Option<EntryAction>,
    request: Request,
) -> Result<(PreparedInput, bool), ApiProblem> {
    if matches!(
        (primary_action, secondary_action),
        (
            Some(EntryAction::Remove),
            Some(EntryAction::EraseEntry | EntryAction::EraseVersion(_))
        )
    ) {
        let (mut parts, body) = request.into_parts();
        let remove = ApiQuery::<RemoveQuery>::from_request_parts(&mut parts, state)
            .await
            .map_err(ApiProblem::from);
        let erase =
            ApiJson::<EraseKnowledgeRequest>::from_request(Request::from_parts(parts, body), state)
                .await
                .map_err(ApiProblem::from);
        return match remove {
            Err(error) if erase.is_err() => Err(error),
            remove => Ok((PreparedInput::RemoveOrErase { remove, erase }, false)),
        };
    }
    if matches!(
        (primary_action, secondary_action),
        (Some(EntryAction::Read), Some(EntryAction::History))
    ) {
        let (mut parts, _) = request.into_parts();
        let read_query = ApiQuery::<ReadQuery>::from_request_parts(&mut parts, state)
            .await
            .map_err(ApiProblem::from);
        let has_version = read_query
            .as_ref()
            .ok()
            .is_some_and(|query| query.0.r.is_some());
        return Ok((
            PreparedInput::HistoryOrRead { parts, read_query },
            has_version,
        ));
    }
    let Some(action) = secondary_action.or(primary_action) else {
        return Err(ApiProblem::not_found());
    };
    prepare_action_input(state, action, request).await
}

async fn prepare_action_input<S: WebApiState>(
    state: &S,
    action: EntryAction,
    request: Request,
) -> Result<(PreparedInput, bool), ApiProblem> {
    match action {
        EntryAction::Attach => Ok((
            PreparedInput::Attach(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::EraseEntry | EntryAction::EraseVersion(_) => Ok((
            PreparedInput::Erase(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::Read => {
            let (mut parts, _) = request.into_parts();
            let query = ApiQuery::<ReadQuery>::from_request_parts(&mut parts, state).await?;
            let has_version = query.0.r.is_some();
            Ok((PreparedInput::Read(query), has_version))
        }
        EntryAction::Change => Ok((
            PreparedInput::Change(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::Remove => {
            let (mut parts, _) = request.into_parts();
            let query = ApiQuery::<RemoveQuery>::from_request_parts(&mut parts, state).await?;
            Ok((PreparedInput::Remove(query), false))
        }
        EntryAction::Move => Ok((
            PreparedInput::Move(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::Restore => Ok((
            PreparedInput::Restore(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::ReviewDate => Ok((
            PreparedInput::ReviewDate(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::Rule => Ok((
            PreparedInput::Rule(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::UpToDate => Ok((
            PreparedInput::UpToDate(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::NotMe => Ok((
            PreparedInput::NotMe(ApiJson::from_request(request, state).await?),
            false,
        )),
        EntryAction::History => Err(ApiProblem::not_found()),
    }
}

async fn dispatch<S: WebApiState>(
    State(state): State<S>,
    request: Request,
) -> Result<Response, Response> {
    let (mut parts, body) = request.into_parts();
    let path = ApiPath::<RestPath>::from_request_parts(&mut parts, &state).await;
    if let Ok(ApiPath(path)) = &path
        && let Some(address) = entry_comment_address(&path.rest)
    {
        let caller = CommentCaller::from_request_parts(&mut parts, &state).await?;
        return dispatch_entry_comments(
            state,
            caller,
            path.space.clone(),
            address,
            Request::from_parts(parts, body),
        )
        .await
        .map_err(IntoResponse::into_response);
    }
    let caller = NamespaceCaller::from_request_parts(&mut parts, &state).await?;
    let path = path.map_err(IntoResponse::into_response)?;
    let key = parts.extensions.get::<IdempotencyKey>().copied();
    let request = Request::from_parts(parts, body);
    dispatch_entry(state, caller, path, key, request)
        .await
        .map_err(IntoResponse::into_response)
}

async fn dispatch_entry<S: WebApiState>(
    state: S,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RestPath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let entry_path = EntryPath {
        space: path.space,
        entry: path.rest,
    };
    let method = request.method().clone();
    let language = request_language(&request);
    let request_path = request.uri().path().to_owned();
    let primary_action = EntryAction::resolve(EntryOperation::Entry, &method);
    let suffix = suffix_pair(&entry_path.entry).map(|(_, op)| op);
    let secondary_action = suffix.and_then(|op| EntryAction::resolve(op, &method));
    if primary_action.is_none() && secondary_action.is_none() {
        return Ok(method_refusal(
            &request_path,
            &method,
            suffix.unwrap_or(EntryOperation::Entry).allow(),
        ));
    }
    let (prepared, has_version) = prepare_input(&state, primary_action, secondary_action, request)
        .boxed()
        .await?;
    let (prepared, repeat_path) =
        erase::prepare_repeat(&state, &caller, (&entry_path, key), prepared)
            .boxed()
            .await?;
    // Marking several entries up to date lets a later item succeed when the first entry is missing.
    let (path, action) =
        if let Some(direct) = direct_entry_action(&entry_path, repeat_path, secondary_action) {
            direct
        } else {
            let (path, operation) = resolve_operation(
                &state,
                &caller,
                (&method, has_version, key.is_some()),
                entry_path,
            )
            .boxed()
            .await?;
            let Some(action) = EntryAction::resolve(operation, &method) else {
                return Ok(method_refusal(&request_path, &method, operation.allow()));
            };
            (path, action)
        };
    let mode = ReadMode {
        language,
        recording: if method == Method::GET {
            ReadRecording::Record
        } else {
            ReadRecording::Skip
        },
    };
    execute_operation(state, caller, (path, action), (prepared, key), mode)
        .boxed()
        .await
}

fn direct_entry_action(
    entry_path: &EntryPath,
    repeat_path: Option<EntryPath>,
    secondary_action: Option<EntryAction>,
) -> Option<(EntryPath, EntryAction)> {
    repeat_path
        .map(|path| (path, secondary_action.unwrap_or(EntryAction::EraseEntry)))
        .or_else(|| {
            if !matches!(secondary_action, Some(EntryAction::UpToDate)) {
                return None;
            }
            suffix_pair(&entry_path.entry).map(|(prefix, _)| {
                (
                    EntryPath {
                        space: entry_path.space.clone(),
                        entry: prefix.to_owned(),
                    },
                    EntryAction::UpToDate,
                )
            })
        })
}

fn request_language(request: &Request) -> RequestLanguage {
    request
        .extensions()
        .get::<RequestLanguage>()
        .copied()
        .unwrap_or(RequestLanguage { asked: None })
}

async fn execute_operation<S: WebApiState>(
    state: S,
    caller: lorebay_core::Caller,
    (path, action): (EntryPath, EntryAction),
    (prepared, key): (PreparedInput, Option<IdempotencyKey>),
    mode: ReadMode,
) -> Result<Response, ApiProblem> {
    let state_extract = State(state.clone());
    let caller = NamespaceCaller(caller);
    let path = ApiPath(path);
    match (action, prepared) {
        (EntryAction::Read, PreparedInput::Read(ApiQuery(query))) => Ok(Box::pin(
            read_entry_with_mode(state, caller.0, path.0, query, mode),
        )
        .await?
        .into_response()),
        (EntryAction::Read, PreparedInput::HistoryOrRead { read_query, .. }) => {
            let ApiQuery(query) = read_query?;
            Ok(
                Box::pin(read_entry_with_mode(state, caller.0, path.0, query, mode))
                    .await?
                    .into_response(),
            )
        }
        (EntryAction::History, PreparedInput::HistoryOrRead { mut parts, .. }) => {
            let page = PageQuery::from_request_parts(&mut parts, &state)
                .await
                .map_err(ApiProblem::from)?;
            Ok(history(state_extract, caller, path, page)
                .await?
                .into_response())
        }
        (other, input) => {
            // Keep the large write future out of every enclosing dispatcher future.
            execute_write_action((state_extract, caller), (path, other), (input, key))
                .boxed()
                .await
        }
    }
}

async fn execute_write_action<S: WebApiState>(
    (state_extract, caller): (State<S>, NamespaceCaller),
    (path, action): (ApiPath<EntryPath>, EntryAction),
    (prepared, key): (PreparedInput, Option<IdempotencyKey>),
) -> Result<Response, ApiProblem> {
    let prepared = match prepared {
        PreparedInput::RemoveOrErase { remove, erase } => match action {
            EntryAction::Remove => PreparedInput::Remove(remove?),
            EntryAction::EraseEntry | EntryAction::EraseVersion(_) => PreparedInput::Erase(erase?),
            _ => return Err(ApiProblem::not_found()),
        },
        prepared => prepared,
    };
    match (action, prepared) {
        (EntryAction::Attach, PreparedInput::Attach(body)) => {
            // Attachment uploads can otherwise exhaust the server stack during text edits.
            attach(state_extract, caller, path, key, body).boxed().await
        }
        (EntryAction::EraseEntry, PreparedInput::Erase(body)) => {
            erase(state_extract, caller, path, key, body).boxed().await
        }
        (EntryAction::EraseVersion(number), PreparedInput::Erase(body)) => {
            erase_version(state_extract, caller, (path, number), key, body)
                .boxed()
                .await
        }
        (EntryAction::Change, PreparedInput::Change(body)) => {
            Ok(change(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        (EntryAction::Remove, PreparedInput::Remove(query)) => {
            Ok(remove(state_extract, caller, path, query, key)
                .boxed()
                .await?
                .into_response())
        }
        (EntryAction::NotMe, PreparedInput::NotMe(body)) => {
            Ok(not_me(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        other => execute_entry_setting_action((state_extract, caller), path, key, other).await,
    }
}

async fn execute_entry_setting_action<S: WebApiState>(
    (state_extract, caller): (State<S>, NamespaceCaller),
    path: ApiPath<EntryPath>,
    key: Option<IdempotencyKey>,
    action: (EntryAction, PreparedInput),
) -> Result<Response, ApiProblem> {
    match action {
        (EntryAction::Move, PreparedInput::Move(body)) => {
            Ok(move_entry(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        (EntryAction::Restore, PreparedInput::Restore(body)) => {
            Ok(restore(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        (EntryAction::ReviewDate, PreparedInput::ReviewDate(body)) => {
            Ok(review_date(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        (EntryAction::Rule, PreparedInput::Rule(body)) => {
            Ok(rule(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        (EntryAction::UpToDate, PreparedInput::UpToDate(body)) => {
            Ok(up_to_date(state_extract, caller, path, key, body)
                .boxed()
                .await?
                .into_response())
        }
        _ => Err(ApiProblem::not_found()),
    }
}

async fn resolve_operation<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    (method, has_version, keyed): (&Method, bool, bool),
    mut path: EntryPath,
) -> Result<(EntryPath, EntryOperation), ApiProblem> {
    let primary_action = EntryAction::resolve(EntryOperation::Entry, method);
    let suffix = suffix_pair(&path.entry).map(|(prefix, op)| (prefix.to_owned(), op));
    let secondary_action = suffix
        .as_ref()
        .and_then(|(_, op)| EntryAction::resolve(*op, method));
    let primary = path.target().ok();
    let secondary = suffix
        .as_ref()
        .and_then(|(prefix, _)| KnowledgeTarget::from_reference(prefix.clone()).ok());
    let primary_refusal = match resolve_live_operation(
        (state, caller),
        (has_version, keyed),
        (primary_action, secondary_action),
        (primary.as_ref(), suffix.as_ref(), secondary.as_ref()),
        &mut path,
    )
    .await?
    {
        Ok(resolved) => return Ok(resolved),
        Err(refusal) => refusal,
    };
    if let Some(resolved) = resolve_left_operation(
        (state, caller),
        (method, has_version),
        (primary_action, secondary_action, primary_refusal.is_some()),
        (primary.as_ref(), suffix.clone(), secondary.as_ref()),
        &mut path,
    )
    .await?
    {
        return Ok(resolved);
    }
    if let Some(refusal) = primary_refusal {
        return Err(refusal.into());
    }
    if keyed
        && matches!(
            secondary_action,
            Some(EntryAction::EraseEntry | EntryAction::EraseVersion(_))
        )
        && let Some((prefix, operation)) = suffix
        && secondary.is_some()
    {
        path.entry = prefix;
        return Ok((path, operation));
    }
    if caller.is_agent()
        && matches!(*method, Method::GET | Method::HEAD)
        && primary.is_some()
        && has_version
    {
        return Ok((path, EntryOperation::Entry));
    }
    Err(ApiProblem::not_found())
}

async fn resolve_live_operation<S: WebApiState>(
    (state, caller): (&S, &lorebay_core::Caller),
    (has_version, keyed): (bool, bool),
    (primary_action, secondary_action): (Option<EntryAction>, Option<EntryAction>),
    (primary, suffix, secondary): (
        Option<&KnowledgeTarget>,
        Option<&(String, EntryOperation)>,
        Option<&KnowledgeTarget>,
    ),
    path: &mut EntryPath,
) -> Result<Result<(EntryPath, EntryOperation), Option<KnowledgeError>>, ApiProblem> {
    let mut primary_refusal = None;
    if let (Some(action), Some(target)) = (primary_action, primary) {
        match resolve_knowledge_target_id(
            state.library(),
            caller,
            &path.space,
            call_operation(action, has_version, caller),
            target,
        )
        .await
        {
            Ok(Some(id)) => {
                if keyed || !action.is_read() {
                    path.entry = id.to_string();
                }
                return Ok(Ok((path.clone(), EntryOperation::Entry)));
            }
            Ok(None) => {}
            Err(KnowledgeError::Caller(error @ CallerError::Refused(_)))
                if secondary_action.is_some() =>
            {
                primary_refusal = Some(KnowledgeError::Caller(error));
            }
            Err(error) => return Err(error.into()),
        }
    }
    if let (Some((prefix, operation)), Some(target)) = (suffix, secondary)
        && let Some(action) = secondary_action.or(primary_action)
        && let Some(id) = resolve_knowledge_target_id(
            state.library(),
            caller,
            &path.space,
            call_operation(action, has_version, caller),
            target,
        )
        .await?
    {
        path.entry = if (keyed || !action.is_read())
            && !matches!(
                action,
                EntryAction::EraseEntry | EntryAction::EraseVersion(_)
            ) {
            id.to_string()
        } else {
            prefix.clone()
        };
        return Ok(Ok((path.clone(), *operation)));
    }
    Ok(Err(primary_refusal))
}

async fn resolve_left_operation<S: WebApiState>(
    (state, caller): (&S, &lorebay_core::Caller),
    (method, has_version): (&Method, bool),
    (primary_action, secondary_action, has_primary_refusal): (
        Option<EntryAction>,
        Option<EntryAction>,
        bool,
    ),
    (primary, suffix, secondary): (
        Option<&KnowledgeTarget>,
        Option<(String, EntryOperation)>,
        Option<&KnowledgeTarget>,
    ),
    path: &mut EntryPath,
) -> Result<Option<(EntryPath, EntryOperation)>, ApiProblem> {
    let is_read = matches!(*method, Method::GET | Method::HEAD);
    if !has_primary_refusal
        && let (Some(action), Some(target)) = (primary_action, primary)
        && let Some(id) = resolve_readable_knowledge_target_id(
            state.library(),
            caller,
            &path.space,
            call_operation(action, has_version, caller),
            target,
        )
        .await?
    {
        if !is_read {
            path.entry = id.to_string();
        }
        return Ok(Some((path.clone(), EntryOperation::Entry)));
    }
    if let (Some((prefix, operation)), Some(target)) = (suffix, secondary)
        && let Some(action) = secondary_action.or(primary_action)
        && let Some(id) = resolve_readable_knowledge_target_id(
            state.library(),
            caller,
            &path.space,
            call_operation(action, has_version, caller),
            target,
        )
        .await?
    {
        path.entry = if is_read
            || matches!(
                action,
                EntryAction::EraseEntry | EntryAction::EraseVersion(_)
            ) {
            prefix
        } else {
            id.to_string()
        };
        return Ok(Some((path.clone(), operation)));
    }
    Ok(None)
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum KnowledgeCreateResponse {
    Entry(Box<KnowledgeWriteResponse>),
    Proposal(SubmittedBatchResponse),
    Stores(edit_files::StoresResponse),
}

impl TryFrom<KnowledgeUpload> for KnowledgeCreateResponse {
    type Error = ApiProblem;

    fn try_from(upload: KnowledgeUpload) -> Result<Self, Self::Error> {
        match upload.outcome {
            KnowledgeWriteOutcome::Direct(entry) => Ok(Self::Entry(Box::new(entry.try_into()?))),
            KnowledgeWriteOutcome::Proposed(proposal) => Ok(Self::Proposal(
                SubmittedBatchResponse::from_submitted(vec![*proposal])?,
            )),
        }
    }
}

pub(super) enum KnowledgeOutcome<R> {
    Direct(R),
    Proposal(SubmittedBatchResponse),
}

impl<R: Serialize> KnowledgeOutcome<R> {
    pub(super) fn into_response_with(self, direct_status: StatusCode) -> Response {
        match self {
            Self::Direct(body) => (direct_status, Json(body)).into_response(),
            Self::Proposal(batch) => (StatusCode::CREATED, Json(batch)).into_response(),
        }
    }
}

fn direct_entry_result(
    entry: KnowledgeEntry,
) -> Result<WriteResult<KnowledgeEntryResponse>, ApiProblem> {
    Ok(WriteResult::done(KnowledgeEntryResponse::try_from(entry)?))
}

pub(super) fn record_write_outcome<T, R>(
    outcome: KnowledgeWriteOutcome<T>,
    direct_status: u16,
    id: impl FnOnce(&T) -> &str,
    map: impl FnOnce(T) -> Result<R, ApiProblem>,
) -> Result<(KnowledgeOutcome<R>, RecordedOutcome), ApiProblem> {
    match outcome {
        KnowledgeWriteOutcome::Direct(entry) => {
            let recorded = RecordedOutcome {
                status: direct_status,
                result_ids: vec![Uuid::parse_str(id(&entry)).map_err(anyhow::Error::from)?],
                erasure_entry_id: None,
            };
            Ok((KnowledgeOutcome::Direct(map(entry)?), recorded))
        }
        KnowledgeWriteOutcome::Proposed(submitted) => {
            let recorded = proposed_outcome(&submitted)?;
            Ok((
                KnowledgeOutcome::Proposal(SubmittedBatchResponse::from_submitted(vec![
                    *submitted,
                ])?),
                recorded,
            ))
        }
    }
}

pub(super) fn proposed_outcome(
    submitted: &SubmittedPersonRequest,
) -> Result<RecordedOutcome, ApiProblem> {
    let proposal_id = submitted
        .proposal_ids
        .first()
        .ok_or_else(|| anyhow::anyhow!("Submitted proposal id missing"))?;
    Ok(RecordedOutcome {
        status: 201_u16,
        result_ids: vec![
            Uuid::parse_str(&submitted.person_request.details.id).map_err(anyhow::Error::from)?,
            Uuid::parse_str(proposal_id).map_err(anyhow::Error::from)?,
        ],
        erasure_entry_id: None,
    })
}

pub(super) async fn repeat_proposal(
    library: &LibraryState,
    caller: &Caller,
    outcome: &RecordedOutcome,
) -> Result<SubmittedBatchResponse, ApiProblem> {
    let submitted =
        read_submitted_person_requests(library, caller, &outcome.result_ids[1..]).await?;
    SubmittedBatchResponse::from_submitted(submitted)
}

async fn replay_write_outcome<R>(
    library: &LibraryState,
    caller: &Caller,
    outcome: &RecordedOutcome,
    map: impl FnOnce(KnowledgeEntry) -> Result<R, ApiProblem>,
) -> Result<KnowledgeOutcome<R>, ApiProblem> {
    // POST /knowledge returns 201 for both outcomes; [request_id, proposal_id] marks a proposal replay without a schema change.
    if outcome.result_ids.len() == 2 {
        Ok(KnowledgeOutcome::Proposal(
            repeat_proposal(library, caller, outcome).await?,
        ))
    } else {
        let entry =
            read_knowledge_entry_plain_by_id(library, caller, &outcome.result_ids[0].to_string())
                .await?;
        Ok(KnowledgeOutcome::Direct(map(entry)?))
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeWriteResponse {
    outcome: WriteOutcome,
    #[serde(flatten)]
    entry: KnowledgeEntryResponse,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed_text: Vec<String>,
}

impl TryFrom<KnowledgeEntryWrite> for KnowledgeWriteResponse {
    type Error = ApiProblem;
    fn try_from(written: KnowledgeEntryWrite) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            entry: written.entry.try_into()?,
            removed_text: written.removed,
        })
    }
}

const KNOWLEDGE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge";
const ENTRY_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}";
const RESTORE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore";
const MOVE_ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move";

mod proposals;
mod rules;

pub(crate) use proposals::KnowledgeProposalEntryFileResponse;
