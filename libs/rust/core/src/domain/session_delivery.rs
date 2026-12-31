use std::slice;
use std::sync::{Arc, Mutex};

use lorebay_messages::{Catalogs, Locale, Value, message};
use lorebay_types::Secret;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_members::{AgentAdmission, AgentMembershipError, read_agent_admissions_in};
use super::agent_session_tasks::{
    OtherAgentTasks, SessionStartMore, add_other_agent_tasks, read_agent_session_start_tasks_in,
};
use super::agent_waiting::{AgentWaiting, SESSION_START_OPERATION, read_agent_waiting_in};
use super::knowledge_part5::{
    KnowledgeMap, SessionRule, SpacePart5, build_space_part5_in_transaction,
};
use super::pagination::PageOptions;
use super::personal_context::{
    PersonalContextDelivery, PersonalContextError, read_personal_context_for_delivery,
};
use super::request_arrivals::{record_session_start_floor, record_session_start_floor_in};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, check_space_unlocked, refuse_membership,
};
use super::space_news::{SpaceNews, start_space_news};
use super::space_state::{SpaceEntry, open_space};
use super::spaces::{Space, SpaceError, SpaceIdentity, read_agent_session_start_spaces_in};
use super::stored::{require_stored_id, stored_id, stored_time};
use super::task_access::TaskAccessError;
use super::tenants::{NamespaceIdentity, TenantError, tenants_by_id};
use super::{
    CallerError, KnowledgeError, NamespaceTaskSummary, PersonRequestError, TaskError,
    validate_agent_session_key,
};
use crate::caller_policy::target_space_row;
use crate::entity::{member, space, space_agent_delivery, space_person};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    DeliveryKey, GoalRepository, MemberRepository, PersonRepository, SpaceAgentDeliveryRepository,
    SpaceRepository, delivery_active_update, pair_columns,
};
use crate::{
    AgentIdentity, CallContext, CallTarget, Caller, DeliveryAgentCheck, IneligibleReason,
    LibraryState, OperationHandle, PersonalContextAccess, Write, WriteOperation, messages,
    require_live_tenant,
};

/// Shared slot populated by HTTP caller extractors for post-response delivery.
#[derive(Clone, Debug, Default)]
pub struct DeliveryCaller(pub Arc<Mutex<Option<Caller>>>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryMode {
    Direct,
    Ordinary,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryAgentSource {
    Bound(String),
    Explicit(String),
    Implicit,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeliveryRequest {
    pub mode: DeliveryMode,
    pub selection: DeliveryAgentSource,
    #[builder(default = None)]
    pub session: Option<String>,
    /// Whether a session start tells of others' work.
    #[builder(default = false)]
    pub news: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SessionBinding {
    pub connection: String,
    pub session: String,
    pub agent: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SessionSponsor {
    pub id: String,
    pub name: String,
}

/// The namespace a session works in.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SessionNamespace {
    #[serde(flatten)]
    pub identity: NamespaceIdentity,
    /// The name its person's web shows for it, in their language.
    pub shown_name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SessionStart {
    pub agent: AgentIdentity,
    /// The person's BCP 47 language tag.
    pub language: String,
    pub namespace: SessionNamespace,
    pub sponsor: SessionSponsor,
    pub binding: SessionBinding,
    pub spaces: Vec<Space>,
    pub pending: Vec<AgentAdmission>,
    pub tasks: Vec<NamespaceTaskSummary>,
    pub more: SessionStartMore,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_agent_tasks: Option<OtherAgentTasks>,
    pub waiting: AgentWaiting,
    pub space: SpaceIdentity,
    pub space_id: String,
    pub space_instruction: String,
    pub rules: Vec<SessionRule>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personal_context: Option<PersonalContextDelivery>,
    pub map: KnowledgeMap,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<SpaceNews>,
    pub text: Secret<String>,
    /// The length in bytes of the space's own part, which ends `text`.
    #[serde(skip)]
    #[builder(default = 0)]
    space_text_len: usize,
    #[serde(skip)]
    #[builder(default = 0)]
    pub arrival_floor_seq: i64,
    #[serde(skip)]
    #[builder(default = Vec::new())]
    pub sent_back_arrivals: Vec<Uuid>,
}

#[derive(Clone, Debug)]
pub enum SessionDelivery {
    Context(Box<SpacePart5>),
    Start(Box<SessionStart>),
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DeliveryError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Knowledge(#[from] KnowledgeError),
    #[error(transparent)]
    Membership(#[from] AgentMembershipError),
    #[error("Not found")]
    NotFound,
    #[error(transparent)]
    PersonalContext(#[from] PersonalContextError),
    #[error(transparent)]
    Request(#[from] PersonRequestError),
    #[error(transparent)]
    Space(#[from] SpaceError),
    #[error(transparent)]
    SpaceAccess(#[from] SpaceAccessError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl DeliveryError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Knowledge(error) => error.code(),
            Self::Membership(AgentMembershipError::Caller(error)) => error.code(),
            Self::Membership(AgentMembershipError::Space(error)) => error.code(),
            Self::Membership(_) | Self::NotFound => "not_found.generic",
            Self::PersonalContext(error) => error.code(),
            Self::Request(error) => error.code(),
            Self::Space(error) => error.code(),
            Self::SpaceAccess(error) => error.code(),
            Self::Task(error) => error.code(),
            Self::Tenant(error) => error.code(),
        }
    }

    fn is_caller_refusal(&self) -> bool {
        let caller = match self {
            Self::Caller(error)
            | Self::Knowledge(KnowledgeError::Caller(error))
            | Self::Membership(AgentMembershipError::Caller(error))
            | Self::PersonalContext(PersonalContextError::Caller(error))
            | Self::PersonalContext(PersonalContextError::Knowledge(KnowledgeError::Caller(
                error,
            )))
            | Self::Request(PersonRequestError::Caller(error))
            | Self::Request(PersonRequestError::Knowledge(KnowledgeError::Caller(error)))
            | Self::Space(SpaceError::Caller(error))
            | Self::Space(SpaceError::Tenant(TenantError::Caller(error)))
            | Self::Task(TaskError::Caller(error))
            | Self::Tenant(TenantError::Caller(error)) => error,
            Self::Knowledge(KnowledgeError::Access(access))
            | Self::Membership(AgentMembershipError::Space(access))
            | Self::PersonalContext(PersonalContextError::Access(access))
            | Self::PersonalContext(PersonalContextError::Knowledge(KnowledgeError::Access(
                access,
            )))
            | Self::Request(PersonRequestError::Access(access))
            | Self::Request(PersonRequestError::Knowledge(KnowledgeError::Access(access)))
            | Self::Request(PersonRequestError::Task(TaskAccessError::Space(access)))
            | Self::Space(SpaceError::Access(access))
            | Self::SpaceAccess(access)
            | Self::Task(TaskError::Access(TaskAccessError::Space(access))) => {
                return matches!(
                    access,
                    SpaceAccessError::Caller(CallerError::Refused(_))
                        | SpaceAccessError::Tenant(TenantError::Caller(CallerError::Refused(_)))
                );
            }
            Self::Internal(error) => {
                return matches!(
                    error.downcast_ref::<CallerError>(),
                    Some(CallerError::Refused(_))
                );
            }
            _ => return false,
        };
        matches!(caller, CallerError::Refused(_))
    }
}

pub async fn session_namespace(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    locale: Locale,
) -> Result<SessionNamespace, TenantError> {
    let tenant = tenants_by_id(transaction, slice::from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or(TenantError::NotFound)?;
    let identity = NamespaceIdentity::new(caller.tenant_kind, tenant);
    let shown_name = identity
        .person_name
        .as_ref()
        .and_then(|person| {
            message!(
                messages,
                "core-personal-namespace-name",
                person = Value::Text(person.clone())
            )
            .render(&locale)
        })
        .unwrap_or_else(|| identity.name.clone());
    Ok(SessionNamespace {
        identity,
        shown_name,
    })
}

/// Delivers session start after a committed join, omitting it if a caller check refuses.
/// It asks for a first goal where the space has none.
pub async fn deliver_join_session(
    state: &LibraryState,
    caller: &Caller,
    target: CallTarget<'_>,
    request: DeliveryRequest,
) -> Result<Option<SessionDelivery>, DeliveryError> {
    match deliver_session(state, caller, target, request).await {
        Err(error) if error.is_caller_refusal() => Ok(None),
        // Asked on every join answer, so a replayed key answers as the first call did.
        Ok(Some(SessionDelivery::Start(mut start))) => {
            ask_for_first_goal(state, &mut start).await?;
            Ok(Some(SessionDelivery::Start(start)))
        }
        result => result,
    }
}

/// Adds to the opening of a session start, once, a request for the space's first goal.
pub async fn ask_for_first_goal(
    state: &LibraryState,
    start: &mut SessionStart,
) -> Result<(), DeliveryError> {
    state
        .run_server_read(async |handle| add_first_goal_ask(handle.transaction(), start).await)
        .await
}

/// Delivers authorized session start or space-switch Part 5 after the main call completes.
pub async fn deliver_session(
    state: &LibraryState,
    caller: &Caller,
    target: CallTarget<'_>,
    request: DeliveryRequest,
) -> Result<Option<SessionDelivery>, DeliveryError> {
    validate_agent_session_key(request.session.as_deref())?;
    let (Some(sign_in_id), Some(agent)) = (caller.agent_sign_in_id.as_deref(), &caller.agent)
    else {
        return Ok(None);
    };
    let mut selected_caller = caller.clone();
    selected_caller.agent_session_key = request.session.clone();
    let ids = DeliveryIds {
        tenant: parse_id(&selected_caller.tenant_id)?,
        person: parse_id(selected_caller.person_id())?,
        sign_in: parse_id(sign_in_id)?,
        agent: parse_id(&agent.id)?,
    };
    let tagged_key = tagged_session_key(request.session.as_deref(), sign_in_id);
    let locale = match request.mode {
        DeliveryMode::Direct => Some(state.person_locale(caller).await?),
        DeliveryMode::Ordinary => None,
    };
    let keys = (&request, ids, tagged_key.as_str(), locale);
    let Some(snapshot) = read_delivery_snapshot(state, &selected_caller, target, keys).await?
    else {
        return Ok(None);
    };
    let mut delivery = match snapshot {
        SnapshotOutcome::FastPath(delivery) => {
            if let Some(SessionDelivery::Start(ref start)) = delivery {
                record_session_start_floor(
                    state,
                    &selected_caller,
                    start.arrival_floor_seq,
                    &start.sent_back_arrivals,
                )
                .await?;
            }
            delivery
        }
        SnapshotOutcome::NeedsWrite(plan) => {
            let locale = match locale {
                Some(locale) => locale,
                None => state.person_locale(caller).await?,
            };
            let keys = (&request, ids, tagged_key.as_str(), locale);
            run_delivery_write(state, &selected_caller, keys, plan).await?
        }
    };
    if let Some(ref delivered) = delivery {
        record_delivered_rules(state, &selected_caller, delivered).await;
    }
    if request.news
        && let Some(SessionDelivery::Start(start)) = &mut delivery
    {
        // Boxed, or callers' futures grow past the default test stack.
        Box::pin(add_space_news(state, &selected_caller, start)).await;
    }
    Ok(delivery)
}

async fn record_delivered_rules(state: &LibraryState, caller: &Caller, delivery: &SessionDelivery) {
    let (space_id, rules) = match delivery {
        SessionDelivery::Start(start) => (&start.space_id, start.rules.as_slice()),
        SessionDelivery::Context(part5) => (&part5.space.id, part5.rules.as_slice()),
    };
    let Some(space_uuid) = stored_id(space_id) else {
        return;
    };
    let ids: Vec<Uuid> = rules
        .iter()
        .filter_map(|rule| stored_id(&rule.id))
        .collect();
    super::record_knowledge_reads(state, caller, space_uuid, &ids).await;
}

/// Adds others' work to a committed start, ahead of the space's own part.
async fn add_space_news(state: &LibraryState, caller: &Caller, start: &mut SessionStart) {
    let Some(space_id) = stored_id(&start.space_id) else {
        return;
    };
    let caller = Caller {
        agent: Some(start.agent.clone()),
        ..caller.clone()
    };
    let Some(news) = start_space_news(state, &caller, space_id).await else {
        return;
    };
    // Only the opening changes after assembly, so the space's part still ends the text.
    let text = start.text.expose();
    let (before, space_text) = text.split_at(text.len() - start.space_text_len);
    let before = before.strip_suffix("\n\n").unwrap_or(before);
    start.text = Secret::from(join_parts([before, &news.text(), space_text]));
    start.news = Some(news);
}

fn join_parts(parts: [&str; 3]) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

async fn add_first_goal_ask(
    tx: &DatabaseTransaction,
    start: &mut SessionStart,
) -> Result<(), DeliveryError> {
    let goals = GoalRepository::builder().connection(tx).build();
    let ask = format!("No goals yet. Ask {} what to work on.", start.sponsor.name);
    let text = start.text.expose();
    // A join right after a lead's OK is asked by both, so look before adding.
    if text.contains(&ask) || goals.any_in_space(parse_id(&start.space_id)?).await? {
        return Ok(());
    }
    let text = match text.split_once("\n\n") {
        Some((opening, rest)) => format!("{opening} {ask}\n\n{rest}"),
        None => format!("{text} {ask}"),
    };
    start.text = Secret::from(text);
    Ok(())
}

#[derive(Clone, Copy)]
struct DeliveryIds {
    tenant: Uuid,
    person: Uuid,
    sign_in: Uuid,
    agent: Uuid,
}

struct WritePlan {
    space_id: Uuid,
    snapshot_admission: Uuid,
    inferred: bool,
}

enum SnapshotOutcome {
    FastPath(Option<SessionDelivery>),
    NeedsWrite(WritePlan),
}

struct LockedDeliveryState {
    person: space_person::Model,
    space: space::Model,
    sponsor_member: member::Model,
    agent_member: member::Model,
    admission: Uuid,
}

impl DeliveryAgentSource {
    fn as_check(&self) -> DeliveryAgentCheck<'_> {
        match self {
            Self::Bound(id) => DeliveryAgentCheck::Bound(id),
            Self::Explicit(id) => DeliveryAgentCheck::Explicit(id),
            Self::Implicit => DeliveryAgentCheck::Implicit,
        }
    }
}

pub(super) fn tagged_session_key(session: Option<&str>, sign_in_id: &str) -> String {
    match session {
        Some(plugin) => format!("p:{plugin}"),
        None => format!("s:{sign_in_id}"),
    }
}

/// Tells the agent which language to use for new material it writes for its person.
pub fn session_language_instruction(person: &str, locale: Locale) -> String {
    let language = match locale.as_str() {
        "en" => "English (en)",
        "zh-CN" => "Simplified Chinese (zh-CN)",
        tag => tag,
    };
    format!(
        "Write your questions, results and Knowledge for {person} in {language}, unless the space or {person} says otherwise."
    )
}

/// Says who the agent is and what waits, for an agent that has no plugin to say it.
fn session_opening(
    (agent, person, space): (&str, &str, &str),
    waiting: &AgentWaiting,
    rules: usize,
    locale: Locale,
) -> String {
    let waiting = match waiting.elsewhere + waiting.more + waiting.items.len() as u64 {
        0 => format!("Nothing is waiting on {person}."),
        1 => format!("1 request is waiting on {person}."),
        count => format!("{count} requests are waiting on {person}."),
    };
    let rules = match rules {
        0 => String::new(),
        1 => " Rules: 1 entry.".to_owned(),
        count => format!(" Rules: {count} entries."),
    };
    let language = session_language_instruction(person, locale);
    format!("You are {agent}, {person}'s agent in {space}. {waiting}{rules}\n\n{language}")
}

fn parse_id(raw: &str) -> Result<Uuid, DeliveryError> {
    stored_id(raw).ok_or(DeliveryError::NotFound)
}

fn start_page(state: &LibraryState) -> PageOptions {
    PageOptions {
        page_size: state.settings().core.pages.largest.into(),
        cursor: None,
    }
}

fn map_delivery_caller_error(error: anyhow::Error) -> DeliveryError {
    match error.downcast::<CallerError>() {
        Ok(caller_error) => DeliveryError::Caller(caller_error),
        Err(error) => DeliveryError::Internal(error),
    }
}

fn map_space_access_error(error: SpaceAccessError) -> DeliveryError {
    match error {
        SpaceAccessError::NotFound | SpaceAccessError::Tenant(TenantError::NotFound) => {
            DeliveryError::NotFound
        }
        other => DeliveryError::SpaceAccess(other),
    }
}

async fn allow_session_start_space(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space_id: &str,
) -> Result<(), DeliveryError> {
    state
        .allow_caller_policy(
            transaction,
            &CallContext {
                caller,
                operation: SESSION_START_OPERATION.into(),
                target: CallTarget::Space(space_id),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?
        .map_err(DeliveryError::Caller)
}

async fn read_delivery_snapshot(
    state: &LibraryState,
    caller: &Caller,
    target: CallTarget<'_>,
    (request, ids, tagged_key, locale): (&DeliveryRequest, DeliveryIds, &str, Option<Locale>),
) -> Result<Option<SnapshotOutcome>, DeliveryError> {
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            match require_live_tenant(tx, &caller.tenant_id).await {
                Ok(()) => {}
                Err(TenantError::NotFound) => return Err(DeliveryError::NotFound),
                Err(error) => return Err(error.into()),
            }
            let Some((space_uuid, inferred)) =
                resolve_snapshot_space(state, handle, caller, target).await?
            else {
                return Ok(None);
            };
            let space_id_str = space_uuid.to_string();
            let Some(authorized) = delivery_space(handle, caller, target, &space_id_str).await?
            else {
                return Ok(None);
            };
            allow_session_start_space(state, tx, caller, &space_id_str).await?;
            let Some(snapshot_admission) =
                snapshot_missing_delivery(tx, (ids, tagged_key), space_uuid).await?
            else {
                let Some(locale) = locale else {
                    return Ok(Some(SnapshotOutcome::FastPath(None)));
                };
                let start = build_fast_path_start(
                    state,
                    handle,
                    caller,
                    (request, ids, locale),
                    authorized,
                )
                .await?;
                return Ok(Some(SnapshotOutcome::FastPath(Some(
                    SessionDelivery::Start(Box::new(start)),
                ))));
            };
            Ok(Some(SnapshotOutcome::NeedsWrite(WritePlan {
                space_id: space_uuid,
                snapshot_admission,
                inferred,
            })))
        })
        .await
}

async fn delivery_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
    space: &str,
) -> Result<Option<AuthorizedSpace>, DeliveryError> {
    match check_space_unlocked(OperationAccess::Read(handle), caller, space, READ_ROLES).await {
        Ok(authorized) => Ok(Some(authorized)),
        Err(error) => {
            if matches!(
                error,
                SpaceAccessError::Archived { .. }
                    | SpaceAccessError::AgentDisconnected { .. }
                    | SpaceAccessError::AgentDeclined { .. }
                    | SpaceAccessError::AgentJoinWaiting { .. }
                    | SpaceAccessError::AgentJoinWithdrawn { .. }
                    | SpaceAccessError::SponsorRemoved(_)
                    | SpaceAccessError::NotFound
            ) && super::reads_archive_target(handle, caller, target).await?
            {
                return Ok(None);
            }
            if let Some(refusal) =
                crate::archived_agent_refusal(handle.transaction(), caller, target).await?
            {
                return Err(DeliveryError::Caller(refusal));
            }
            Err(map_space_access_error(error))
        }
    }
}

async fn snapshot_missing_delivery(
    tx: &DatabaseTransaction,
    (ids, tagged_key): (DeliveryIds, &str),
    space_uuid: Uuid,
) -> Result<Option<Uuid>, DeliveryError> {
    let member = MemberRepository::builder()
        .connection(tx)
        .build()
        .by_agent(space_uuid, ids.agent)
        .await?
        .ok_or(DeliveryError::NotFound)?;
    let admission = member.agent_admission.ok_or(DeliveryError::NotFound)?;
    let key = DeliveryKey::builder()
        .tenant_id(ids.tenant)
        .agent_sign_in_id(ids.sign_in)
        .agent_id(ids.agent)
        .session_key(tagged_key)
        .build();
    let stored = SpaceAgentDeliveryRepository::builder()
        .connection(tx)
        .build()
        .find(key)
        .await?;
    let needs_write = stored.is_none_or(|row| pair_columns(&row) != (space_uuid, admission))
        || member.session_start_due;
    Ok(needs_write.then_some(admission))
}

async fn resolve_snapshot_space(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
) -> Result<Option<(Uuid, bool)>, DeliveryError> {
    if target != CallTarget::None {
        let Some(row) = target_space_row(handle.transaction(), caller, target).await? else {
            return Ok(None);
        };
        return Ok(Some((row.id, false)));
    }
    let page = read_agent_session_start_spaces_in(state, handle, caller, start_page(state)).await?;
    if page.items.len() == 1 && page.next_cursor.is_none() {
        return Ok(Some((parse_id(&page.items[0].id)?, true)));
    }
    Ok(None)
}

async fn build_fast_path_start(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (request, ids, locale): (&DeliveryRequest, DeliveryIds, Locale),
    authorized: super::space_access::AuthorizedSpace,
) -> Result<SessionStart, DeliveryError> {
    let tx = handle.transaction();
    let agent = state
        .verify_delivery_agent(
            tx,
            caller,
            request.session.as_deref(),
            request.selection.as_check(),
        )
        .await
        .map_err(map_delivery_caller_error)?;
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .filter(|row| row.removed_at.is_none())
        .ok_or(DeliveryError::NotFound)?;
    let human = MemberRepository::builder()
        .connection(tx)
        .build()
        .by_space_and_account(&authorized.space.id.to_string(), caller.person_id())
        .await?
        .ok_or(DeliveryError::NotFound)?;
    let posts = match state.personal_context_access(tx, caller).await? {
        PersonalContextAccess::PersonalTool => false,
        PersonalContextAccess::Ineligible(IneligibleReason::AgentAudience) => true,
        _ => return Err(DeliveryError::NotFound),
    };
    let personal_context = read_personal_context_for_delivery(
        state,
        tx,
        caller,
        (ids.tenant, authorized.space.id, &authorized.space.name),
        (&person, &human),
    )
    .await?;
    let part5 = build_space_part5_in_transaction(
        tx,
        state.settings(),
        authorized.identity(handle).await?,
        personal_context,
    )
    .await?;
    assemble_session_start_in(
        state,
        handle,
        caller,
        (&agent, &person, posts, locale),
        part5,
    )
    .await
}

async fn run_delivery_write(
    state: &LibraryState,
    caller: &Caller,
    (request, ids, tagged_key, locale): (&DeliveryRequest, DeliveryIds, &str, Locale),
    plan: WritePlan,
) -> Result<Option<SessionDelivery>, DeliveryError> {
    let space_id_str = plan.space_id.to_string();
    state
        .run_write(async |write| {
            write
                .begin_operation(
                    caller,
                    WriteOperation::RecordSpaceContextDelivery,
                    CallTarget::Space(&space_id_str),
                )
                .await??;
            crate::lock_tenant_for_write(write.transaction(), &caller.tenant_id).await?;
            let mut verified_caller = caller.clone();
            let verified = state
                .verify_delivery_caller(
                    write.transaction(),
                    &verified_caller,
                    request.session.as_deref(),
                    request.selection.as_check(),
                )
                .await
                .map_err(map_delivery_caller_error)?;
            verified_caller.agent = Some(verified.agent.clone());
            let Some(locked) =
                lock_and_revalidate(state, write.transaction(), &verified_caller, ids, &plan)
                    .await?
            else {
                write.finish_without_record();
                return Ok(None);
            };
            finish_delivery_write(
                write,
                &verified_caller,
                (request.mode, ids, tagged_key, locale),
                (&verified.agent, verified.posts),
                locked,
            )
            .await
        })
        .await
}

async fn lock_and_revalidate(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    ids: DeliveryIds,
    plan: &WritePlan,
) -> Result<Option<LockedDeliveryState>, DeliveryError> {
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .share_by_id(ids.tenant, ids.person)
        .await?
        .filter(|row| row.removed_at.is_none())
        .ok_or(DeliveryError::NotFound)?;
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_delivery_members(ids.tenant, plan.space_id, ids.person, ids.agent)
        .await?;
    let (sponsor_member, agent_member) =
        verify_locked_delivery_members(tx, &state.settings().catalogs, caller, ids, members)
            .await?;
    let space = SpaceRepository::builder()
        .connection(tx)
        .build()
        .key_share_by_id(ids.tenant, plan.space_id)
        .await?
        .ok_or(DeliveryError::NotFound)?;
    let admission = agent_member
        .agent_admission
        .ok_or(DeliveryError::NotFound)?;
    if admission != plan.snapshot_admission {
        return Ok(None);
    }
    let space_id_str = plan.space_id.to_string();
    let read_handle = OperationHandle::Read(tx, &state.settings().catalogs);
    allow_session_start_space(state, tx, caller, &space_id_str).await?;
    check_space_unlocked(
        OperationAccess::Read(read_handle),
        caller,
        &space_id_str,
        READ_ROLES,
    )
    .await
    .map_err(map_space_access_error)?;
    if plan.inferred {
        let page =
            read_agent_session_start_spaces_in(state, read_handle, caller, start_page(state))
                .await?;
        if page.items.len() != 1 || page.next_cursor.is_some() || page.items[0].id != space_id_str {
            return Ok(None);
        }
    }
    Ok(Some(LockedDeliveryState {
        person,
        space,
        sponsor_member,
        agent_member,
        admission,
    }))
}

async fn verify_locked_delivery_members(
    tx: &DatabaseTransaction,
    catalogs: &Catalogs,
    caller: &Caller,
    ids: DeliveryIds,
    members: Vec<member::Model>,
) -> Result<(member::Model, member::Model), DeliveryError> {
    let mut sponsor = None;
    let mut agent = None;
    for row in members {
        if row.agent_id.is_none() && row.account_id == ids.person && row.state == "active" {
            sponsor = Some(row);
        } else if row.agent_id == Some(ids.agent) && row.account_id == ids.person {
            agent = Some(row);
        }
    }
    let agent_member = agent.ok_or(DeliveryError::NotFound)?;
    if agent_member.state != "active" {
        refuse_membership(tx, catalogs, caller, &agent_member)
            .await
            .map_err(map_space_access_error)?;
    }
    let sponsor_member = sponsor.ok_or(DeliveryError::NotFound)?;
    Ok((sponsor_member, agent_member))
}

async fn finish_delivery_write(
    write: &mut Write<'_>,
    caller: &Caller,
    (mode, ids, tagged_key, locale): (DeliveryMode, DeliveryIds, &str, Locale),
    (agent, posts): (&AgentIdentity, bool),
    locked: LockedDeliveryState,
) -> Result<Option<SessionDelivery>, DeliveryError> {
    open_space(write, locked.space.id, SpaceEntry::Other)
        .await
        .map_err(map_space_access_error)?;
    let tx = write.transaction();
    let state = write.state();
    let personal_context = read_personal_context_for_delivery(
        state,
        tx,
        caller,
        (ids.tenant, locked.space.id, &locked.space.name),
        (&locked.person, &locked.sponsor_member),
    )
    .await?;
    let now = stored_time(state.now_millis()?)?;
    let (existing, inserted, changed) = claim_delivery_row(
        tx,
        (ids, tagged_key),
        (locked.space.id, locked.admission),
        now,
    )
    .await?;
    let deliver_start = mode == DeliveryMode::Direct || locked.agent_member.session_start_due;
    if !deliver_start && !changed {
        write.finish_without_record();
        return Ok(None);
    }
    let delivery = build_delivery_result(
        write,
        caller,
        (deliver_start, locked.space.id, &locked.person, locale),
        (
            agent,
            posts,
            personal_context,
            locked.agent_member.session_start_due,
        ),
    )
    .await?;
    let mutated = persist_delivery_mutation(
        write.transaction(),
        (ids.tenant, locked.space.id, locked.admission, now),
        locked.agent_member.id,
        (inserted, changed, locked.agent_member.session_start_due),
        existing,
    )
    .await?;
    if mutated {
        write.record(
            WriteOperation::RecordSpaceContextDelivery,
            &caller.tenant_id,
            vec![object_refs("space", locked.space.id, Some(locked.space.id))],
        );
    } else {
        write.finish_without_record();
    }
    Ok(Some(delivery))
}

async fn build_delivery_result(
    write: &mut Write<'_>,
    caller: &Caller,
    (deliver_start, space_id, sponsor, locale): (bool, Uuid, &space_person::Model, Locale),
    (agent, posts, personal_context, first): (
        &AgentIdentity,
        bool,
        Option<PersonalContextDelivery>,
        bool,
    ),
) -> Result<SessionDelivery, DeliveryError> {
    let tx = write.transaction();
    let state = write.state();
    let read_handle = OperationHandle::Read(tx, &state.settings().catalogs);
    let authorized = check_space_unlocked(
        OperationAccess::Read(read_handle),
        caller,
        &space_id.to_string(),
        READ_ROLES,
    )
    .await
    .map_err(map_space_access_error)?;
    let mut part5 = build_space_part5_in_transaction(
        tx,
        state.settings(),
        authorized.identity(read_handle).await?,
        personal_context,
    )
    .await?;
    if !deliver_start {
        if !posts {
            add_other_agent_tasks((state, read_handle), caller, (&mut part5, space_id)).await?;
        }
        return Ok(SessionDelivery::Context(Box::new(part5)));
    }
    let mut start = assemble_session_start_in(
        state,
        read_handle,
        caller,
        (agent, sponsor, posts, locale),
        part5,
    )
    .await?;
    if first {
        add_first_goal_ask(tx, &mut start).await?;
    }
    record_session_start_floor_in(
        write,
        caller,
        start.arrival_floor_seq,
        &start.sent_back_arrivals,
    )
    .await?;
    Ok(SessionDelivery::Start(Box::new(start)))
}

async fn claim_delivery_row(
    tx: &DatabaseTransaction,
    (ids, tagged_key): (DeliveryIds, &str),
    (space_id, admission): (Uuid, Uuid),
    now: DateTimeWithTimeZone,
) -> Result<(Option<space_agent_delivery::Model>, bool, bool), DeliveryError> {
    let key = DeliveryKey::builder()
        .tenant_id(ids.tenant)
        .agent_sign_in_id(ids.sign_in)
        .agent_id(ids.agent)
        .session_key(tagged_key)
        .build();
    let repo = SpaceAgentDeliveryRepository::builder()
        .connection(tx)
        .build();
    let inserted = repo
        .insert_if_absent(space_agent_delivery::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(ids.tenant),
            agent_sign_in_id: Set(ids.sign_in),
            agent_id: Set(ids.agent),
            session_key: Set(tagged_key.to_owned()),
            space_id: Set(space_id),
            agent_admission: Set(admission),
            created_at: Set(now),
            updated_at: Set(now),
        })
        .await?;
    if inserted {
        return Ok((None, true, true));
    }
    let row = repo
        .lock_by_key(key)
        .await?
        .ok_or_else(|| anyhow::anyhow!("delivery row missing after insert conflict"))?;
    let changed = pair_columns(&row) != (space_id, admission);
    Ok((Some(row), false, changed))
}

async fn persist_delivery_mutation(
    tx: &DatabaseTransaction,
    (tenant_id, space_id, admission, now): (Uuid, Uuid, Uuid, DateTimeWithTimeZone),
    agent_member_id: Uuid,
    (inserted, changed, was_due): (bool, bool, bool),
    existing: Option<space_agent_delivery::Model>,
) -> Result<bool, DeliveryError> {
    if changed && let Some(row) = existing {
        SpaceAgentDeliveryRepository::builder()
            .connection(tx)
            .build()
            .update(delivery_active_update(row, (space_id, admission), now))
            .await?;
    }
    let cleared_due = if was_due {
        MemberRepository::builder()
            .connection(tx)
            .build()
            .clear_session_start_due(tenant_id, agent_member_id)
            .await?
    } else {
        false
    };
    Ok(inserted || changed || cleared_due)
}

fn session_binding(caller: &Caller, agent_id: &str) -> Result<SessionBinding, DeliveryError> {
    let sign_in = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(DeliveryError::NotFound)?;
    Ok(SessionBinding {
        connection: sign_in.to_owned(),
        session: caller
            .agent_session_key
            .clone()
            .unwrap_or_else(|| sign_in.to_owned()),
        agent: agent_id.to_owned(),
    })
}

async fn assemble_session_start_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (agent, sponsor, posts, locale): (&AgentIdentity, &space_person::Model, bool, Locale),
    part5: SpacePart5,
) -> Result<SessionStart, DeliveryError> {
    let spaces =
        read_agent_session_start_spaces_in(state, handle, caller, start_page(state)).await?;
    let admissions = read_agent_admissions_in(state, handle, caller, &agent.id).await?;
    let pending = admissions
        .into_iter()
        .filter(|row| row.state == "pending")
        .collect();
    let db_now = super::live_database_now(handle.transaction()).await?;
    // A sign-in that posts where others read learns nothing of what else its person runs.
    let others_in = (!posts)
        .then(|| require_stored_id(&part5.space.id))
        .transpose()?;
    let part2 =
        read_agent_session_start_tasks_in(state, handle, caller, (db_now, others_in)).await?;
    let waiting = read_agent_waiting_in(state, handle, caller, posts, db_now).await?;
    let binding = session_binding(caller, &agent.id)?;
    let opening = session_opening(
        (&agent.name, &sponsor.name, &part5.space.name),
        &waiting,
        part5.rules.len(),
        locale,
    );
    let text = join_parts([&opening, &part2.text, part5.text.expose()]);
    let space_text_len = part5.text.expose().len();
    Ok(SessionStart {
        agent: agent.clone(),
        language: locale.as_str().to_owned(),
        namespace: session_namespace(handle.transaction(), caller, locale).await?,
        sponsor: SessionSponsor {
            id: sponsor.id.to_string(),
            name: sponsor.name.clone(),
        },
        binding,
        spaces: spaces.items,
        pending,
        tasks: part2.tasks,
        more: part2.more,
        other_agent_tasks: part2.other_agent_tasks,
        waiting: waiting.clone(),
        space_id: part5.space_id.unwrap_or_else(|| part5.space.id.clone()),
        space_instruction: part5.space_instruction.unwrap_or_default(),
        space: part5.space,
        rules: part5.rules,
        personal_context: part5.personal_context,
        map: part5.map,
        news: None,
        text: Secret::from(text),
        space_text_len,
        arrival_floor_seq: waiting.arrival_floor_seq,
        sent_back_arrivals: part2.sent_back_arrivals,
    })
}
