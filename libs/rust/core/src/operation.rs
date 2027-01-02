use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::mem::{replace, take};
use std::num::NonZeroU32;
use std::pin::Pin;
use std::result::Result;
use std::slice::from_ref;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result as InterfaceResult};
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use jiff::tz::TimeZone;
use lorebay_http::{
    ApiTime, AttemptLimit, Decision, KeyedWrite, MemoryRateLimitStore, RateLimitReservation,
    RateLimitStore, ResponseDeadline, RouteCall, TransactionHit,
};
use lorebay_messages::{AccountLanguage, Catalogs, Locale, TimeStyle, Value};
use lorebay_renderer::PreviewKind;
pub use lorebay_storage::ErasureRecord;
use lorebay_storage::ErasureRegistry;
use lorebay_types::{Clock, HashKey, Released, Secret, Surface, SystemClock};

use sea_orm::sea_query::SelectStatement;
use sea_orm::{DatabaseTransaction, TransactionTrait};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};
use tokio::sync::{OnceCell, Semaphore};
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use crate::AGENT_WRITE_WINDOW;
use crate::FactName;
use crate::TenantSlug;
use crate::caller_policy::{space_of_target, target_space_row, visible_target_space};
use crate::domain::agent_departure_notice::read_departure_notice;
use crate::domain::agent_space_access::{check_agent_in_space, no_space_exempt};
use crate::domain::created_join_waiting;
use crate::domain::live_database_now;
use crate::domain::stored::{require_stored_id, stored_id};
use crate::domain::validate_agent_session_key;
use crate::domain::{
    ArchiveRule, NewArrival, archive_rule, arrival_active_model, emit_former_owner_returns,
    flush_outside_reroutes, live_archived_space, reads_archive_target,
};
use crate::entity::{agent_arrival, space_task};
use crate::rate_limit::{AGENT_WRITE_PREFIX, counts_toward_agent_write_limit};
use crate::repository::{AgentArrivalRepository, PersonRequestRepository, TaskRepository};
use crate::token_policy;
use crate::{RequestKinds, ServerWords};
use crate::{StorageOrigin, StorageTotals};

use crate::events::{default_event_kind, operation_name};
use crate::{
    AGENT_JOINED, AGENT_OK_GIVEN, AccountCall, AllowAll, Allowance, CallContext, CallOperation,
    CallTarget, CallerError, CallerPolicy, Entitlements, EventKind, EventLog, EventWake,
    HeldRequest, Limit, LimitSubject, MEMBER_CHANGED, MEMBER_JOINED, OperationWriteRecord, OrgRole,
    PersonAddVia, Preview, RecordRef, Refs, SpaceAccessError, SpaceError, SpaceRole, SpaceView,
    StoreAsk, TargetSpace, TaskKeyword, TenantError, TenantKind, VendorStrength, WriteAsk,
    WriteOutcome, WriteSubject, lock_tenant_for_person_change, lock_tenant_for_write,
    require_live_tenant,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestAudience {
    Direct,
    SharedChannel,
}

#[derive(Clone, Debug)]
pub struct RelaySignIn {
    pub posts: bool,
    /// An unattended run relays no decision, whatever its `posts`.
    pub unattended: bool,
    pub tool_name: String,
    pub tool_version: Option<String>,
    pub vendor: RelayVendor,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
pub struct RelayVendor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub name: String,
    pub strength: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextVendor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub name: String,
}

/// A sponsored agent that has not been disconnected.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SponsoredAgent {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
}

/// Trusted vendor mark, weakest live sign-in strength and person of an agent.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentVendorMark {
    pub vendor_name: String,
    /// The code stored with the agent; `None` for a tool that matches no vendor.
    pub vendor_code: Option<String>,
    pub strength: Option<VendorStrength>,
    /// The person the agent works for.
    pub sponsor_id: Uuid,
}

/// Tool, vendor, and sponsor facts attached to agent admission events.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentAdmissionFacts {
    pub tool_code: Option<String>,
    pub tool_kind: Option<String>,
    pub vendor_code: Option<String>,
    pub sponsor_id: Uuid,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PersonalContextWriter {
    Agent {
        id: String,
        name: String,
        sponsor_id: String,
        vendor: PersonalContextVendor,
    },
    Person {
        id: String,
        name: String,
    },
}

/// Trusted agent metadata resolved from live storage for Personal context attribution.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextAgentWriter {
    pub name: String,
    pub sponsor_id: String,
    pub vendor: PersonalContextVendor,
}

/// Journal barrier and purge registry required by Personal context mutations and departures.
pub trait PersonalContextJournal: Send + Sync {
    fn registry(&self) -> &ErasureRegistry;
    fn journal<'a>(&'a self, record: &'a ErasureRecord) -> BoxFuture<'a, InterfaceResult<()>>;
}

/// Why a caller's sign-in can't receive Personal context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IneligibleReason {
    /// An agent sign-in that others read or that runs unattended.
    AgentAudience,
    PersonalToken,
    /// Missing, ended or unmatched sign-in state.
    Unverified,
}

/// Who Personal context would reach through a caller's sign-in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PersonalContextAccess {
    Ineligible(IneligibleReason),
    /// The person's own browser session or CLI sign-in.
    Person,
    /// A tool sign-in that posts only to its person.
    PersonalTool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonSignInLookup {
    pub tenant_id: Uuid,
    pub sign_in: Uuid,
    pub person: Uuid,
    #[builder(default = None)]
    pub channel: Option<crate::ActorChannel>,
}

/// Acting caller supplied by the Host (`org_role` is `None` for Personal namespaces; `agent` carries an `AgentIdentity` stable across connections).
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Caller {
    #[builder(default = None)]
    pub token: Option<TokenIdentity>,
    #[builder(default = None)]
    pub sign_in_device: Option<String>,
    #[builder(default = None)]
    pub account_id: Option<String>,
    pub person_id: String,
    /// The browser session or CLI sign-in a person calls through; none for agents.
    #[builder(default = None)]
    pub person_sign_in_id: Option<String>,
    pub agent: Option<AgentIdentity>,
    pub agent_sign_in_id: Option<String>,
    #[builder(default = None)]
    pub vendor_code: Option<String>,
    #[builder(default = None)]
    pub agent_session_key: Option<String>,
    pub tenant_id: String,
    pub tenant_kind: TenantKind,
    pub org_role: Option<OrgRole>,
    #[builder(default = None)]
    pub channel: Option<crate::ActorChannel>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TokenIdentity {
    pub id: String,
    pub name: String,
    pub space: Option<Uuid>,
    pub can: TokenGrant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TokenGrant {
    Read,
    ReadWrite,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder, Serialize, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct AgentIdentity {
    pub id: String,
    pub name: String,
}

impl Caller {
    pub fn token_space(&self) -> Option<Uuid> {
        self.token.as_ref().and_then(|token| token.space)
    }

    pub fn person_id(&self) -> &str {
        &self.person_id
    }

    pub fn person(&self) -> Result<(), CallerError> {
        if self.agent.is_some() || self.agent_sign_in_id.is_some() {
            Err(CallerError::PersonRequired)
        } else {
            Ok(())
        }
    }

    pub fn agent(&self) -> Result<&str, CallerError> {
        self.agent
            .as_ref()
            .map(|agent| agent.id.as_str())
            .ok_or_else(|| {
                if self.is_agent() {
                    CallerError::AgentNotNamed
                } else {
                    CallerError::AgentRequired
                }
            })
    }
    pub fn agent_id(&self) -> Option<Uuid> {
        self.agent
            .as_ref()
            .and_then(|agent| Uuid::parse_str(&agent.id).ok())
    }

    pub fn is_agent(&self) -> bool {
        self.agent.is_some() || self.agent_sign_in_id.is_some()
    }

    /// Returns the caller's sign-in ID and session key, defaulting the session key to the sign-in ID.
    pub fn holding_session(&self) -> Option<(Uuid, &str)> {
        let sign_in_id = self.agent_sign_in_id.as_deref()?;
        let id = Uuid::parse_str(sign_in_id).ok()?;
        Some((id, self.agent_session_key.as_deref().unwrap_or(sign_in_id)))
    }
}

/// Active person IDs mapped to account IDs and their namespace roles.
pub type PersonIdentities = HashMap<Uuid, (Uuid, Option<OrgRole>)>;

/// Carries offer eligibility and the newly completed task's space through an MCP call.
#[derive(Clone, Default)]
pub struct TaskPluginOfferHint(Arc<TaskPluginOfferState>);

#[derive(Default)]
struct TaskPluginOfferState {
    pending: AtomicBool,
    space: OnceLock<String>,
}

impl TaskPluginOfferHint {
    pub fn mark_pending(&self) {
        self.0.pending.store(true, Ordering::Relaxed);
    }

    pub fn is_pending(&self) -> bool {
        self.0.pending.load(Ordering::Relaxed)
    }

    pub fn mark_completed(&self, space: String) {
        let _ = self.0.space.set(space);
    }

    pub fn completed_space(&self) -> Option<&str> {
        self.0.space.get().map(String::as_str)
    }
}

/// The completed task's space and the originating response's deadline.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskPluginOfferRequest<'a> {
    pub space: &'a str,
    #[builder(default = None)]
    pub deadline: Option<&'a ResponseDeadline>,
}

pub trait CallerResolver: Send + Sync {
    /// Claims a pending Codex offer after the caller's task write commits.
    fn take_task_plugin_offer<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<bool>> {
        Box::pin(async { Ok(false) })
    }

    /// The caller account's language preferences, or none when the host has no account language.
    fn account_language(&self, _account: Uuid) -> BoxFuture<'_, InterfaceResult<AccountLanguage>> {
        Box::pin(async { Ok(AccountLanguage::default()) })
    }

    /// People whose account deletion has been accepted are ineligible goal successors.
    fn pending_account_deletion_people_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
    ) -> BoxFuture<'a, InterfaceResult<Vec<Uuid>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Holds the display account live through the write. Hosts without account rows may use the default.
    fn lock_display_account_in_transaction<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _account: Uuid,
    ) -> BoxFuture<'a, InterfaceResult<Result<(), CallerError>>> {
        Box::pin(async { Ok(Ok(())) })
    }

    /// Advances the display revision in the display-state write transaction.
    fn raise_display_revision_in_transaction<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _account: Uuid,
    ) -> BoxFuture<'a, InterfaceResult<Option<i64>>> {
        Box::pin(async { Ok(None) })
    }

    /// Supplies directory roles; without an override roles are null and role filters match no one.
    fn tenant_roles_select(&self, _tenant_id: Uuid) -> Option<SelectStatement> {
        None
    }

    /// Reads active account links and org roles in the supplied transaction. Missing links are ineligible.
    fn person_identities_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _person_ids: &'a [Uuid],
    ) -> BoxFuture<'a, InterfaceResult<PersonIdentities>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    /// Counts live sponsored agents in the read transaction; without an override counts are zero.
    fn sponsored_agent_counts<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _sponsors: &'a [Uuid],
    ) -> BoxFuture<'a, InterfaceResult<HashMap<Uuid, u64>>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    fn connected_agent_in_space<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _tenant: &'a str,
        _person: &'a str,
        _space: &'a str,
    ) -> BoxFuture<'a, InterfaceResult<bool>> {
        Box::pin(async { Ok(false) })
    }

    /// Lists the sponsor's connected agents with a live, unexpired tool sign-in
    /// and no refusal or disconnection in this tenant, as `(agent_id, name)`.
    fn connected_agents_for_sponsor<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _sponsor_person_id: Uuid,
        _now: DateTime<Utc>,
    ) -> BoxFuture<'a, InterfaceResult<Vec<(Uuid, String)>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Reads whether this agent has a live connection in the tenant, without recording activity.
    fn agent_has_live_sign_in<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _agent_id: Uuid,
    ) -> BoxFuture<'a, InterfaceResult<bool>> {
        Box::pin(async { Ok(false) })
    }

    /// Lists the sponsor's non-disconnected agents in this tenant, A-Z by name key then ID.
    /// When `sponsor.0` is given, only agents bound to that account are returned.
    fn sponsored_agents<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _sponsor: (Option<Uuid>, Uuid),
    ) -> BoxFuture<'a, InterfaceResult<Vec<SponsoredAgent>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        extensions: &'a Extensions,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>>;
    /// Returns a verified live sign-in snapshot, or refuses relaying by default.
    fn relay_sign_in_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<Option<RelaySignIn>>> {
        Box::pin(async { Ok(None) })
    }

    /// The caller `agent` is under its live agent sign-in `sign_in`, checked as that sign-in's token is.
    /// Refuses by default; a Host's upload addresses work only once its resolver answers.
    fn signed_in_agent_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _sign_in: Uuid,
        _agent: Uuid,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    /// Reads the person caller under `lookup` without locking rows, for pre-settlement reconstruction.
    fn signed_in_person_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _lookup: PersonSignInLookup,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    /// Locks and verifies the person's account, tenant, and `account_person` link before Host Entitlements.
    fn lock_person_authority_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _lookup: PersonSignInLookup,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    /// Locks and verifies the person's matching browser session or CLI sign-in after Host Entitlements.
    fn lock_person_sign_in_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _account_id: Uuid,
        _lookup: PersonSignInLookup,
    ) -> BoxFuture<'a, InterfaceResult<Option<Option<String>>>> {
        Box::pin(async { Ok(None) })
    }

    /// Reads the current sign-in's audience in the operation's transaction.
    /// Defaults to direct answers. Hosts supporting shared-channel sign-ins must
    /// override this using trusted sign-in state to suppress request details.
    fn request_audience_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<RequestAudience>> {
        Box::pin(async { Ok(RequestAudience::Direct) })
    }
    /// Reads who Personal context would reach, from live sign-in state in the operation's transaction.
    /// Defaults to `Unverified`; an override must never use the request audience, a vendor mark or call arguments.
    fn personal_context_access_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<PersonalContextAccess>> {
        Box::pin(async {
            Ok(PersonalContextAccess::Ineligible(
                IneligibleReason::Unverified,
            ))
        })
    }
    /// Reads trusted writer attribution for a Personal context agent writer in the operation's transaction.
    fn agent_writer_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _agent_id: Uuid,
    ) -> BoxFuture<'a, InterfaceResult<Option<PersonalContextAgentWriter>>> {
        Box::pin(async { Ok(None) })
    }
    /// Reads trusted vendor marks and weakest live sign-in strengths for agents in one transaction.
    fn agent_vendor_marks_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _agent_ids: &'a [Uuid],
        _now: DateTime<Utc>,
    ) -> BoxFuture<'a, InterfaceResult<HashMap<Uuid, AgentVendorMark>>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    /// Reads tool, vendor, and sponsor facts for agent admission events in one transaction.
    fn agent_admission_facts_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _tenant_id: Uuid,
        _agent_ids: &'a [Uuid],
        _sign_in_id: Option<Uuid>,
    ) -> BoxFuture<'a, InterfaceResult<HashMap<Uuid, AgentAdmissionFacts>>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
    fn select_agent<'a>(
        &'a self,
        caller: &'a Caller,
        agent: Option<&'a str>,
        session: Option<&'a str>,
    ) -> BoxFuture<'a, InterfaceResult<Caller>> {
        Box::pin(async move {
            validate_agent_session_key(session)?;
            if agent.is_some_and(|id| caller.agent.as_ref().is_none_or(|agent| agent.id != id)) {
                return Err(CallerError::AgentNotFound.into());
            }
            let mut selected = caller.clone();
            selected.agent_session_key = session.map(str::to_owned);
            Ok(selected)
        })
    }
    /// Reads the caller's active account link and org role without locks inside a transaction.
    fn read_caller_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>> {
        Box::pin(async move { Ok(Some(caller.clone())) })
    }
    /// Refreshes and locks the caller inside an active write transaction before authorization checks.
    fn refresh_caller_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<Option<Caller>>> {
        Box::pin(async move { Ok(Some(caller.clone())) })
    }
    /// Verifies and locks the agent sign-in graph and selected agent on the delivery write transaction.
    fn verify_delivery_caller_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _session: Option<&'a str>,
        _selection: DeliveryAgentCheck<'a>,
    ) -> BoxFuture<'a, InterfaceResult<VerifiedDeliveryCaller>> {
        Box::pin(async { Err(CallerError::AgentNotFound.into()) })
    }
    /// Checks the session's selected agent on an open transaction without locking the sign-in graph.
    fn verify_delivery_agent_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _session: Option<&'a str>,
        _selection: DeliveryAgentCheck<'a>,
    ) -> BoxFuture<'a, InterfaceResult<AgentIdentity>> {
        Box::pin(async { Err(CallerError::AgentNotFound.into()) })
    }

    /// Checks a fresh-only action after authorization, before the effect or content read.
    fn require_fresh_sign_in_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _ask: FreshAsk<'a>,
    ) -> BoxFuture<'a, InterfaceResult<()>> {
        Box::pin(async { Err(CallerError::FreshSignInRequired { challenge: None }.into()) })
    }

    /// Reports whether the caller has a reusable proof in their live browser session.
    fn session_is_fresh_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, InterfaceResult<bool>> {
        Box::pin(async { Ok(false) })
    }
}

pub trait DatabaseTransactions: Send + Sync {
    fn begin_read(&self) -> BoxFuture<'_, InterfaceResult<DatabaseTransaction>>;

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, InterfaceResult<()>>;

    fn begin_write(&self) -> BoxFuture<'_, InterfaceResult<DatabaseTransaction>>;

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, InterfaceResult<()>>;

    fn abandon_write(&self, transaction: DatabaseTransaction)
    -> BoxFuture<'_, InterfaceResult<()>>;
}

pub const PERSONAL_SPACES_SURFACE: Surface = Surface("personal_spaces");
pub const INBOX_SURFACE: Surface = Surface("inbox");
pub const SHORT_LINKS_SURFACE: Surface = Surface("short_links");
pub const STEP_UP_SURFACE: Surface = Surface("step_up");
pub const COMMENTS_SURFACE: Surface = Surface("comments");
pub const KNOWLEDGE_SEARCH_SURFACE: Surface = Surface("knowledge_search");
pub const PINS_SURFACE: Surface = Surface("pins");
pub const SEARCH_BY_KEY_SURFACE: Surface = Surface("search_by_key");
pub const SEARCH_BY_NAME_SURFACE: Surface = Surface("search_by_name");
pub const HOME_SURFACE: Surface = Surface("home");
pub const LIVE_VIEW_SURFACE: Surface = Surface("live_view");
pub const OVERVIEW_SURFACE: Surface = Surface("overview");
pub const SUGGESTIONS_SURFACE: Surface = Surface("suggestions");
pub const FIGURES_SURFACE: Surface = Surface("figures");
pub const RETURNED_FAILED_SURFACE: Surface = Surface("returned_failed");
pub const PREVIEWS_SURFACE: Surface = Surface("previews");
pub const RICH_PREVIEWS_SURFACE: Surface = Surface("rich_previews");
pub const TRIM_SURFACE: Surface = Surface("trim");

pub const UPLOADS_SURFACE: Surface = Surface("uploads");
pub const ACHIEVEMENT_REQUESTS_SURFACE: Surface = Surface("achievement_requests");

/// The pages this server shows on which a person approves an Approval.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecisionPages {
    /// A request's own page, among its space's pages.
    #[builder(default = true)]
    pub space: bool,
    /// The Inbox, with the request open.
    #[builder(default = true)]
    pub inbox: bool,
    /// The step-up page for decisions that need fresh proof.
    #[builder(default = false)]
    pub step_up: bool,
}

impl Default for DecisionPages {
    fn default() -> Self {
        Self::builder().build()
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[non_exhaustive]
pub struct LibrarySettings {
    #[builder(default = Vec::new())]
    pub preview_kinds: Vec<PreviewKind>,
    /// Whether the Host's notifier offers Transactional email for relay copies.
    #[builder(default = false)]
    pub relay_copy_email: bool,
    /// The origin the renderer sidecar reads files from.
    #[builder(default = None)]
    pub render_source_url: Option<Url>,
    /// User manual address for the agent introduction; `None` omits the line.
    #[builder(default = None)]
    pub docs_url: Option<Url>,
    #[builder(default = crate::Settings::default())]
    pub core: crate::Settings,
    #[builder(default = Arc::new(Catalogs::new(&[&lorebay_problem::MESSAGES, &lorebay_http::MESSAGES, &crate::MESSAGES])))]
    pub catalogs: Arc<Catalogs>,
    #[builder(default = ServerWords::default())]
    pub server_words: ServerWords,
    #[builder(default = RequestKinds::default())]
    pub request_kinds: RequestKinds,
    #[builder(default = crate::ControlOperations::default())]
    pub control_operations: crate::ControlOperations,
    #[builder(default = crate::WidgetKinds::default())]
    pub widget_kinds: crate::WidgetKinds,
    #[builder(default = Released::builder().surfaces(HashSet::from([SHORT_LINKS_SURFACE])).build())]
    pub released: Released,
    /// Where an Approval can be approved; with neither page, an ask for one is refused.
    #[builder(default = DecisionPages::default())]
    pub decision_pages: DecisionPages,
    pub public_url: String,
    pub web_base: String,
    pub mcp_path: String,
    pub server_name: String,
    pub server_version: String,
    /// The git ref of the Lorebay repository that connect messages and steps install from.
    #[builder(default = "main".into())]
    pub source_ref: String,
    pub authorization_server: String,
}

impl LibrarySettings {
    /// The MCP address of the namespace `slug` and `id`, with one slash between parts.
    pub fn mcp_address(&self, slug: &str, id: &str) -> String {
        let base = self.public_url.trim_end_matches('/');
        match self.mcp_path.trim_matches('/') {
            "" => format!("{base}/{slug}/{id}"),
            path => format!("{base}/{path}/{slug}/{id}"),
        }
    }
}

/// The namespace slug and canonical ID an MCP address carries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpTarget {
    pub slug: String,
    pub id: String,
}

impl McpTarget {
    /// Parses a namespace slug and canonical ID from an MCP address.
    pub fn parse(slug: &str, id: &str) -> Option<Self> {
        let slug = TenantSlug::stored(slug.to_owned())
            .ok()?
            .as_str()
            .to_owned();
        let id = stored_id(id)?.to_string();
        Some(Self { slug, id })
    }
}

#[derive(Clone)]
pub struct LibraryState {
    settings: Arc<LibrarySettings>,
    caller: Arc<dyn CallerResolver>,
    caller_policy: Arc<dyn CallerPolicy>,
    database: Arc<dyn DatabaseTransactions>,
    entitlements: Arc<dyn Entitlements>,
    events: EventLog,
    pub(crate) live_bus: Option<Arc<dyn crate::LiveBus>>,
    personal_context_erasure: Option<Arc<dyn PersonalContextJournal>>,
    clock: Arc<dyn Clock>,
    person_time_zones: Option<Arc<dyn crate::PersonTimeZones>>,
    rate_limits: Arc<dyn RateLimitStore>,
    hash_key: HashKey,
    pub(crate) search_slots: Arc<Semaphore>,
    departures: Departures,
}

/// What a read does with an agent's waiting departure notice.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Departures {
    Deliver,
    Keep,
}

enum ReadFailure<E> {
    Caller(CallerError),
    Internal(anyhow::Error),
    Operation(E),
}

/// Owns a rate-limit debit until `finish_write` commits it; dropping it releases the debit.
pub struct AgentWriteReservation {
    store: Arc<dyn RateLimitStore>,
    reservation: Option<RateLimitReservation>,
    additional: Vec<RateLimitReservation>,
}

impl AgentWriteReservation {
    pub fn new(store: Arc<dyn RateLimitStore>, reservation: RateLimitReservation) -> Self {
        Self {
            store,
            reservation: Some(reservation),
            additional: Vec::new(),
        }
    }

    fn commit(mut self) {
        self.reservation = None;
        self.additional.clear();
    }
}

impl fmt::Debug for AgentWriteReservation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AgentWriteReservation")
            .field("reservation", &self.reservation)
            .finish_non_exhaustive()
    }
}

impl Drop for AgentWriteReservation {
    fn drop(&mut self) {
        let reservations: Vec<_> = self
            .reservation
            .take()
            .into_iter()
            .chain(self.additional.drain(..))
            .collect();
        if reservations.is_empty() {
            return;
        }
        let store = self.store.clone();
        let mut release = Box::pin(async move {
            for reservation in reservations {
                if let Err(cause) = store.release_reservation(reservation).await {
                    tracing::error!(%cause, "could not release write reservation");
                }
            }
        });
        // Memory stores release immediately; an asynchronous store must outlive the request.
        if release.as_mut().now_or_never().is_none() {
            tokio::spawn(release);
        }
    }
}

impl<E> From<anyhow::Error> for ReadFailure<E> {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error)
    }
}

impl LibraryState {
    pub fn new(settings: LibrarySettings, interfaces: LibraryInterfaces) -> InterfaceResult<Self> {
        settings.control_operations.check()?;
        let clock = interfaces.clock;
        let rate_limits = interfaces
            .rate_limits
            .unwrap_or_else(|| Arc::new(MemoryRateLimitStore::new(clock.clone())));
        let hash_key = match interfaces.hash_key {
            Some(key) => key,
            None => HashKey::random()?,
        };
        Ok(Self {
            clock,
            person_time_zones: interfaces.person_time_zones,
            rate_limits,
            hash_key,
            search_slots: Arc::new(Semaphore::new(settings.core.searches_at_once.get())),
            departures: Departures::Deliver,
            settings: Arc::new(settings),
            caller: interfaces.caller,
            caller_policy: interfaces.caller_policy,
            database: interfaces.database,
            entitlements: interfaces.entitlements,
            events: interfaces.events,
            live_bus: interfaces.live_bus,
            personal_context_erasure: interfaces.personal_context_erasure,
        })
    }

    pub(crate) async fn person_time_zones(
        &self,
        tx: &DatabaseTransaction,
        tenant: Uuid,
        people: &[Uuid],
    ) -> InterfaceResult<HashMap<Uuid, String>> {
        match &self.person_time_zones {
            Some(directory) => directory.time_zones(tx, tenant, people).await,
            None => Ok(HashMap::new()),
        }
    }
    pub(crate) async fn person_time_zone(
        &self,
        tx: &DatabaseTransaction,
        tenant: Uuid,
        person: Uuid,
    ) -> InterfaceResult<Option<String>> {
        Ok(self
            .person_time_zones(tx, tenant, &[person])
            .await?
            .remove(&person))
    }

    pub(crate) async fn zone_of(
        &self,
        tx: &DatabaseTransaction,
        tenant: Uuid,
        person: Uuid,
    ) -> InterfaceResult<TimeZone> {
        let name = self.person_time_zone(tx, tenant, person).await?;
        Ok(TimeZone::get(name.as_deref().unwrap_or("UTC")).unwrap_or(TimeZone::UTC))
    }

    pub(crate) async fn reader_zone(
        &self,
        tx: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<TimeZone> {
        let tenant = require_stored_id(&caller.tenant_id)?;
        let person = require_stored_id(caller.person_id())?;
        self.zone_of(tx, tenant, person).await
    }

    pub(crate) async fn reader_time(
        &self,
        tx: &DatabaseTransaction,
        caller: &Caller,
        at: DateTime<Utc>,
        style: TimeStyle,
    ) -> InterfaceResult<Value> {
        let (zone, style) = if caller.is_agent() {
            let style = match style {
                TimeStyle::DateClock => TimeStyle::DateOffset,
                _ => TimeStyle::Offset,
            };
            (Some(self.reader_zone(tx, caller).await?), style)
        } else {
            (None, style)
        };
        Ok(Value::Time { at, zone, style })
    }

    pub fn live_bus(&self) -> Option<&Arc<dyn crate::LiveBus>> {
        self.live_bus.as_ref()
    }

    pub(crate) fn personal_context_erasure(&self) -> Option<&dyn PersonalContextJournal> {
        self.personal_context_erasure.as_deref()
    }

    /// Journals a replayed write's erasure entry before its receipt; no-op without an entry.
    pub(crate) async fn journal_replayed_erasure(
        &self,
        entry_id: Option<Uuid>,
    ) -> InterfaceResult<()> {
        let Some(entry_id) = entry_id else {
            return Ok(());
        };
        let journal = self
            .personal_context_erasure()
            .context("personal context erasure journal is not configured")?;
        journal
            .journal(&ErasureRecord {
                entry_id,
                tombstone_ids: Vec::new(),
            })
            .await
    }

    /// The language for words addressed to the caller's person, using current account preferences.
    pub async fn person_locale(&self, caller: &Caller) -> InterfaceResult<Locale> {
        let account = caller.account_id.as_deref().and_then(stored_id);
        let language = match account {
            Some(account) => self.caller.account_language(account).await?,
            None => AccountLanguage::default(),
        };
        Ok(self.settings.catalogs.pick(&language))
    }

    pub(crate) async fn personal_context_access(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<PersonalContextAccess> {
        self.caller
            .personal_context_access_in_transaction(transaction, caller)
            .await
    }

    pub(crate) async fn agent_writer(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        agent_id: Uuid,
    ) -> InterfaceResult<Option<PersonalContextAgentWriter>> {
        self.caller
            .agent_writer_in_transaction(transaction, tenant_id, agent_id)
            .await
    }

    /// Each listed agent's tool mark. The caller has settled that the reader may see these agents.
    pub async fn agent_vendor_marks(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        agent_ids: &[Uuid],
        now: DateTime<Utc>,
    ) -> InterfaceResult<HashMap<Uuid, AgentVendorMark>> {
        self.caller
            .agent_vendor_marks_in_transaction(transaction, tenant_id, agent_ids, now)
            .await
    }

    /// Reads tool, vendor, and sponsor facts for agent admission events in one transaction.
    pub async fn agent_admission_facts(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        agent_ids: &[Uuid],
        sign_in_id: Option<Uuid>,
    ) -> InterfaceResult<HashMap<Uuid, AgentAdmissionFacts>> {
        self.caller
            .agent_admission_facts_in_transaction(transaction, tenant_id, agent_ids, sign_in_id)
            .await
    }

    pub(crate) async fn connected_agent_in_space(
        &self,
        tx: &DatabaseTransaction,
        tenant: &str,
        person: &str,
        space: &str,
    ) -> InterfaceResult<bool> {
        self.caller
            .connected_agent_in_space(tx, tenant, person, space)
            .await
    }

    pub(crate) async fn connected_agents_for_sponsor(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        sponsor_person_id: Uuid,
        now: DateTime<Utc>,
    ) -> InterfaceResult<Vec<(Uuid, String)>> {
        self.caller
            .connected_agents_for_sponsor(transaction, tenant_id, sponsor_person_id, now)
            .await
    }

    pub(crate) async fn agent_has_live_sign_in(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        agent_id: Uuid,
    ) -> InterfaceResult<bool> {
        self.caller
            .agent_has_live_sign_in(transaction, tenant_id, agent_id)
            .await
    }

    pub(crate) async fn sponsored_agents(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        sponsor: (Option<Uuid>, Uuid),
    ) -> InterfaceResult<Vec<SponsoredAgent>> {
        self.caller
            .sponsored_agents(transaction, tenant_id, sponsor)
            .await
    }

    pub(crate) fn now_millis(&self) -> InterfaceResult<i64> {
        Ok(lorebay_types::unix_millis(self.clock.now())?)
    }

    /// Current UTC time from the library's clock.
    pub fn clock_time(&self) -> DateTime<Utc> {
        self.read_time()
    }

    pub(crate) fn read_time(&self) -> DateTime<Utc> {
        self.clock.now().into()
    }

    pub(crate) async fn restore_window(&self) -> InterfaceResult<lorebay_storage::RestoreWindow> {
        let tx = self.database.begin_read().await?;
        let window = lorebay_storage::restore_window(&tx).await;
        let ended = self.database.end_read(tx).await;
        let window = window?;
        ended?;
        Ok(window)
    }

    pub(crate) fn display_accounts(&self) -> &dyn CallerResolver {
        self.caller.as_ref()
    }

    pub(crate) fn as_of_key(&self) -> [u8; 32] {
        self.hash_key.keyed_digest("catch_up_as_of", "v1")
    }

    pub(crate) fn task_outline_key(&self) -> [u8; 32] {
        self.hash_key.keyed_digest("task_outline", "v1")
    }

    pub(crate) fn task_outline_text_key(&self) -> [u8; 32] {
        self.hash_key.keyed_digest("task_outline_text", "v1")
    }

    pub(crate) fn upload_address_mac(&self, store: Uuid, sign_in: Uuid) -> [u8; 32] {
        self.hash_key
            .keyed_digest("upload_address", &format!("{store}:{sign_in}"))
    }

    pub(crate) fn request_state_mac(&self, binding: &str) -> [u8; 32] {
        self.hash_key.keyed_digest("request_state", binding)
    }

    pub(crate) async fn signed_in_agent(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        sign_in: Uuid,
        agent: Uuid,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller
            .signed_in_agent_in_transaction(transaction, tenant_id, sign_in, agent)
            .await
    }

    pub(crate) async fn signed_in_person(
        &self,
        transaction: &DatabaseTransaction,
        lookup: PersonSignInLookup,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller
            .signed_in_person_in_transaction(transaction, lookup)
            .await
    }

    pub(crate) async fn lock_person_authority(
        &self,
        transaction: &DatabaseTransaction,
        lookup: PersonSignInLookup,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller
            .lock_person_authority_in_transaction(transaction, lookup)
            .await
    }

    pub(crate) async fn lock_person_sign_in(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        lookup: PersonSignInLookup,
    ) -> InterfaceResult<Option<Option<String>>> {
        self.caller
            .lock_person_sign_in_in_transaction(transaction, account_id, lookup)
            .await
    }

    pub fn settings(&self) -> &LibrarySettings {
        &self.settings
    }

    /// Claims the offer on the writer already delivering arrivals after the job commits.
    pub(crate) async fn take_task_plugin_offer(
        &self,
        writer: &DatabaseTransaction,
        caller: &Caller,
        request: TaskPluginOfferRequest<'_>,
    ) -> InterfaceResult<Option<crate::PluginSuggestion>> {
        let settings = &self.settings().core;
        let remaining = match request.deadline {
            Some(deadline) => deadline.remaining().unwrap_or_default(),
            None => settings.quick_request_timeout,
        };
        let budget = (remaining / 2)
            .min(settings.write_time)
            .min(settings.quick_request_timeout);
        if budget.as_millis() == 0 {
            return Ok(None);
        }
        // Isolate a failed claim from the arrivals being delivered on this writer.
        let savepoint = writer.begin().await?;
        let claim = self.caller.take_task_plugin_offer(&savepoint, caller);
        let claimed = timeout(budget, claim).await;
        if matches!(claimed, Ok(Ok(true))) {
            savepoint.commit().await?;
            return Ok(Some(crate::plugin_suggestion(
                "codex",
                &self.settings().source_ref,
                request.space,
            )));
        }
        savepoint.rollback().await?;
        if let Ok(Err(error)) = claimed {
            tracing::warn!(%error, "Could not take task plugin offer");
        }
        Ok(None)
    }

    /// This state for a request the agent may not read: no read delivers its departure notice.
    pub fn keeping_departures(&self) -> Self {
        Self {
            departures: Departures::Keep,
            ..self.clone()
        }
    }

    /// Reads the Host's namespace permissions in an existing transaction, without opening another one.
    pub async fn permissions(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<Vec<String>> {
        self.caller_policy.permissions(transaction, caller).await
    }

    /// Whether Open spaces the caller isn't in are discovered by Open visibility alone.
    pub async fn sees_open_spaces(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<bool> {
        self.caller_policy
            .sees_open_spaces(transaction, caller)
            .await
    }

    pub async fn resolve_caller(
        &self,
        headers: &HeaderMap,
        extensions: &Extensions,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller.resolve(headers, extensions).await
    }

    pub async fn select_agent(
        &self,
        caller: &Caller,
        agent: Option<&str>,
        session: Option<&str>,
    ) -> InterfaceResult<Caller> {
        self.caller.select_agent(caller, agent, session).await
    }

    /// Re-reads the caller's active link and role without locks inside the supplied transaction.
    pub async fn read_caller(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller
            .read_caller_in_transaction(transaction, caller)
            .await
    }

    /// Checks the caller policy for a person addition in the supplied read snapshot.
    pub async fn check_person_add_policy(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
        origin: PersonAddVia,
    ) -> InterfaceResult<Result<(), CallerError>> {
        self.allow_call(
            transaction,
            &CallContext {
                caller,
                operation: CallOperation::Write(WriteOperation::AddPerson),
                target: CallTarget::None,
                space: None,
                person_add: Some(origin),
                new_agent: false,
                host_kind: None,
            },
        )
        .await
    }

    pub(crate) async fn relay_sign_in(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<Option<RelaySignIn>> {
        self.caller
            .relay_sign_in_in_transaction(transaction, caller)
            .await
    }

    pub(crate) async fn request_audience(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<RequestAudience> {
        self.caller
            .request_audience_in_transaction(transaction, caller)
            .await
    }

    /// Re-reads and locks the caller inside the supplied write transaction via the active resolver.
    pub async fn refresh_caller(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<Option<Caller>> {
        self.caller
            .refresh_caller_in_transaction(transaction, caller)
            .await
    }

    pub(crate) async fn verify_delivery_caller(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
        session: Option<&str>,
        selection: DeliveryAgentCheck<'_>,
    ) -> InterfaceResult<VerifiedDeliveryCaller> {
        self.caller
            .verify_delivery_caller_in_transaction(transaction, caller, session, selection)
            .await
    }

    pub(crate) async fn verify_delivery_agent(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
        session: Option<&str>,
        selection: DeliveryAgentCheck<'_>,
    ) -> InterfaceResult<AgentIdentity> {
        self.caller
            .verify_delivery_agent_in_transaction(transaction, caller, session, selection)
            .await
    }

    /// Runs one Core write operation in a transaction and forwards its write records to `EventLog`.
    pub async fn run_write<T, E: From<anyhow::Error>>(
        &self,
        write: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        // Transaction state and commit futures must not inflate every caller's stack across awaits.
        Box::pin(async move {
            let transaction = self.database.begin_write().await?;
            let once = async |context: &mut Write<'_>| -> Result<T, E> {
                let value = boxed(|| write(context)).await?;
                if context.operations != 1 {
                    return Err(
                        anyhow::anyhow!("A write must run exactly one library operation").into(),
                    );
                }
                Ok(value)
            };
            let result = boxed(|| self.run_write_in_transaction(&transaction, once)).await;
            let outcome = match result {
                Ok(outcome) => outcome,
                Err(error) => {
                    if let Err(cause) = self.database.abandon_write(transaction).await {
                        tracing::error!(%cause, "could not abandon write");
                    }
                    return Err(error);
                }
            };
            boxed(|| {
                self.finish_write_with_erasures(
                    transaction,
                    &outcome.records,
                    &outcome.erasure_records,
                    outcome.rate_limit_reservation,
                )
            })
            .await?;
            Ok(outcome.value)
        })
        .await
    }

    /// Reruns the whole write, up to three times, when Core marks its plan stale.
    pub async fn run_retrying_write<T, E: From<anyhow::Error>>(
        &self,
        write: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, E> + Clone,
    ) -> Result<T, E> {
        for _ in 0..self.settings().core.write_tries {
            let attempt = write.clone();
            let mut stale = false;
            let result = self
                .run_write(async |context| {
                    let result = attempt(context).await;
                    stale = result.is_err() && context.is_plan_stale();
                    result
                })
                .await;
            if !stale {
                return result;
            }
        }
        self.run_write(write).await
    }

    /// Appends the records' events and commits the host's original transaction; a failed append abandons the transaction.
    pub async fn finish_write(
        &self,
        transaction: DatabaseTransaction,
        records: &[OperationWriteRecord],
        reservation: Option<AgentWriteReservation>,
    ) -> InterfaceResult<()> {
        self.finish_write_with_erasures(transaction, records, &[], reservation)
            .await
    }

    /// Appends events, commits the transaction with its rate-limit reservation, and journals any Personal context erasures.
    pub async fn finish_write_with_erasures(
        &self,
        transaction: DatabaseTransaction,
        records: &[OperationWriteRecord],
        erasures: &[ErasureRecord],
        reservation: Option<AgentWriteReservation>,
    ) -> InterfaceResult<()> {
        if !erasures.is_empty() && self.personal_context_erasure.is_none() {
            self.abandon_on_error(transaction).await;
            return Err(anyhow::anyhow!(
                "personal context erasure journal is not configured"
            ));
        }
        let records = match enrich_admission_events(self, &transaction, records).await {
            Ok(records) => records,
            Err(error) => {
                self.abandon_on_error(transaction).await;
                return Err(error);
            }
        };
        if let Err(error) = self
            .events()
            .append_write_events(&transaction, &records)
            .await
        {
            self.abandon_on_error(transaction).await;
            return Err(error);
        }
        let journal = (!erasures.is_empty())
            .then(|| self.personal_context_erasure.clone())
            .flatten();
        match reservation {
            None => {
                let refs: Vec<_> = records
                    .iter()
                    .map(OperationWriteRecord::as_record)
                    .collect();
                self.database.commit_write(transaction, &refs).await?;
                journal_erasures(journal.as_deref(), erasures).await
            }
            Some(reservation) => {
                let database = self.database.clone();
                let records = records.into_owned();
                let erasures = erasures.to_vec();
                // Commit, release, and erasure journaling stay together if the request future is dropped.
                tokio::spawn(async move {
                    let refs: Vec<_> = records
                        .iter()
                        .map(OperationWriteRecord::as_record)
                        .collect();
                    let result = database.commit_write(transaction, &refs).await;
                    if result.is_ok() {
                        reservation.commit();
                    }
                    result?;
                    journal_erasures(journal.as_deref(), &erasures).await
                })
                .await?
            }
        }
    }

    async fn abandon_on_error(&self, transaction: DatabaseTransaction) {
        if let Err(cause) = self.database.abandon_write(transaction).await {
            tracing::error!(%cause, "could not abandon write");
        }
    }

    /// Runs an in-transaction consumer write, appends its events, and leaves commit to the caller.
    pub async fn run_consumer_write<T, E: From<anyhow::Error>>(
        &self,
        transaction: &DatabaseTransaction,
        write: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let outcome = self.run_write_in_transaction(transaction, write).await?;
        if outcome.rate_limit_reservation.is_some() || !outcome.erasure_records.is_empty() {
            return Err(anyhow::anyhow!(
                "A consumer write cannot reserve rate limits or record erasures"
            )
            .into());
        }
        let records = enrich_admission_events(self, transaction, &outcome.records).await?;
        self.events()
            .append_write_events(transaction, &records)
            .await?;
        Ok(outcome.value)
    }

    /// The product owns commit/rollback and must roll back on error.
    /// Call once per transaction; later operations target only tenants, spaces, or accounts handled here (or run via [`Self::run_consumer_write`]).
    pub async fn run_write_in_transaction<T, E: From<anyhow::Error>>(
        &self,
        transaction: &DatabaseTransaction,
        write: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, E>,
    ) -> Result<WriteOutcome<T>, E> {
        let mut context = Write::new(self, transaction);
        // Domain callbacks must not inflate every enclosing transaction future.
        let value = match Box::pin(write(&mut context)).await {
            Ok(value) => value,
            Err(error) => {
                context.abandon_rate_limit_savepoint().await;
                return Err(error);
            }
        };
        if !matches!(context.progress, WriteProgress::Completed) {
            context.abandon_rate_limit_savepoint().await;
            return Err(anyhow::anyhow!("A write must complete every library operation").into());
        }
        if let Err(error) = context.validate_opened_spaces() {
            context.abandon_rate_limit_savepoint().await;
            return Err(error.into());
        }
        if let Err(error) = boxed(|| flush_outside_reroutes(&mut context)).await {
            context.abandon_rate_limit_savepoint().await;
            return Err(error.into());
        }
        if let Err(error) = boxed(|| flush_pending_arrivals(&mut context)).await {
            context.abandon_rate_limit_savepoint().await;
            return Err(error.into());
        }
        if let Err(error) = boxed(|| flush_former_owner_returns(&mut context)).await {
            context.abandon_rate_limit_savepoint().await;
            return Err(error.into());
        }
        Ok(WriteOutcome {
            value,
            erasure_records: context.erasure_records,
            records: context.records,
            rate_limit_reservation: context.rate_limit_reservation,
        })
    }

    pub(crate) fn tenant_roles_select(&self, tenant_id: Uuid) -> Option<SelectStatement> {
        self.caller.tenant_roles_select(tenant_id)
    }

    pub(crate) async fn pending_account_deletion_people_in(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
    ) -> InterfaceResult<Vec<Uuid>> {
        self.caller
            .pending_account_deletion_people_in_transaction(transaction, tenant_id)
            .await
    }

    pub(crate) async fn person_identities_in(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        person_ids: &[Uuid],
    ) -> InterfaceResult<PersonIdentities> {
        self.caller
            .person_identities_in_transaction(transaction, tenant_id, person_ids)
            .await
    }

    pub(crate) async fn sponsored_agent_counts(
        &self,
        transaction: &DatabaseTransaction,
        tenant_id: Uuid,
        sponsors: &[Uuid],
    ) -> InterfaceResult<HashMap<Uuid, u64>> {
        self.caller
            .sponsored_agent_counts(transaction, tenant_id, sponsors)
            .await
    }

    /// Asks the caller policy inside the read's transaction before the read's first statement.
    /// `operation` is a read's catalog name, or the write a preparing read belongs to.
    pub(crate) async fn run_read<T, E: From<anyhow::Error> + From<CallerError>>(
        &self,
        caller: &Caller,
        operation: impl Into<CallOperation>,
        target: CallTarget<'_>,
        read: impl AsyncFnOnce(OperationHandle<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        boxed(|| {
            self.run_read_after(
                caller,
                (operation, target),
                async |_| Ok(()),
                async |handle, ()| read(handle).await,
            )
        })
        .await
    }

    /// Performs an operation's privacy check in the same read snapshot before asking policy.
    pub(crate) async fn run_read_after<T, P, E: From<anyhow::Error> + From<CallerError>>(
        &self,
        caller: &Caller,
        (operation, target): (impl Into<CallOperation>, CallTarget<'_>),
        prepare: impl AsyncFnOnce(OperationHandle<'_>) -> Result<P, E>,
        read: impl AsyncFnOnce(OperationHandle<'_>, P) -> Result<T, E>,
    ) -> Result<T, E> {
        let operation = operation.into();
        let result = self
            .run_server_read(async |handle| {
                let prepared = prepare(handle).await.map_err(ReadFailure::Operation)?;
                let space = match operation {
                    CallOperation::Write(_) => {
                        space_of_target(handle.transaction(), caller, target).await?
                    }
                    CallOperation::Read(_) => None,
                };
                let call = CallContext {
                    caller,
                    operation,
                    target,
                    space: space.as_ref(),
                    person_add: None,
                    new_agent: false,
                    host_kind: None,
                };
                let archive_read = operation == CallOperation::Read("get_request")
                    && caller.is_agent()
                    && reads_archive_target(handle, caller, target).await?;
                let allowed = if archive_read {
                    self.allow_caller_policy(handle.transaction(), &call)
                        .await?
                } else {
                    self.allow_call(handle.transaction(), &call).await?
                };
                allowed.map_err(ReadFailure::Caller)?;
                read(handle, prepared)
                    .await
                    .map(|value| (value, archive_read))
                    .map_err(ReadFailure::Operation)
            })
            .await;
        if self.departures == Departures::Deliver
            && caller.agent.is_some()
            && !no_space_exempt(operation)
            && matches!(
                &result,
                Ok((_, false))
                    | Err(ReadFailure::Operation(_))
                    | Err(ReadFailure::Caller(CallerError::AgentNoSpace(_)))
            )
            && let Some(notice) = read_departure_notice(self, caller).await?
        {
            return Err(notice.into_refusal().into());
        }
        match result {
            Ok((value, _)) => Ok(value),
            Err(ReadFailure::Operation(error)) => Err(error),
            Err(ReadFailure::Caller(error)) => Err(error.into()),
            Err(ReadFailure::Internal(error)) => Err(error.into()),
        }
    }

    /// A read with no caller, such as a signed address's check or a server layer's look at its own records.
    pub async fn run_server_read<T, E: From<anyhow::Error>>(
        &self,
        read: impl AsyncFnOnce(OperationHandle<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let transaction = self.database.begin_read().await?;
        // Domain read callbacks must not inflate enclosing transaction futures.
        let handle = OperationHandle::Read(&transaction, &self.settings.catalogs);
        let result = Box::pin(read(handle)).await;
        match self.database.end_read(transaction).await {
            Err(cause) if result.is_ok() => Err(cause.into()),
            Err(cause) => {
                tracing::error!(%cause, "could not end read");
                result
            }
            Ok(()) => result,
        }
    }

    pub(crate) async fn sponsor_can_create_spaces(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<bool> {
        if caller.tenant_kind == TenantKind::Personal
            && !self.settings.released.contains(PERSONAL_SPACES_SURFACE)
        {
            return Ok(false);
        }
        let sponsor = Caller {
            agent: None,
            agent_sign_in_id: None,
            ..caller.clone()
        };
        let call = CallContext {
            caller: &sponsor,
            operation: CallOperation::Write(WriteOperation::CreateSpace),
            target: CallTarget::None,
            space: None,
            person_add: None,
            new_agent: false,
            host_kind: None,
        };
        if allowed(
            self.caller_policy.allow(transaction, &call).await?,
            sponsor.token.as_ref(),
        )
        .is_err()
        {
            return Ok(false);
        }
        let ask = WriteAsk {
            operation: WriteOperation::CreateSpace,
            caller: Some(&sponsor),
            space_id: None,
            subject: crate::resolve_visibility(caller.tenant_kind, None)?
                .map(WriteSubject::SpaceVisibility),
        };
        Ok(self
            .entitlements
            .preview(&transaction.into(), &ask)
            .await?
            .refusal
            .is_none())
    }

    /// Asks the account caller policy before taking any row lock.
    pub async fn allow_account_call(
        &self,
        transaction: &DatabaseTransaction,
        call: &AccountCall,
    ) -> InterfaceResult<Result<(), CallerError>> {
        Ok(allowed(
            self.caller_policy.allow_account(transaction, call).await?,
            None,
        ))
    }

    /// Asks account-scoped Entitlements after locking the account, before other locks.
    pub async fn allow_account_write(
        &self,
        transaction: &DatabaseTransaction,
        account_id: Uuid,
        operation: WriteOperation,
    ) -> InterfaceResult<Result<(), CallerError>> {
        if !self
            .entitlements
            .capabilities()
            .operations
            .contains(&operation)
        {
            return Ok(Ok(()));
        }
        let ask = WriteAsk {
            operation,
            caller: None,
            space_id: None,
            subject: Some(WriteSubject::Account(account_id)),
        };
        Ok(allowed(
            self.entitlements.allow(transaction, &ask).await?,
            None,
        ))
    }

    pub(crate) async fn allow_call(
        &self,
        transaction: &DatabaseTransaction,
        call: &CallContext<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        if let Err(error) = self.allow_caller_policy(transaction, call).await? {
            return Ok(Err(error));
        }
        check_agent_in_space(self, transaction, call).await
    }

    /// Checks the caller policy for a write preview inside the caller's read snapshot.
    pub async fn allow_write_caller_policy(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
        operation: WriteOperation,
    ) -> InterfaceResult<Result<(), CallerError>> {
        self.allow_call(
            transaction,
            &CallContext {
                caller,
                operation: CallOperation::Write(operation),
                target: CallTarget::None,
                space: None,
                person_add: (operation == WriteOperation::AddPerson)
                    .then_some(PersonAddVia::Caller),
                new_agent: false,
                host_kind: None,
            },
        )
        .await
    }

    /// Reads the server's preview in the supplied snapshot, including for operations it always allows.
    /// A restore preview requires a live archived space in the caller's tenant.
    pub async fn preview_entitlements(
        &self,
        transaction: &DatabaseTransaction,
        ask: &WriteAsk<'_>,
    ) -> InterfaceResult<Preview> {
        if ask.operation == WriteOperation::RestoreSpace {
            let Some(caller) = ask.caller else {
                return Ok(Preview::default());
            };
            if !live_archived_space(transaction, &caller.tenant_id, ask.space_id).await? {
                return Ok(Preview::default());
            }
        }
        self.entitlements.preview(&transaction.into(), ask).await
    }

    /// The limits binding `subject`, or `None` on a server that shows none.
    pub(crate) async fn shown_limits(
        &self,
        transaction: &DatabaseTransaction,
        subject: LimitSubject<'_>,
    ) -> InterfaceResult<Option<Vec<Limit>>> {
        if !self.entitlements.capabilities().limits_shown {
            return Ok(None);
        }
        Ok(Some(
            self.entitlements
                .limits(&transaction.into(), subject)
                .await?,
        ))
    }

    /// Asks the token and caller policies whether `caller` may create a personal token, preserving a Host hold.
    pub async fn token_creation_allowance(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<Allowance> {
        let call = CallContext::builder()
            .caller(caller)
            .operation(CallOperation::Write(WriteOperation::CreateToken))
            .target(CallTarget::None)
            .build();
        if let Some(refusal) = token_policy::single(transaction, &call).await? {
            return Ok(Allowance::Refused(refusal));
        }
        self.caller_policy.allow(transaction, &call).await
    }

    /// Repeats Host policy within a read that already checked this caller's agent-space access.
    pub(crate) async fn allow_caller_policy(
        &self,
        transaction: &DatabaseTransaction,
        call: &CallContext<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        if let Some(refusal) = token_policy::single(transaction, call).await? {
            return Ok(Err(CallerError::Refused(refusal)));
        }
        Ok(allowed(
            self.caller_policy.allow(transaction, call).await?,
            call.caller.token.as_ref(),
        ))
    }

    pub(crate) async fn allow_caller_policy_batch(
        &self,
        transaction: &DatabaseTransaction,
        calls: &[CallContext<'_>],
    ) -> InterfaceResult<Vec<Allowance>> {
        let answers = token_policy::batch(self.caller_policy.as_ref(), transaction, calls).await?;
        anyhow::ensure!(
            answers.len() == calls.len(),
            "Unexpected caller policy batch size"
        );
        Ok(answers)
    }

    /// The event log, for a server layer's own events in a write it commits through `finish_write`.
    pub fn events(&self) -> &EventLog {
        &self.events
    }

    pub fn caller_policy(&self) -> &dyn CallerPolicy {
        self.caller_policy.as_ref()
    }
}

impl fmt::Debug for LibraryState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LibraryState")
            .finish_non_exhaustive()
    }
}

#[derive(TypedBuilder)]
#[non_exhaustive]
pub struct LibraryInterfaces {
    #[builder(default = Arc::new(SystemClock))]
    pub clock: Arc<dyn Clock>,
    #[builder(default = None, setter(strip_option))]
    pub person_time_zones: Option<Arc<dyn crate::PersonTimeZones>>,
    #[builder(default = None, setter(strip_option))]
    pub rate_limits: Option<Arc<dyn RateLimitStore>>,
    #[builder(default = None, setter(strip_option))]
    pub hash_key: Option<HashKey>,
    pub caller: Arc<dyn CallerResolver>,
    #[builder(default = Arc::new(AllowAll))]
    pub caller_policy: Arc<dyn CallerPolicy>,
    pub database: Arc<dyn DatabaseTransactions>,
    #[builder(default = Arc::new(AllowAll))]
    pub entitlements: Arc<dyn Entitlements>,
    #[builder(default = EventLog::new(Vec::new(), EventWake::default()))]
    pub events: EventLog,
    #[builder(default = None, setter(strip_option))]
    pub live_bus: Option<Arc<dyn crate::LiveBus>>,
    #[builder(default = None, setter(strip_option))]
    pub personal_context_erasure: Option<Arc<dyn PersonalContextJournal>>,
}

#[derive(Clone, Copy)]
pub(crate) enum OperationAccess<'a> {
    Read(OperationHandle<'a>),
    TaskRead(&'a LibraryState, OperationHandle<'a>),
    Write(&'a Write<'a>),
}

impl<'a> OperationAccess<'a> {
    pub(crate) fn handle(self) -> OperationHandle<'a> {
        match self {
            Self::Read(handle) | Self::TaskRead(_, handle) => handle,
            Self::Write(write) => write.handle(),
        }
    }

    pub(crate) fn state(self) -> Option<&'a LibraryState> {
        match self {
            Self::Read(_) => None,
            Self::TaskRead(state, _) => Some(state),
            Self::Write(write) => Some(write.state()),
        }
    }

    pub(crate) fn is_later_write(self) -> bool {
        matches!(self, Self::Write(write) if write.operations > 1)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum OperationHandle<'a> {
    Read(&'a DatabaseTransaction, &'a Catalogs),
    Write(&'a DatabaseTransaction, &'a Catalogs),
}

impl<'a> OperationHandle<'a> {
    pub(crate) async fn check_live_tenant(self, tenant: &str) -> Result<(), TenantError> {
        match self {
            Self::Read(transaction, _) => require_live_tenant(transaction, tenant).await,
            Self::Write(transaction, _) => lock_tenant_for_write(transaction, tenant).await,
        }
    }

    pub fn transaction(self) -> &'a DatabaseTransaction {
        match self {
            Self::Read(transaction, _) | Self::Write(transaction, _) => transaction,
        }
    }

    /// The server's catalogs, which word what a person or agent is told.
    pub fn catalogs(self) -> &'a Catalogs {
        match self {
            Self::Read(_, catalogs) | Self::Write(_, catalogs) => catalogs,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Membership {
    pub space_id: String,
    /// When the person joined the space, in milliseconds since the epoch.
    pub joined_at: i64,
    pub role: SpaceRole,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MembershipPosition<'a> {
    pub space_name: &'a str,
    pub space_id: &'a str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MembershipPage<'a> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub person_id: &'a str,
    pub tenant_id: &'a str,
    /// Memberships after this one, ordered by `fold_letters` of the space name (byte order), then
    /// by space ID.
    pub after: Option<MembershipPosition<'a>>,
    pub limit: u64,
    #[builder(default = None)]
    pub q: Option<&'a TaskKeyword>,
    #[builder(default = SpaceView::Active)]
    pub view: SpaceView,
    #[builder(default = None)]
    pub visibility: Option<crate::SpaceVisibility>,
}

/// A created token secret and record yielded once on approval, never persisted on the request.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct YieldedSecret {
    pub secret: Secret<String>,
    pub token: serde_json::Value,
}

pub struct Write<'a> {
    pub(crate) keyed_write: Option<KeyedWrite>,
    rate_limit_reservation: Option<AgentWriteReservation>,
    rate_limit_savepoint: Option<DatabaseTransaction>,
    deferred_agent_write_limit: Option<AgentWriteLimit>,
    write_limit_charged: bool,
    state: &'a LibraryState,
    transaction: &'a DatabaseTransaction,
    operations: usize,
    created_spaces: HashSet<String>,
    opened_spaces: Mutex<BTreeSet<Uuid>>,
    created_tenants: HashSet<String>,
    progress: WriteProgress,
    mutated: bool,
    erasure_records: Vec<ErasureRecord>,
    records: Vec<OperationWriteRecord>,
    caller: Option<Caller>,
    caller_policy_asked: Option<AskedCall>,
    /// The person the caller policy approved to accept a setup link in this write.
    // Boxed: every write future carries `Write`, and a second whole `Caller` overflows its stack.
    setup_link_joiner: Option<Box<Caller>>,
    former_owner_returns: Option<(String, Uuid, Vec<Uuid>)>,
    outside_reroutes: Vec<(String, Uuid, &'static str)>,
    person_removal_allowed: Option<(Caller, String)>,
    tenant_deletion_allowed: Option<(Caller, String)>,
    task_operation: Option<WriteOperation>,
    current_operation: Option<WriteOperation>,
    planned_space: Option<Option<Uuid>>,
    stale_plan: AtomicBool,
    /// The space a held request may pass in, with what it carries.
    held_request: Option<(Uuid, HeldRequest)>,
    task_time: OnceLock<i64>,
    time_lower_bound: AtomicI64,
    pick_clock: OnceCell<(DateTime<Utc>, i64)>,
    first_authorized_caller: Option<Caller>,
    unchanged_person: Option<(String, String)>,
    purpose: WritePurpose,
    pub(crate) join_new_agent: bool,
    /// The tenant of the approval whose effect may give a setup link.
    pub(crate) setup_link_tenant: Option<String>,
    /// The archived space a Host's removal may open while it runs.
    pub(crate) archived_removal: Option<Uuid>,
    pending_arrival_moves: BTreeMap<(Uuid, Uuid, Uuid), (Uuid, String)>,
    pending_arrivals: Vec<(Uuid, NewArrival)>,
    yielded_secret: Option<YieldedSecret>,
}

pub(crate) enum ArrivalRoute {
    Agent,
    Person,
    Session(Uuid, String),
    Task,
}

pub(crate) fn route_arrival(task: Option<&space_task::Model>, item: &NewArrival) -> ArrivalRoute {
    if item.kind == "request" {
        return ArrivalRoute::Person;
    }
    if let Some((sign_in, session)) = &item.captured_target {
        return ArrivalRoute::Session(*sign_in, session.clone());
    }
    // The planner plans the blocked task without holding it, so its next response must carry the notice.
    if matches!(
        item.kind,
        "upstream_canceled" | "blocker_removed" | "link_reported"
    ) {
        return ArrivalRoute::Agent;
    }
    let Some(task) = task else {
        return ArrivalRoute::Agent;
    };
    if task.holder == item.agent_id
        && let Some((sign_in, session)) = task
            .holding_sign_in_id
            .zip(task.holding_session_key.clone())
    {
        return ArrivalRoute::Session(sign_in, session);
    }
    // A take-back concerns the delivered result, even when the next attempt is unheld.
    if item.kind == "not_me" && item.request_id.is_none() {
        return ArrivalRoute::Agent;
    }
    if task.holder.is_none() && matches!(task.state.as_str(), "planned" | "working" | "waiting") {
        return ArrivalRoute::Task;
    }
    ArrivalRoute::Agent
}

async fn flush_former_owner_returns(write: &mut Write<'_>) -> InterfaceResult<()> {
    let Some((tenant, person_id, spaces)) = write.take_former_owner_returns() else {
        return Ok(());
    };
    emit_former_owner_returns(write, &tenant, person_id, &spaces).await?;
    Ok(())
}

async fn flush_pending_arrivals(write: &mut Write<'_>) -> InterfaceResult<()> {
    if write.pending_arrivals.is_empty() && write.pending_arrival_moves.is_empty() {
        return Ok(());
    }
    let task_ids: BTreeSet<_> = write
        .pending_arrivals
        .iter()
        .filter_map(|(_, item)| item.task_id)
        .chain(write.pending_arrival_moves.keys().map(|(_, _, task)| *task))
        .collect();
    let tasks = TaskRepository::builder()
        .connection(write.transaction)
        .build()
        .share_ids(&task_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let request_ids: BTreeSet<_> = write
        .pending_arrivals
        .iter()
        .filter_map(|(_, item)| item.request_id)
        .collect();
    PersonRequestRepository::builder()
        .connection(write.transaction)
        .build()
        .share_ids(&request_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let scopes: Vec<_> = write
        .pending_arrival_moves
        .iter()
        .map(|(&(tenant, agent, task), (sign_in, session))| {
            (tenant, agent, task, *sign_in, session.clone())
        })
        .collect();
    let repo = AgentArrivalRepository::builder()
        .connection(write.transaction)
        .build();
    let moved = repo.lock_movable(&scopes).await?;
    let mut by_tenant: BTreeMap<Uuid, (Vec<agent_arrival::Model>, Vec<NewArrival>)> =
        BTreeMap::new();
    for mut row in moved {
        let target = row
            .agent_id
            .zip(moved_arrival_task(&row))
            .and_then(|(agent, task)| {
                write
                    .pending_arrival_moves
                    .get(&(row.tenant_id, agent, task))
            })
            .ok_or_else(|| sea_orm::DbErr::Custom("Arrival move target is missing".into()))?;
        row.target_sign_in_id = Some(target.0);
        row.target_session_key = Some(target.1.clone());
        by_tenant.entry(row.tenant_id).or_default().0.push(row);
    }
    for (tenant, item) in take(&mut write.pending_arrivals) {
        by_tenant.entry(tenant).or_default().1.push(item);
    }
    for (tenant, (moved, new)) in by_tenant {
        flush_tenant_arrivals(&repo, tenant, moved, new, &tasks).await?;
    }
    Ok(())
}

fn moved_arrival_task(row: &agent_arrival::Model) -> Option<Uuid> {
    if row.kind == "upstream_canceled" {
        row.source_id
    } else {
        row.task_id
    }
}

async fn flush_tenant_arrivals(
    repo: &AgentArrivalRepository<'_, DatabaseTransaction>,
    tenant: Uuid,
    moved: Vec<agent_arrival::Model>,
    new: Vec<NewArrival>,
    tasks: &[space_task::Model],
) -> InterfaceResult<()> {
    let count = i64::try_from(moved.len() + new.len())
        .map_err(|_| sea_orm::DbErr::Custom("Too many arrivals".into()))?;
    let mut seq = repo.allocate_seq(tenant, count).await?;
    for row in moved {
        let target = row
            .target_sign_in_id
            .zip(row.target_session_key.as_deref())
            .ok_or_else(|| sea_orm::DbErr::Custom("Arrival move target is missing".into()))?;
        repo.move_rows(&row, seq, target).await?;
        seq += 1;
    }
    let rows = new
        .into_iter()
        .map(|item| {
            let task = tasks.iter().find(|task| Some(task.id) == item.task_id);
            let route = route_arrival(task, &item);
            let row = arrival_active_model(tenant, seq, item, route);
            seq += 1;
            row
        })
        .collect();
    repo.insert_many(rows).await?;
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum JoinPass {
    First,
    Repeat,
}

impl<'a> Write<'a> {
    /// Lets a read run the previews a write runs; nothing is recorded or committed.
    pub(crate) fn preview(state: &'a LibraryState, transaction: &'a DatabaseTransaction) -> Self {
        let mut write = Self::new(state, transaction);
        write.purpose = WritePurpose::Preview;
        write
    }

    /// A preview runs in a read-only transaction, where Postgres refuses a row lock.
    pub(crate) fn is_preview(&self) -> bool {
        matches!(self.purpose, WritePurpose::Preview)
    }

    fn new(state: &'a LibraryState, transaction: &'a DatabaseTransaction) -> Self {
        Self {
            state,
            transaction,
            keyed_write: None,
            operations: 0,
            created_spaces: HashSet::new(),
            opened_spaces: Mutex::new(BTreeSet::new()),
            created_tenants: HashSet::new(),
            progress: WriteProgress::Empty,
            caller: None,
            caller_policy_asked: None,
            setup_link_joiner: None,
            former_owner_returns: None,
            outside_reroutes: Vec::new(),
            person_removal_allowed: None,
            tenant_deletion_allowed: None,
            task_operation: None,
            current_operation: None,
            planned_space: None,
            stale_plan: AtomicBool::new(false),
            held_request: None,
            task_time: OnceLock::new(),
            time_lower_bound: AtomicI64::new(i64::MIN),
            pick_clock: OnceCell::new(),
            first_authorized_caller: None,
            records: Vec::new(),
            mutated: false,
            erasure_records: Vec::new(),
            rate_limit_reservation: None,
            rate_limit_savepoint: None,
            deferred_agent_write_limit: None,
            unchanged_person: None,
            purpose: WritePurpose::Commit,
            write_limit_charged: false,
            join_new_agent: false,
            setup_link_tenant: None,
            archived_removal: None,
            pending_arrival_moves: BTreeMap::new(),
            pending_arrivals: Vec::new(),
            yielded_secret: None,
        }
    }

    pub fn clock_time(&self) -> DateTime<Utc> {
        self.state.read_time()
    }

    pub(crate) fn clock_millis(&self) -> InterfaceResult<i64> {
        self.state.now_millis()
    }
    pub(crate) fn now_millis(&self) -> InterfaceResult<i64> {
        let now = self.state.now_millis()?;
        Ok(*self
            .task_time
            .get_or_init(|| now.max(self.time_lower_bound.load(Ordering::Relaxed))))
    }
    pub(crate) fn hold_time_after(&self, end: i64) {
        self.time_lower_bound
            .fetch_max(end.saturating_add(1), Ordering::Relaxed);
    }

    pub(crate) fn time_is_fixed(&self) -> bool {
        self.task_time.get().is_some()
    }

    pub(crate) async fn pick_clock(&self) -> InterfaceResult<(DateTime<Utc>, i64)> {
        self.pick_clock
            .get_or_try_init(async || {
                let db_now = live_database_now(self.transaction).await?;
                Ok((db_now, self.clock_millis()?))
            })
            .await
            .copied()
    }
    pub(crate) async fn pick_now(&self) -> InterfaceResult<DateTime<Utc>> {
        Ok(self.pick_clock().await?.0)
    }
    pub(crate) fn task_settings(&self) -> &crate::TaskSettings {
        &self.state.settings.core.tasks
    }
    pub(crate) fn request_settings(&self) -> &crate::RequestSettings {
        &self.state.settings.core.requests
    }
    pub(crate) fn task_operation(&self) -> InterfaceResult<WriteOperation> {
        self.task_operation
            .or_else(|| self.records.last().map(|record| record.operation))
            .context("Missing task operation")
    }
    pub(crate) fn begin_task_time(&mut self, operation: WriteOperation) -> InterfaceResult<()> {
        self.begin_server_operation_as(operation)?;
        self.task_operation = Some(operation);
        Ok(())
    }

    pub fn transaction(&self) -> &DatabaseTransaction {
        self.transaction
    }

    /// Asks the caller policy alone, with no call target, before a server-layer write takes its own locks; the next `begin_operation` for the same caller and operation, with no target, then asks only Entitlements.
    pub async fn ask_caller_policy(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let origin = (operation == WriteOperation::AddPerson).then_some(PersonAddVia::Caller);
        self.ask_policy(caller, operation, origin).await
    }

    /// Checks the join's origin before the server layer takes account or offer locks.
    pub async fn ask_person_add_policy(
        &mut self,
        caller: &Caller,
        origin: PersonAddVia,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let asked = self
            .ask_policy(caller, WriteOperation::AddPerson, Some(origin))
            .await?;
        self.setup_link_joiner = (asked.is_ok()
            && matches!(origin, PersonAddVia::SetupLink { .. }))
        .then(|| Box::new(caller.clone()));
        Ok(asked)
    }

    async fn ask_policy(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        person_add: Option<PersonAddVia>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        anyhow::ensure!(
            self.operations == 0 && self.caller_policy_asked.is_none(),
            "The caller policy must run once before any operation of the write begins"
        );
        let call = CallContext {
            caller,
            operation: CallOperation::Write(operation),
            target: CallTarget::None,
            space: None,
            person_add,
            new_agent: false,
            host_kind: None,
        };
        if let Err(refused) = self.state.allow_call(self.transaction, &call).await? {
            return Ok(Err(refused));
        }
        self.caller_policy_asked = Some(AskedCall {
            caller: caller.clone(),
            operation,
            person_add,
        });
        Ok(Ok(()))
    }

    /// Asks caller policy before the operation's locks, reusing an early approval for this call or the first operation's approval for the same caller in a tenant this entry created.
    /// Entitlements still rules on each applicable operation using the target's space ID.
    pub async fn begin_operation(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        self.begin_operation_on(caller, operation, target, None)
            .await
    }

    /// Authorizes token creation while preserving a Host's approval request.
    pub async fn begin_token_creation(&mut self, caller: &Caller) -> InterfaceResult<Allowance> {
        anyhow::ensure!(
            self.operations == 0 && self.caller_policy_asked.is_none(),
            "Token creation must begin before other operations"
        );
        let allowance = self
            .state
            .token_creation_allowance(self.transaction, caller)
            .await?;
        if matches!(allowance, Allowance::Allowed | Allowance::Hold(_)) {
            self.caller_policy_asked = Some(AskedCall {
                caller: caller.clone(),
                operation: WriteOperation::CreateToken,
                person_add: None,
            });
            if let Err(error) = self
                .begin_operation(caller, WriteOperation::CreateToken, CallTarget::None)
                .await?
            {
                return match error {
                    CallerError::Refused(refusal) => Ok(Allowance::Refused(refusal)),
                    error => Err(error.into()),
                };
            }
        }
        Ok(allowance)
    }

    /// Authorizes a display write against the space held by the mark's transaction.
    pub(crate) async fn begin_mark_seen(
        &mut self,
        caller: &Caller,
        space: &TargetSpace,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let operation = WriteOperation::MarkSeen;
        self.begin(Some(caller))?;
        self.current_operation = Some(operation);
        let call = CallContext::builder()
            .caller(caller)
            .operation(CallOperation::Write(operation))
            .target(CallTarget::Space(&space.id))
            .space(Some(space))
            .build();
        if let Err(refused) = self.state.allow_call(self.transaction, &call).await? {
            return Ok(Err(refused));
        }
        if let Err(refused) = self
            .allow_write(caller, operation, Some(&space.id), None)
            .await?
        {
            return Ok(Err(refused));
        }
        Ok(Ok(()))
    }

    /// As `begin_operation`, and gives Entitlements what the operation acts on.
    pub(crate) async fn begin_operation_on(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
        subject: Option<WriteSubject<'_>>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        boxed(|| {
            self.begin_operation_with_space(caller, (operation, false), (target, None), subject)
        })
        .await
    }

    /// Begins a target-aware write after caller policy and space planning while deferring `allow_write`
    /// so locked authority and role refresh can run before Host Entitlements.
    pub(crate) async fn begin_operation_deferring_allowance(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
    ) -> InterfaceResult<Result<Option<String>, CallerError>> {
        match boxed(|| {
            self.begin_operation_with_space(caller, (operation, true), (target, None), None)
        })
        .await?
        {
            Ok(()) => Ok(Ok(self.planned_space.flatten().map(|id| id.to_string()))),
            Err(refused) => Ok(Err(refused)),
        }
    }

    pub(crate) async fn begin_add_member(
        &mut self,
        caller: &Caller,
        reference: &str,
        checked: &TargetSpace,
    ) -> InterfaceResult<Result<(), CallerError>> {
        self.begin_operation_with_space(
            caller,
            (WriteOperation::AddMember, false),
            (CallTarget::Space(reference), Some(checked)),
            None,
        )
        .await
    }

    async fn begin_operation_with_space(
        &mut self,
        caller: &Caller,
        (operation, defer_explicit): (WriteOperation, bool),
        (target, checked): (CallTarget<'_>, Option<&TargetSpace>),
        subject: Option<WriteSubject<'_>>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let person_add = person_add_origin(operation, subject);
        let asked = self.caller_policy_asked.take();
        let preapproved = self.take_write_approval(caller, operation, target, subject);
        self.begin(Some(caller))?;
        self.task_operation = Some(operation);
        self.current_operation = Some(operation);
        self.task_time = OnceLock::new();
        let planned = if let Some(checked) = checked {
            self.planned_space = Some(Some(require_stored_id(&checked.id)?));
            None
        } else {
            self.plan_space(caller, target).await?
        };
        let space = checked.or(planned.as_ref());
        let matches_asked = target == CallTarget::None
            && asked.is_some_and(|asked| {
                asked.caller == *caller
                    && asked.operation == operation
                    && asked.person_add == person_add
            });
        let first = self.first_authorized_caller.as_ref() == Some(caller)
            && self.created_tenants.contains(&caller.tenant_id);
        let call = CallContext {
            caller,
            operation: CallOperation::Write(operation),
            target,
            space,
            person_add,
            new_agent: false,
            host_kind: None,
        };
        if !(matches_asked || first)
            && let Err(refused) = self.state.allow_call(self.transaction, &call).await?
        {
            return Ok(Err(refused));
        }
        let defer_allowance = defer_explicit || preapproved || defers_allowance(operation, subject);
        let space_id = space.map(|space| space.id.as_str());
        if !defer_allowance
            && let Err(refused) = self
                .allow_write(caller, operation, space_id, subject)
                .await?
        {
            return Ok(Err(refused));
        }
        if let Err(refused) = self.charge_operation(caller, operation).await? {
            return Ok(Err(refused));
        }
        if self.operations == 1 {
            self.first_authorized_caller = Some(caller.clone());
        }
        Ok(Ok(()))
    }

    /// Names the agent a create began for, once it exists, so what the write records is its.
    pub(crate) fn act_as(&mut self, caller: &Caller) {
        self.caller = Some(caller.clone());
    }

    /// Starts a space-creation write for an agent, or for a person whose agent is still to be named.
    pub(crate) async fn begin_space_for_agent(
        &mut self,
        caller: &Caller,
        visibility: Option<crate::SpaceVisibility>,
    ) -> Result<(), SpaceError> {
        let sponsor = Caller {
            agent: None,
            agent_sign_in_id: None,
            ..caller.clone()
        };
        self.begin_operation(&sponsor, WriteOperation::CreateSpace, CallTarget::None)
            .await??;
        self.allow_space_creation(caller, visibility).await?;
        self.caller = Some(caller.clone());
        Ok(())
    }

    async fn charge_operation(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let Some(agent) = caller
            .agent
            .as_ref()
            .filter(|_| counts_toward_agent_write_limit(operation))
        else {
            return Ok(Ok(()));
        };
        let owner = (
            require_stored_id(&caller.tenant_id)?,
            require_stored_id(caller.person_id())?,
        );
        if operation != WriteOperation::SetPersonalContext {
            return self.charge_agent_write(owner, &agent.id, &agent.name).await;
        }
        if let Err(limited) = self
            .charge_agent_write_in_savepoint(owner, &agent.id, &agent.name)
            .await?
        {
            // Defer quota refusal and zone lookup until the locked document is known to change.
            self.deferred_agent_write_limit = Some(limited);
        }
        Ok(Ok(()))
    }

    /// Charges one named-agent write, after authorization and before domain mutations.
    /// `owner` is `(tenant_id, sponsor_person_id)` for the verified tenant and charged agent's sponsor.
    pub async fn charge_agent_write(
        &mut self,
        owner: (Uuid, Uuid),
        agent_id: &str,
        agent_name: &str,
    ) -> InterfaceResult<Result<(), CallerError>> {
        if self.write_limit_charged {
            return Ok(Ok(()));
        }
        match self
            .charge_agent_write_on(self.transaction, owner, agent_id, agent_name)
            .await?
        {
            Ok(()) => Ok(Ok(())),
            Err(limited) => Ok(Err(self
                .resolve_agent_write_limit(self.transaction, limited)
                .await?)),
        }
    }

    async fn resolve_agent_write_limit(
        &self,
        transaction: &DatabaseTransaction,
        limited: AgentWriteLimit,
    ) -> InterfaceResult<CallerError> {
        let zone = Box::pin(
            self.state
                .zone_of(transaction, limited.owner.0, limited.owner.1),
        )
        .await?;
        Ok(CallerError::AgentTooManyWrites {
            agent: limited.agent,
            limit: limited.limit,
            retry_after: limited.retry_after,
            retry_at: limited.retry_at,
            zone,
        })
    }

    async fn charge_agent_write_in_savepoint(
        &mut self,
        owner: (Uuid, Uuid),
        agent_id: &str,
        agent_name: &str,
    ) -> InterfaceResult<Result<(), AgentWriteLimit>> {
        if self.write_limit_charged || self.deferred_agent_write_limit.is_some() {
            return Ok(Ok(()));
        }
        let savepoint = self
            .transaction
            .begin()
            .await
            .map_err(anyhow::Error::from)?;
        match self
            .charge_agent_write_on(&savepoint, owner, agent_id, agent_name)
            .await
        {
            Ok(Ok(())) => {
                self.rate_limit_savepoint = Some(savepoint);
                Ok(Ok(()))
            }
            Ok(Err(limited)) => {
                rollback_rate_limit_savepoint(savepoint).await;
                Ok(Err(limited))
            }
            Err(error) => {
                rollback_rate_limit_savepoint(savepoint).await;
                Err(error)
            }
        }
    }

    async fn charge_agent_write_on(
        &mut self,
        transaction: &DatabaseTransaction,
        owner: (Uuid, Uuid),
        agent_id: &str,
        agent_name: &str,
    ) -> InterfaceResult<Result<(), AgentWriteLimit>> {
        let key = self
            .state
            .hash_key
            .limiter_key(AGENT_WRITE_PREFIX, agent_id);
        let writes = self.state.settings.core.agents.writes_per_minute;
        let limit = AttemptLimit::builder().attempts(writes).build();
        let hit = match self.state.rate_limits.hit_in_transaction(
            transaction,
            key.as_str(),
            AGENT_WRITE_WINDOW,
            &limit,
        ) {
            Some(hit) => hit.await?,
            None => TransactionHit::builder()
                .decision(
                    self.state
                        .rate_limits
                        .hit(key.as_str(), AGENT_WRITE_WINDOW, &limit)
                        .await?,
                )
                .build(),
        };
        if let Decision::Limited { retry_after } = hit.decision {
            if let Some(reservation) = hit.reservation {
                self.state
                    .rate_limits
                    .release_reservation(reservation)
                    .await?;
            }
            return Ok(Err(AgentWriteLimit::builder()
                .owner(owner)
                .agent(agent_name)
                .limit(writes.get())
                .retry_after(retry_after)
                .retry_at(ApiTime(DateTime::<Utc>::from(
                    self.state.clock.now() + retry_after,
                )))
                .build()));
        }
        self.write_limit_charged = true;
        self.rate_limit_reservation = hit.reservation.map(|reservation| AgentWriteReservation {
            store: self.state.rate_limits.clone(),
            reservation: Some(reservation),
            additional: Vec::new(),
        });
        Ok(Ok(()))
    }

    pub(crate) async fn charge_suggestion(
        &mut self,
        caller: &Caller,
        space: Uuid,
    ) -> Result<(), crate::SuggestionError> {
        let author = format!("{}:{space}:{}", caller.tenant_id, caller.person_id());
        let key = self.state.hash_key.limiter_key("suggestion", &author);
        let count = self.state.settings.core.tasks.suggestions_per_hour;
        let attempts = NonZeroU32::new(count)
            .ok_or_else(|| anyhow::anyhow!("Suggestion limit must be positive"))?;
        let limit = AttemptLimit::builder().attempts(attempts).build();
        let window = Duration::from_secs(3600);
        let hit = match self.state.rate_limits.hit_in_transaction(
            self.transaction,
            key.as_str(),
            window,
            &limit,
        ) {
            Some(hit) => hit.await?,
            None => TransactionHit::builder()
                .decision(
                    self.state
                        .rate_limits
                        .hit(key.as_str(), window, &limit)
                        .await?,
                )
                .build(),
        };
        if let Decision::Limited { retry_after } = hit.decision {
            if let Some(reservation) = hit.reservation {
                self.state
                    .rate_limits
                    .release_reservation(reservation)
                    .await?;
            }
            return Err(crate::SuggestionError::TooMany {
                limit: count,
                retry_at: ApiTime(DateTime::<Utc>::from(self.state.clock.now() + retry_after)),
            });
        }
        if let Some(reservation) = hit.reservation {
            if let Some(existing) = &mut self.rate_limit_reservation {
                existing.additional.push(reservation);
            } else {
                self.rate_limit_reservation = Some(AgentWriteReservation::new(
                    self.state.rate_limits.clone(),
                    reservation,
                ));
            }
        }
        Ok(())
    }

    pub(crate) async fn commit_agent_write_charge(
        &mut self,
    ) -> InterfaceResult<Result<(), CallerError>> {
        if let Some(limited) = self.deferred_agent_write_limit.take() {
            return Ok(Err(self
                .resolve_agent_write_limit(self.transaction, limited)
                .await?));
        }
        if let Some(savepoint) = self.rate_limit_savepoint.take() {
            savepoint.commit().await.map_err(anyhow::Error::from)?;
        }
        Ok(Ok(()))
    }

    pub(crate) async fn rollback_agent_write_charge(&mut self) -> InterfaceResult<()> {
        self.deferred_agent_write_limit = None;
        if let Some(savepoint) = self.rate_limit_savepoint.take() {
            savepoint.rollback().await.map_err(anyhow::Error::from)?;
            self.rate_limit_reservation = None;
            self.write_limit_charged = false;
        }
        Ok(())
    }

    async fn abandon_rate_limit_savepoint(&mut self) {
        self.deferred_agent_write_limit = None;
        if let Some(savepoint) = self.rate_limit_savepoint.take() {
            rollback_rate_limit_savepoint(savepoint).await;
        }
    }

    pub(crate) async fn allow_space_creation(
        &self,
        caller: &Caller,
        visibility: Option<crate::SpaceVisibility>,
    ) -> Result<(), SpaceError> {
        self.check_tenant(&caller.tenant_id)?;
        lock_tenant_for_person_change(self.transaction, &caller.tenant_id).await?;
        self.allow_write(
            caller,
            WriteOperation::CreateSpace,
            None,
            visibility.map(WriteSubject::SpaceVisibility),
        )
        .await??;
        Ok(())
    }

    pub(crate) async fn allow_space_restore(
        &self,
        caller: &Caller,
        space_id: &str,
    ) -> InterfaceResult<Result<(), CallerError>> {
        self.allow_write(caller, WriteOperation::RestoreSpace, Some(space_id), None)
            .await
    }

    fn take_write_approval(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
        subject: Option<WriteSubject<'_>>,
    ) -> bool {
        let removal = self.take_person_removal_approval(caller, operation, target, subject);
        let deletion = self.take_tenant_deletion_approval(caller, operation, target, subject);
        removal || deletion
    }

    fn take_person_removal_approval(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
        subject: Option<WriteSubject<'_>>,
    ) -> bool {
        let removal = self.person_removal_allowed.take();
        let person = match subject {
            Some(WriteSubject::Person(person)) => Some(person),
            Some(
                WriteSubject::Account(_)
                | WriteSubject::AddPerson(_)
                | WriteSubject::ControlOperation { .. }
                | WriteSubject::PersonChange { .. }
                | WriteSubject::SpaceRoleCap { .. }
                | WriteSubject::SpaceVisibility(_)
                | WriteSubject::Tenant(_),
            )
            | None => None,
        };
        operation == WriteOperation::RemovePerson
            && target == CallTarget::None
            && removal.is_some_and(|(who, id)| who == *caller && person == Some(id.as_str()))
    }

    /// Checks removal Entitlements before credential changes, with caller policy already allowed.
    pub async fn allow_person_removal(
        &mut self,
        caller: &Caller,
        id: &str,
    ) -> InterfaceResult<Result<(), CallerError>> {
        anyhow::ensure!(
            self.person_removal_allowed.is_none()
                && self.caller_policy_asked.as_ref().is_some_and(|asked| {
                    asked.caller == *caller && asked.operation == WriteOperation::RemovePerson
                }),
            "Removal must be authorized once after the caller policy"
        );
        let allowed = self
            .allow_write(
                caller,
                WriteOperation::RemovePerson,
                None,
                Some(WriteSubject::Person(id)),
            )
            .await?;
        if allowed.is_ok() {
            self.person_removal_allowed = Some((caller.clone(), id.to_owned()));
        }
        Ok(allowed)
    }

    /// The key claimed for this write, if its caller supplied one.
    pub fn keyed_write(&self) -> Option<&KeyedWrite> {
        self.keyed_write.as_ref()
    }

    /// Asks the policy whether this removal needs a fresh sign-in, on this write's transaction.
    pub async fn removal_needs_fresh_sign_in(
        &self,
        caller: &Caller,
        person_id: &str,
    ) -> InterfaceResult<bool> {
        self.state
            .caller_policy()
            .removal_needs_fresh_sign_in(self.transaction(), caller, person_id)
            .await
    }

    fn take_tenant_deletion_approval(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
        target: CallTarget<'_>,
        subject: Option<WriteSubject<'_>>,
    ) -> bool {
        let approval = self.tenant_deletion_allowed.take();
        let tenant = match subject {
            Some(WriteSubject::Tenant(tenant)) => Some(tenant),
            Some(
                WriteSubject::Account(_)
                | WriteSubject::AddPerson(_)
                | WriteSubject::ControlOperation { .. }
                | WriteSubject::Person(_)
                | WriteSubject::PersonChange { .. }
                | WriteSubject::SpaceRoleCap { .. }
                | WriteSubject::SpaceVisibility(_),
            )
            | None => None,
        };
        operation == WriteOperation::DeleteTenant
            && target == CallTarget::None
            && approval.is_some_and(|(who, id)| who == *caller && tenant == Some(id.as_str()))
    }

    /// Checks tenant deletion Entitlements before credential changes, with caller policy already allowed.
    pub async fn allow_tenant_deletion(
        &mut self,
        caller: &Caller,
        tenant_id: &str,
    ) -> InterfaceResult<Result<(), CallerError>> {
        anyhow::ensure!(
            self.tenant_deletion_allowed.is_none()
                && self.caller_policy_asked.as_ref().is_some_and(|asked| {
                    asked.caller == *caller && asked.operation == WriteOperation::DeleteTenant
                }),
            "Tenant deletion must be authorized once after the caller policy"
        );
        let allowed = self
            .allow_write(
                caller,
                WriteOperation::DeleteTenant,
                None,
                Some(WriteSubject::Tenant(tenant_id)),
            )
            .await?;
        if allowed.is_ok() {
            self.tenant_deletion_allowed = Some((caller.clone(), tenant_id.to_owned()));
        }
        Ok(allowed)
    }

    pub(crate) async fn allow_write(
        &self,
        caller: &Caller,
        operation: WriteOperation,
        space_id: Option<&str>,
        subject: Option<WriteSubject<'_>>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let entitlements = &self.state.entitlements;
        if !entitlements.capabilities().operations.contains(&operation) {
            return Ok(Ok(()));
        }
        let ask = WriteAsk {
            operation,
            caller: Some(caller),
            space_id,
            subject,
        };
        Ok(allowed(
            entitlements.allow(self.transaction, &ask).await?,
            caller.token.as_ref(),
        ))
    }

    pub(crate) async fn preview_server_write(
        &self,
        ask: &WriteAsk<'_>,
    ) -> InterfaceResult<Preview> {
        self.state.preview_entitlements(self.transaction, ask).await
    }

    /// Checks Entitlements for a server write without a caller or operation slot.
    pub async fn allow_server_write(
        &self,
        ask: &WriteAsk<'_>,
    ) -> InterfaceResult<Result<(), CallerError>> {
        let entitlements = &self.state.entitlements;
        if !entitlements
            .capabilities()
            .operations
            .contains(&ask.operation)
        {
            return Ok(Ok(()));
        }
        Ok(allowed(
            entitlements.allow(self.transaction, ask).await?,
            ask.caller.and_then(|caller| caller.token.as_ref()),
        ))
    }

    /// Begins a write no caller makes, such as the users file's or a cleanup's; it asks nothing.
    pub(crate) fn begin_server_operation(&mut self) -> InterfaceResult<()> {
        self.begin(None)
    }

    pub(crate) fn mark_mutated(&mut self) {
        self.mutated = true;
    }

    pub(crate) fn is_clean_refusal(&self) -> bool {
        self.operations == 1
            && !self.mutated
            && self.records.is_empty()
            && self.erasure_records.is_empty()
            && self.created_spaces.is_empty()
            && self.created_tenants.is_empty()
    }

    pub(crate) fn begin_server_operation_as(
        &mut self,
        operation: WriteOperation,
    ) -> InterfaceResult<()> {
        self.begin(None)?;
        self.current_operation = Some(operation);
        Ok(())
    }

    /// Begins a read's side write, naming its reader, with no policy or entitlement check.
    pub(crate) fn begin_side_write(
        &mut self,
        caller: &Caller,
        operation: WriteOperation,
    ) -> InterfaceResult<()> {
        self.begin(Some(caller))?;
        self.current_operation = Some(operation);
        Ok(())
    }

    fn begin(&mut self, caller: Option<&Caller>) -> InterfaceResult<()> {
        self.caller_policy_asked = None;
        self.person_removal_allowed = None;
        self.tenant_deletion_allowed = None;
        self.deferred_agent_write_limit = None;
        self.unchanged_person = None;
        self.join_new_agent = false;
        self.current_operation = None;
        self.planned_space = None;
        // A setup link's approval outlasts only the write's first operation.
        if self.operations > 0 {
            self.setup_link_joiner = None;
        }
        let can_begin = !matches!(self.progress, WriteProgress::Pending);
        self.progress = WriteProgress::Pending;
        anyhow::ensure!(can_begin, "A write cannot start another library operation");
        self.operations += 1;
        self.caller = caller.cloned();
        Ok(())
    }

    pub async fn begin_agent_join(
        &mut self,
        caller: &Caller,
        space: &str,
        name: &str,
        new_agent: bool,
    ) -> InterfaceResult<Allowance> {
        self.begin_named_join(caller, space, (name, new_agent), JoinPass::First)
            .await
    }

    pub async fn begin_agent_join_repeat(
        &mut self,
        caller: &Caller,
        space: &str,
        name: &str,
        new_agent: bool,
    ) -> InterfaceResult<Allowance> {
        self.begin_named_join(caller, space, (name, new_agent), JoinPass::Repeat)
            .await
    }

    /// Spends the setup link's approval, which serves one call.
    pub(crate) fn take_setup_link_joiner(&mut self) -> InterfaceResult<Caller> {
        self.setup_link_joiner
            .take()
            .map(|joiner| *joiner)
            .context("A setup link's spaces need the caller policy's approval of that link")
    }

    pub(crate) fn set_former_owner_returns(
        &mut self,
        tenant: String,
        person_id: Uuid,
        spaces: Vec<Uuid>,
    ) {
        self.former_owner_returns = (!spaces.is_empty()).then_some((tenant, person_id, spaces));
    }

    pub(crate) fn take_former_owner_returns(&mut self) -> Option<(String, Uuid, Vec<Uuid>)> {
        self.former_owner_returns.take()
    }

    pub(crate) fn note_outside_reroute(
        &mut self,
        tenant: &str,
        person_id: Uuid,
        cause: &'static str,
    ) {
        if let Some((_, _, existing)) =
            self.outside_reroutes
                .iter_mut()
                .find(|(existing_tenant, existing_person, _)| {
                    existing_tenant == tenant && *existing_person == person_id
                })
        {
            if *existing == "role_changed" && cause != "role_changed" {
                *existing = cause;
            }
            return;
        }
        self.outside_reroutes
            .push((tenant.to_owned(), person_id, cause));
    }

    pub(crate) fn take_outside_reroutes(&mut self) -> Vec<(String, Uuid, &'static str)> {
        take(&mut self.outside_reroutes)
    }

    /// Begins `AddMember` as the joiner, or turns the `AddPerson` that just added them into it.
    pub(crate) fn begin_setup_link_spaces(&mut self, joiner: &Caller) -> InterfaceResult<()> {
        if self.operations == 0 {
            self.begin(Some(joiner))?;
        } else {
            anyhow::ensure!(
                self.current_operation == Some(WriteOperation::AddPerson)
                    && self.caller.as_ref() == Some(joiner),
                "A setup link's spaces follow only the joiner's own `AddPerson`"
            );
        }
        self.current_operation = Some(WriteOperation::AddMember);
        Ok(())
    }

    /// Begins a hand-off cancellation with caller attribution and no policy or entitlement check.
    pub fn begin_agent_join_cancel(&mut self, caller: &Caller) -> InterfaceResult<()> {
        self.begin(Some(caller))?;
        self.current_operation = Some(WriteOperation::JoinSpace);
        Ok(())
    }

    /// Asks the caller policy and Entitlements for a space-less sign-in continuation, returning `Allowance`.
    pub async fn begin_agent_sign_in_link(
        &mut self,
        caller: &Caller,
        new_agent: bool,
    ) -> InterfaceResult<Allowance> {
        self.ask_agent_sign_in_link(
            caller,
            new_agent,
            JoinPass::First,
            WriteOperation::JoinSpace,
        )
        .await
    }

    /// Asks only the caller policy when replaying a confirmed space-less sign-in continuation.
    pub async fn begin_agent_sign_in_link_repeat(
        &mut self,
        caller: &Caller,
        new_agent: bool,
    ) -> InterfaceResult<Allowance> {
        self.ask_agent_sign_in_link(
            caller,
            new_agent,
            JoinPass::Repeat,
            WriteOperation::JoinSpace,
        )
        .await
    }

    pub async fn begin_org_join(
        &mut self,
        caller: &Caller,
        new_agent: bool,
    ) -> InterfaceResult<Allowance> {
        self.ask_agent_sign_in_link(caller, new_agent, JoinPass::First, WriteOperation::JoinOrg)
            .await
    }

    pub async fn begin_org_join_repeat(
        &mut self,
        caller: &Caller,
        new_agent: bool,
    ) -> InterfaceResult<Allowance> {
        self.ask_agent_sign_in_link(caller, new_agent, JoinPass::Repeat, WriteOperation::JoinOrg)
            .await
    }

    async fn ask_agent_sign_in_link(
        &mut self,
        caller: &Caller,
        new_agent: bool,
        pass: JoinPass,
        operation: WriteOperation,
    ) -> InterfaceResult<Allowance> {
        self.begin(Some(caller))?;
        self.join_new_agent = new_agent;
        self.current_operation = Some(operation);
        let call = CallContext {
            caller,
            operation: CallOperation::Write(operation),
            target: CallTarget::None,
            space: None,
            person_add: None,
            new_agent,
            host_kind: None,
        };
        let allowance = self
            .state
            .caller_policy
            .allow(self.transaction, &call)
            .await?;
        if pass == JoinPass::First
            && !matches!(allowance, Allowance::Refused(_))
            && let Err(error) = self.allow_write(caller, operation, None, None).await?
        {
            return match error {
                CallerError::Refused(refusal) => Ok(Allowance::Refused(refusal)),
                error => Err(error.into()),
            };
        }
        Ok(allowance)
    }

    async fn begin_named_join(
        &mut self,
        caller: &Caller,
        space: &str,
        (name, new_agent): (&str, bool),
        pass: JoinPass,
    ) -> InterfaceResult<Allowance> {
        self.begin(Some(caller))?;
        self.current_operation = Some(WriteOperation::JoinSpace);
        self.ask_join(caller, (space, None), (name, new_agent), pass)
            .await
    }

    /// Asks the join policy for a space this write is about to create; a refusal or a hold ends it.
    pub(crate) async fn ask_created_space_join(
        &mut self,
        caller: &Caller,
        space: &TargetSpace,
        agent: (&str, bool),
    ) -> Result<(), SpaceError> {
        let target = (space.id.as_str(), Some(space));
        match self
            .ask_join(caller, target, agent, JoinPass::First)
            .await?
        {
            Allowance::Allowed => Ok(()),
            Allowance::Refused(refusal) => Err(CallerError::Refused(refusal).into()),
            Allowance::TokenHeld(reason) => Err(CallerError::TokenHeld {
                name: caller.token.as_ref().map(|token| token.name.clone()),
                reason,
            }
            .into()),
            // The create opens no request, so the Host's line, which names a wait, would mislead.
            Allowance::Hold(_) => Err(SpaceAccessError::AgentJoinWaiting {
                detail: created_join_waiting(self.transaction(), caller).await?,
            }
            .into()),
        }
    }

    async fn ask_join(
        &mut self,
        caller: &Caller,
        (space, checked): (&str, Option<&TargetSpace>),
        (name, new_agent): (&str, bool),
        pass: JoinPass,
    ) -> InterfaceResult<Allowance> {
        self.join_new_agent = new_agent;
        let target = CallTarget::AgentJoin { space, name };
        let planned = if let Some(checked) = checked {
            self.planned_space = Some(Some(require_stored_id(&checked.id)?));
            None
        } else {
            self.plan_space(caller, target).await?
        };
        let space = checked.or(planned.as_ref());
        let call = CallContext {
            caller,
            operation: CallOperation::Write(WriteOperation::JoinSpace),
            target,
            space,
            person_add: None,
            new_agent,
            host_kind: None,
        };
        let allowance = self
            .state
            .caller_policy
            .allow(self.transaction, &call)
            .await?;
        if pass == JoinPass::First
            && !matches!(allowance, Allowance::Refused(_))
            && let Err(error) = self
                .allow_write(
                    caller,
                    WriteOperation::JoinSpace,
                    space.map(|space| space.id.as_str()),
                    None,
                )
                .await?
        {
            return match error {
                CallerError::Refused(refusal) => Ok(Allowance::Refused(refusal)),
                error => Err(error.into()),
            };
        }
        Ok(allowance)
    }

    pub async fn append_event(
        &self,
        event: &crate::Event,
        names: &BTreeMap<Uuid, FactName>,
    ) -> InterfaceResult<()> {
        crate::keep_moment_facts(self.transaction, event, names).await?;
        self.state
            .events()
            .append(self.transaction, from_ref(event))
            .await?;
        Ok(())
    }

    pub(crate) fn caller(&self) -> Option<&Caller> {
        self.caller.as_ref()
    }

    pub(crate) fn record_agent(
        &mut self,
        (kind, member_state): (Option<EventKind>, Option<&str>),
        tenant: &str,
        refs: Vec<Refs>,
        agent: crate::AgentIdentity,
    ) {
        self.record(WriteOperation::JoinSpace, tenant, refs);
        if let Some(record) = self.records.last_mut() {
            record.event_kind = kind;
            if let Some(state) = member_state {
                record
                    .metadata
                    .insert("member_state".into(), serde_json::json!(state));
            }
            if let Some(caller) = record.caller.as_mut() {
                caller.agent = Some(agent);
            }
        }
    }

    pub(crate) fn record_count(&self) -> usize {
        self.records.len()
    }

    /// Adds `metadata` to the events of this write's caller in the records after the first `from`.
    pub(crate) fn add_record_metadata(
        &mut self,
        from: usize,
        metadata: &BTreeMap<String, serde_json::Value>,
    ) {
        // A holder's decision that this write settles or takes back is recorded as theirs.
        let own = |record: &&mut OperationWriteRecord| record.caller == self.caller;
        for record in self.records.iter_mut().skip(from).filter(own) {
            record.metadata.extend(metadata.clone());
            for transition in &mut record.work_transitions {
                transition.metadata.extend(metadata.clone());
            }
        }
    }

    /// Records a setup link a decision's effect gives, in that decision's operation, with no event.
    pub fn record_given_setup_link(&mut self, tenant: &str, id: Uuid) -> InterfaceResult<()> {
        self.check_gives_setup_link(tenant)?;
        self.record(
            WriteOperation::CreateSetupLink,
            tenant,
            vec![object_refs("setup_link", id, None)],
        );
        Ok(())
    }

    /// Refuses a setup link outside the approval of a kind that changes people, in its tenant.
    pub fn check_gives_setup_link(&self, tenant: &str) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.setup_link_tenant.as_deref() == Some(tenant),
            "Only the approval of a kind that changes people gives a setup link, in its tenant"
        );
        Ok(())
    }

    /// Records callerless issuance as the transaction's only Core operation, with no event.
    pub fn record_setup_link(&mut self, tenant: &str, id: Uuid) -> InterfaceResult<()> {
        self.begin_server_operation()?;
        self.require_first_operation()?;
        self.check_tenant(tenant)?;
        self.record(
            WriteOperation::CreateSetupLink,
            tenant,
            vec![object_refs("setup_link", id, None)],
        );
        Ok(())
    }

    /// Records an account setup link under the operation’s org caller.
    pub fn record_account_setup_link(&mut self, tenant: &str, target: Refs, link: Uuid) {
        self.record_kind(
            WriteOperation::CreateSetupLink,
            crate::PERSON_SETUP_LINK_GIVEN,
            tenant,
            vec![target],
        );
        if let Some(record) = self.records.last_mut() {
            record
                .metadata
                .insert("setup_link".into(), serde_json::json!(link));
        }
    }

    /// Records a self-reset by an account without a person in the server org.
    pub fn record_self_setup_link(&mut self, account: Uuid) -> InterfaceResult<()> {
        let operation = WriteOperation::CreateSetupLink;
        self.begin_server_operation_as(operation)?;
        self.record_scoped(
            operation,
            WriteScope::Account(account.to_string()),
            vec![object_refs("account", account, None)],
        );
        Ok(())
    }

    pub fn record(&mut self, operation: WriteOperation, tenant: &str, refs: Vec<Refs>) {
        self.record_scoped(operation, WriteScope::Tenant(tenant.to_owned()), refs);
    }

    /// Records that `stopped_at` changed to `stopped` for `account_id`.
    pub fn record_account_stop(&mut self, account_id: Uuid, stopped: bool) -> InterfaceResult<()> {
        self.begin_server_operation_as(WriteOperation::ChangeAccountStop)?;
        self.record_scoped(
            WriteOperation::ChangeAccountStop,
            WriteScope::Account(account_id.to_string()),
            vec![object_refs("account", account_id, None)],
        );
        if let Some(record) = self.records.last_mut() {
            record.event_kind = Some(crate::ACCOUNT_STOP_CHANGED);
            record
                .metadata
                .insert("before".into(), serde_json::json!({ "stopped": !stopped }));
            record
                .metadata
                .insert("after".into(), serde_json::json!({ "stopped": stopped }));
        }
        Ok(())
    }

    pub(crate) fn record_kind(
        &mut self,
        operation: WriteOperation,
        kind: EventKind,
        tenant: &str,
        refs: Vec<Refs>,
    ) {
        self.record(operation, tenant, refs);
        if let Some(record) = self.records.last_mut() {
            record.event_kind = Some(kind);
        }
    }

    pub(crate) fn record_space_deletion(
        &mut self,
        caller: &Caller,
        refs: Vec<Refs>,
        totals: StorageTotals,
    ) {
        self.record(WriteOperation::DeleteSpace, &caller.tenant_id, refs);
        if let Some(record) = self.records.last_mut() {
            record.caller = Some(caller.clone());
            record.deleted_space = Some(totals);
        }
    }

    /// Attaches committed work transitions to the outer cause just recorded.
    /// Call this after recording the departure, rather than an intermediate write.
    pub fn record_departure(&mut self, effects: &crate::AgentDeparture) -> InterfaceResult<()> {
        self.records
            .last_mut()
            .context("a departure must have an outer operation record")?
            .work_transitions
            .extend(effects.work_transitions.iter().cloned());
        Ok(())
    }

    pub(crate) fn record_member_departures(
        &mut self,
        person: Uuid,
        mut departures: BTreeMap<Uuid, Vec<crate::WorkTransition>>,
    ) -> InterfaceResult<()> {
        for record in self.records.iter_mut().rev() {
            if departures.is_empty() {
                return Ok(());
            }
            if record.operation == WriteOperation::ChangeMember {
                let transitions = record
                    .refs
                    .iter()
                    .filter(|refs| {
                        refs.record
                            .as_ref()
                            .is_some_and(|target| target.kind == "person" && target.id == person)
                    })
                    .filter_map(|refs| departures.remove(&refs.space_id?))
                    .flatten();
                record.work_transitions.extend(transitions);
            }
        }
        departures
            .is_empty()
            .then_some(())
            .context("a sponsored departure must have a member change record")
    }

    pub fn record_metadata(
        &mut self,
        operation: WriteOperation,
        tenant: &str,
        refs: Vec<Refs>,
        metadata: BTreeMap<String, serde_json::Value>,
    ) {
        self.record(operation, tenant, refs);
        if let Some(record) = self.records.last_mut() {
            record.metadata = metadata;
        }
    }

    pub(crate) fn record_kind_metadata(
        &mut self,
        operation: WriteOperation,
        kind: EventKind,
        tenant: &str,
        (refs, metadata): (Vec<Refs>, BTreeMap<String, serde_json::Value>),
    ) {
        self.record_metadata(operation, tenant, refs, metadata);
        if let Some(record) = self.records.last_mut() {
            record.event_kind = Some(kind);
        }
    }

    pub(crate) fn task_fact_caller(&self, at: i64) -> Option<&Caller> {
        self.records
            .last()
            .filter(|record| {
                record
                    .occurred_at
                    .is_some_and(|time| time.timestamp_millis() == at)
            })
            .and_then(|record| record.caller.as_ref())
            .or(self.caller.as_ref())
    }

    pub(crate) fn record_task_fact(
        &mut self,
        kind: EventKind,
        tenant: &str,
        parts: (Vec<Refs>, BTreeMap<String, serde_json::Value>),
        at: DateTime<Utc>,
    ) -> InterfaceResult<()> {
        // A finish is its own operation's fact, even when a hold settles at the same millisecond.
        let source = self
            .records
            .last()
            .filter(|record| {
                record
                    .occurred_at
                    .is_some_and(|time| time.timestamp_millis() == at.timestamp_millis())
                    && kind != crate::TASK_FINISHED
                    && (kind != crate::TASK_FLAGS_CHANGED || self.task_operation.is_none())
            })
            .cloned();
        let operation = match &source {
            Some(record) => record.operation,
            None => self.task_operation()?,
        };
        self.record_kind_metadata(operation, kind, tenant, parts);
        if let Some(source) = source
            && let Some(record) = self.records.last_mut()
        {
            record.caller = source.caller;
        }
        if let Some(record) = self.records.last_mut() {
            record.occurred_at = Some(at);
        }
        Ok(())
    }

    /// Records a settled hold's fact as its holder's, at its deadline.
    pub(crate) fn record_settled_hold(
        &mut self,
        (operation, tenant): (WriteOperation, &str),
        holder: Uuid,
        deadline: DateTime<Utc>,
        (refs, metadata): (Vec<Refs>, BTreeMap<String, serde_json::Value>),
    ) {
        self.record_metadata(operation, tenant, refs, metadata);
        if let Some(record) = self.records.last_mut() {
            record.caller = Some(holder_caller(tenant, holder));
            record.occurred_at = Some(deadline);
        }
    }

    /// Records a held decision's own event as its holder's, whoever's write ends the hold.
    pub(crate) fn record_holder_event(
        &mut self,
        kind: EventKind,
        (tenant, holder): (&str, Uuid),
        parts: (Vec<Refs>, BTreeMap<String, serde_json::Value>),
    ) {
        self.record_kind_metadata(WriteOperation::NotMeRequest, kind, tenant, parts);
        if let Some(record) = self.records.last_mut() {
            record.caller = Some(holder_caller(tenant, holder));
        }
    }

    pub(crate) fn record_with_names(
        &mut self,
        operation: WriteOperation,
        tenant: &str,
        refs: Vec<Refs>,
        fact_names: BTreeMap<Uuid, FactName>,
    ) {
        self.record(operation, tenant, refs);
        if let Some(record) = self.records.last_mut() {
            record.fact_names = fact_names;
        }
    }

    pub(crate) fn record_metadata_with_names(
        &mut self,
        operation: WriteOperation,
        tenant: &str,
        (refs, metadata): (Vec<Refs>, BTreeMap<String, serde_json::Value>),
        fact_names: BTreeMap<Uuid, FactName>,
    ) {
        self.record_metadata(operation, tenant, refs, metadata);
        if let Some(record) = self.records.last_mut() {
            record.fact_names = fact_names;
        }
    }

    /// Records the start at the export row's own `started_at`, by which its build finds it.
    pub(crate) fn record_export_created(
        &mut self,
        tenant: &str,
        started_at: DateTime<Utc>,
        (refs, metadata): (Vec<Refs>, BTreeMap<String, serde_json::Value>),
    ) {
        self.record_metadata(WriteOperation::CreateExport, tenant, refs, metadata);
        if let Some(record) = self.records.last_mut() {
            record.occurred_at = Some(started_at);
        }
    }

    pub(crate) fn record_reminder_due(
        &mut self,
        tenant: &str,
        occurred_at: DateTime<Utc>,
        (refs, metadata): (Vec<Refs>, BTreeMap<String, serde_json::Value>),
        fact_names: BTreeMap<Uuid, FactName>,
    ) {
        self.record_metadata(WriteOperation::AddRequestReminders, tenant, refs, metadata);
        if let Some(record) = self.records.last_mut() {
            record.occurred_at = Some(occurred_at);
            record.fact_names = fact_names;
        }
    }

    pub(crate) fn begin_person_host_change(
        &mut self,
        operation: WriteOperation,
        tenant: &str,
        person: &str,
    ) -> InterfaceResult<()> {
        let unchanged = self
            .unchanged_person
            .as_ref()
            .is_some_and(|(held_tenant, held)| held_tenant == tenant && held == person);
        let joint = self.records.last().is_some_and(|record| {
            matches!(
                record.operation,
                WriteOperation::AddPerson
                    | WriteOperation::ChangePerson
                    | WriteOperation::ChangePersonGrants
                    | WriteOperation::ChangeSpaceRoleCap
            ) && record.scope == WriteScope::Tenant(tenant.to_owned())
                && record.refs.iter().any(|refs| {
                    refs.record.as_ref().is_some_and(|record| {
                        record.kind == "person" && record.id.to_string() == person
                    })
                })
        });
        if joint || unchanged {
            self.current_operation = Some(operation);
            Ok(())
        } else {
            self.begin_server_operation_as(operation)?;
            self.check_tenant(tenant)
        }
    }

    fn record_scoped(&mut self, operation: WriteOperation, scope: WriteScope, refs: Vec<Refs>) {
        let space_id = refs
            .first()
            .and_then(|refs| refs.space_id)
            .filter(|id| refs.iter().all(|refs| refs.space_id == Some(*id)))
            .map(|id| id.to_string());
        if let (WriteOperation::CreateSpace, Some(id)) = (operation, space_id.as_ref()) {
            self.created_spaces.insert(id.clone());
        }
        self.records.push(OperationWriteRecord {
            work_transitions: Vec::new(),
            deleted_space: None,
            operation,
            event_kind: None,
            occurred_at: None,
            caller: self.caller.clone(),
            scope,
            space_id,
            refs,
            metadata: BTreeMap::new(),
            fact_names: BTreeMap::new(),
        });
        self.progress = WriteProgress::Completed;
    }

    pub(crate) async fn check_store(
        &self,
        caller: &Caller,
        store_id: Uuid,
        size: u64,
    ) -> InterfaceResult<Result<(), CallerError>> {
        Ok(allowed(
            self.state
                .entitlements
                .check_store(
                    self.transaction,
                    &StoreAsk {
                        store_id,
                        size,
                        caller,
                    },
                )
                .await?,
            caller.token.as_ref(),
        ))
    }

    pub(crate) async fn settle_store(
        &self,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> InterfaceResult<()> {
        self.state
            .entitlements
            .settle_store(self.transaction, store_id, size, origin)
            .await
    }

    pub(crate) fn entitlements(&self) -> &dyn Entitlements {
        self.state.entitlements.as_ref()
    }

    pub(crate) fn access(&self) -> OperationAccess<'_> {
        OperationAccess::Write(self)
    }

    pub(crate) fn require_first_operation(&self) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.operations == 1,
            "This operation must be the first library operation in the transaction"
        );
        Ok(())
    }

    pub(crate) fn created_tenant(&mut self, tenant_id: &str) {
        self.created_tenants.insert(tenant_id.to_owned());
    }

    pub(crate) fn check_tenant(&self, tenant_id: &str) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.operations <= 1 || self.created_tenants.contains(tenant_id),
            "A later library operation must target a tenant created by this transaction"
        );
        Ok(())
    }

    pub(crate) fn queue_arrival(&mut self, tenant_id: Uuid, item: NewArrival) {
        self.pending_arrivals.push((tenant_id, item));
    }

    pub(crate) fn queue_arrivals(
        &mut self,
        tenant_id: Uuid,
        items: impl IntoIterator<Item = NewArrival>,
    ) {
        self.pending_arrivals
            .extend(items.into_iter().map(|item| (tenant_id, item)));
    }

    pub(crate) fn queue_arrival_move(&mut self, task: &space_task::Model) {
        if let (Some(agent), Some(sign_in), Some(session)) = (
            task.holder,
            task.holding_sign_in_id,
            task.holding_session_key.as_ref(),
        ) {
            self.pending_arrival_moves
                .insert((task.tenant_id, agent, task.id), (sign_in, session.clone()));
        }
    }

    pub(crate) fn clear_pending_arrivals_for_task(
        &mut self,
        tenant_id: Uuid,
        task_id: Uuid,
        deleted_requests: &[Uuid],
    ) {
        self.pending_arrival_moves
            .retain(|&(pending_tenant, _, pending_task), _| {
                (pending_tenant, pending_task) != (tenant_id, task_id)
            });
        self.pending_arrivals.retain_mut(|(pending_tenant, item)| {
            if *pending_tenant != tenant_id {
                return true;
            }
            if item
                .request_id
                .is_some_and(|request_id| deleted_requests.contains(&request_id))
            {
                return false;
            }
            if item.task_id != Some(task_id) {
                return true;
            }
            if item.request_id.is_some() {
                item.task_id = None;
                return true;
            }
            false
        });
    }

    pub(crate) fn clear_pending_arrivals_for_tenant(&mut self, tenant_id: Uuid) {
        self.pending_arrival_moves
            .retain(|&(pending_tenant, _, _), _| pending_tenant != tenant_id);
        self.pending_arrivals
            .retain(|(pending_tenant, _)| *pending_tenant != tenant_id);
    }

    pub(crate) fn handle(&self) -> OperationHandle<'a> {
        OperationHandle::Write(self.transaction, &self.state.settings().catalogs)
    }

    pub fn finish_without_record(&mut self) {
        self.progress = WriteProgress::Completed;
    }

    /// Completes a person change that changes nothing, which `change_person_grants` may still join.
    pub(crate) fn finish_person_unchanged(&mut self, tenant: &str, person: &str) {
        self.unchanged_person = Some((tenant.to_owned(), person.to_owned()));
        self.finish_without_record();
    }

    pub fn state(&self) -> &LibraryState {
        self.state
    }

    pub(crate) fn personal_context_erasure(&self) -> InterfaceResult<&dyn PersonalContextJournal> {
        self.state
            .personal_context_erasure()
            .context("personal context erasure journal is not configured")
    }

    /// Records a secret yielded once by an approved change in this write.
    pub fn yield_secret(&mut self, secret: YieldedSecret) {
        self.yielded_secret = Some(secret);
    }

    pub(crate) fn yielded_secret(&self) -> Option<&YieldedSecret> {
        self.yielded_secret.as_ref()
    }

    pub(crate) fn erasure_entry_id(&self) -> Option<Uuid> {
        self.erasure_records.first().map(|record| record.entry_id)
    }

    pub(crate) fn erasure_entry_ids(&self) -> Vec<Uuid> {
        self.erasure_records
            .iter()
            .map(|record| record.entry_id)
            .collect()
    }

    pub(crate) fn record_erasure(&mut self, record: ErasureRecord) {
        self.erasure_records.push(record);
    }

    async fn plan_space(
        &mut self,
        caller: &Caller,
        target: CallTarget<'_>,
    ) -> InterfaceResult<Option<TargetSpace>> {
        if target == CallTarget::None {
            return Ok(None);
        }
        let row = target_space_row(self.transaction, caller, target).await?;
        self.planned_space = Some(row.as_ref().map(|space| space.id));
        visible_target_space(self.transaction, caller, target, row.as_ref()).await
    }

    pub(crate) fn current_operation(&self) -> Option<WriteOperation> {
        self.current_operation
    }

    /// Lets an approval's change read the write as its own operation; returns what to put back.
    pub(crate) fn set_current_operation(
        &mut self,
        operation: Option<WriteOperation>,
    ) -> Option<WriteOperation> {
        replace(&mut self.current_operation, operation)
    }

    pub(crate) fn check_planned_space(&self, space: Uuid) -> Result<(), SpaceAccessError> {
        if self
            .planned_space
            .is_some_and(|planned| planned != Some(space))
        {
            self.mark_stale_plan();
            return Err(SpaceAccessError::StalePlan);
        }
        Ok(())
    }

    pub(crate) fn carry_request(&mut self, space: Uuid, request: Option<HeldRequest>) {
        self.held_request = request.map(|request| (space, request));
    }

    pub(crate) fn carried_request(&self, space: Uuid) -> Option<HeldRequest> {
        self.held_request
            .filter(|(carried, _)| *carried == space)
            .map(|(_, request)| request)
    }

    /// Records that running the whole write again can clear the stale plan it is about to return.
    pub(crate) fn mark_stale_plan(&self) {
        self.stale_plan.store(true, Ordering::Relaxed);
    }

    fn is_plan_stale(&self) -> bool {
        self.stale_plan.load(Ordering::Relaxed)
    }

    pub(crate) fn mark_space_open(&self, space: Uuid) -> InterfaceResult<()> {
        self.opened_spaces
            .lock()
            .map_err(|_| anyhow::anyhow!("Space access tracking failed"))?
            .insert(space);
        Ok(())
    }

    fn validate_opened_spaces(&mut self) -> InterfaceResult<()> {
        let opened = self
            .opened_spaces
            .get_mut()
            .map_err(|_| anyhow::anyhow!("Space access tracking failed"))?;
        for record in &self.records {
            if archive_rule(record.operation) == ArchiveRule::Through {
                continue;
            }
            for id in record
                .refs
                .iter()
                .chain(
                    record
                        .work_transitions
                        .iter()
                        .map(|transition| &transition.refs),
                )
                .filter_map(|refs| refs.space_id)
            {
                anyhow::ensure!(
                    opened.contains(&id) || self.created_spaces.contains(&id.to_string()),
                    "{:?} did not open space {id}",
                    record.operation
                );
            }
        }
        Ok(())
    }

    pub(crate) fn check_space(&self, space_id: &str) -> InterfaceResult<()> {
        anyhow::ensure!(
            self.operations <= 1
                || self.created_spaces.contains(space_id)
                || self
                    .caller
                    .as_ref()
                    .is_some_and(|caller| self.created_tenants.contains(&caller.tenant_id)),
            "A later library operation must target a space created by this transaction or a tenant created by it"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteOperation {
    AcceptGoal,
    AcceptTask,
    AckGoal,
    AddAccountEvent,
    AddCheckpoint,
    AddComment,
    AddExportContents,
    AddFileTexts,
    AddFinding,
    AddGoalPeriods,
    AddGoalUpdate,
    AddHomeOpen,
    AddMember,
    AddMute,
    AddPerson,
    AddPin,
    AddRenditions,
    AddRequestReminders,
    AddRound,
    AddRun,
    AddSpendReport,
    AddressSuggestion,
    AnswerGoal,
    AnswerRequest,
    ApproveGoal,
    ApprovePersonRequest,
    ApprovePersonalContextProposal,
    ApproveRequest,
    ArchiveSpace,
    AskApproval,
    AskQuestion,
    AskSponsor,
    AttachKnowledge,
    BindAgentSession,
    BindGoal,
    BlockGoal,
    CancelTask,
    ChangeAccountStop,
    ChangeAppearance,
    ChangeConnectTool,
    ChangeGoal,
    ChangeGoalGates,
    ChangeGoalHealth,
    ChangeHomeLayout,
    ChangeHomePins,
    ChangeHomeTemplate,
    ChangeKnowledgeEntry,
    ChangeLapsedClaims,
    ChangeMember,
    ChangeNotificationSettings,
    ChangePassword,
    ChangePerson,
    ChangePersonGrants,
    ChangeProfile,
    ChangeQuietFlags,
    ChangeSession,
    ChangeSpace,
    ChangeSpaceHold,
    ChangeSpaceLayout,
    ChangeSpaceRoleCap,
    ChangeSpaceTemplate,
    ChangeTask,
    ChangeTenant,
    ChangeViewChoice,
    ClaimTask,
    CompleteAgentFile,
    ConfirmGoal,
    CorrectSuggestion,
    CreateAccount,
    CreateAgentSignIn,
    CreateCliSignIn,
    CreateConfirmLink,
    CreateExport,
    CreateHomeLayout,
    CreateKnowledgeEntry,
    CreateSession,
    CreateSetupLink,
    CreateSpace,
    CreateStepUp,
    CreateTask,
    CreateTenant,
    CreateToken,
    DeclineAgent,
    DeclineGoal,
    DeclinePersonalContextProposal,
    DeclineRequest,
    DeclineSuggestion,
    DeclineTask,
    DeleteAccount,
    DeleteCliSignIn,
    DeleteComment,
    DeleteExpiredAccountLinks,
    DeleteExpiredAuthorizationCodes,
    DeleteExpiredDeviceSignInRequests,
    DeleteExpiredHandOffs,
    DeleteExpiredSignIns,
    DeleteFile,
    DeleteKnowledgeEntry,
    DeletePersonalContext,
    DeleteReadyExports,
    DeleteReplacedRefreshTokens,
    DeleteSession,
    DeleteSpace,
    DeleteTask,
    DeleteTenant,
    DeleteUnusedClients,
    DisconnectAgent,
    DisconnectSignIn,
    DismissKnowledge,
    DismissSetupCard,
    DropGoal,
    EditComment,
    EndAbandonedStores,
    EraseKnowledge,
    EraseRecordField,
    FinishTask,
    HandOffRequest,
    HideHomeSuggestion,
    HideSetupCard,
    JoinGoal,
    JoinOrg,
    JoinSpace,
    JoinSpaceAsOwner,
    LeaveSpace,
    LinkFile,
    MakeGoalStanding,
    MarkInboxRead,
    MarkRequestOpened,
    MarkSeen,
    MarkUnusedAgentSignIn,
    MovePin,
    NotMeKnowledge,
    NotMeRequest,
    NotMeTask,
    NotYetGoal,
    OfferGoal,
    OkAgent,
    PassPersonRequest,
    ProposeGoal,
    ProposeGoalChange,
    ProposePersonalContext,
    PursueGoal,
    ReadBackSuggestion,
    ReassignRequest,
    RecordKeyOutcome,
    RecordKnowledgeReads,
    RecordRequestPickup,
    RecordSpaceContextDelivery,
    RecordStepUpOpener,
    RecordSuggestionPickup,
    RefuseAgentFile,
    RegisterAgentFile,
    RejectPersonRequest,
    ReleaseGoal,
    RemoveAgent,
    RemoveComment,
    RemoveFile,
    RemoveMember,
    RemoveMute,
    RemovePerson,
    RemovePin,
    RemoveTaskBlocker,
    ReopenGoal,
    ReportFile,
    RestoreFile,
    RestoreHomeLayout,
    RestoreSpace,
    RestoreSpaceLayout,
    ReturnTask,
    ReviewDateKnowledge,
    ReviewTask,
    RevisePersonRequest,
    RevisePlan,
    RevokeExports,
    RevokeToken,
    RollBackKnowledgeEntry,
    RotateJoinCode,
    RuleKnowledge,
    SetGoal,
    SetPersonalContext,
    StartTask,
    SubmitPersonRequest,
    SuggestGoal,
    SuggestTask,
    UpToDateKnowledge,
    VerifyTask,
    ViewKnowledge,
    WithdrawPersonRequest,
    WithdrawReport,
    WithdrawRequest,
    WithdrawSuggestion,
}

impl WriteOperation {
    /// Stable name matching the operation's wire identifier.
    pub const fn as_str(self) -> &'static str {
        operation_name(self)
    }

    /// Whether the operation's primary target is a space rather than a child object.
    pub const fn targets_space(self) -> bool {
        matches!(
            self,
            Self::AddMember
                | Self::ArchiveSpace
                | Self::AskApproval
                | Self::AskQuestion
                | Self::ChangeMember
                | Self::ChangeSpace
                | Self::ChangeSpaceHold
                | Self::ChangeSpaceLayout
                | Self::ChangeSpaceRoleCap
                | Self::ChangeSpaceTemplate
                | Self::CreateKnowledgeEntry
                | Self::CreateTask
                | Self::DeleteSpace
                | Self::DismissSetupCard
                | Self::HideSetupCard
                | Self::JoinSpace
                | Self::JoinSpaceAsOwner
                | Self::LeaveSpace
                | Self::MarkSeen
                | Self::ProposeGoal
                | Self::ProposePersonalContext
                | Self::RecordSpaceContextDelivery
                | Self::RemoveMember
                | Self::RestoreSpace
                | Self::RestoreSpaceLayout
                | Self::RotateJoinCode
                | Self::SetPersonalContext
                | Self::StartTask
        )
    }
}

/// How delivery verification checks the agent inside the write transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryAgentCheck<'a> {
    Bound(&'a str),
    Explicit(&'a str),
    Implicit,
}

/// Fresh agent identity and posting flag verified under Auth's lock graph for delivery.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifiedDeliveryCaller {
    pub agent: AgentIdentity,
    pub posts: bool,
}

fn is_admission_event(record: &OperationWriteRecord) -> bool {
    let Some(kind) = record
        .event_kind
        .or_else(|| default_event_kind(record.operation))
    else {
        return false;
    };
    if kind == AGENT_JOINED || kind == AGENT_OK_GIVEN {
        return true;
    }
    let is_agent = record
        .refs
        .first()
        .and_then(|refs| refs.record.as_ref())
        .is_some_and(|item| item.kind == "agent");
    if kind == MEMBER_JOINED {
        return is_agent;
    }
    kind == MEMBER_CHANGED
        && is_agent
        && record.operation == WriteOperation::ChangeMember
        && state_field(&record.metadata, "before") == Some("pending")
        && state_field(&record.metadata, "after") == Some("active")
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct AdmissionKey {
    tenant_id: Uuid,
    agent_id: Uuid,
    sign_in_id: Option<Uuid>,
}

fn state_field<'a>(metadata: &'a BTreeMap<String, JsonValue>, key: &str) -> Option<&'a str> {
    metadata
        .get(key)
        .and_then(|value| value.get("state"))
        .and_then(JsonValue::as_str)
}

fn admission_lookup_key(record: &OperationWriteRecord) -> Option<AdmissionKey> {
    let WriteScope::Tenant(tenant) = &record.scope else {
        return None;
    };
    let tenant_id = stored_id(tenant)?;
    let agent_id = record
        .refs
        .first()
        .and_then(|refs| refs.record.as_ref())
        .filter(|item| item.kind == "agent")
        .map(|item| item.id)?;
    let sign_in_id = matches!(
        record.operation,
        WriteOperation::JoinOrg | WriteOperation::JoinSpace
    )
    .then(|| {
        record
            .caller
            .as_ref()
            .and_then(|caller| caller.agent_sign_in_id.as_deref())
            .and_then(stored_id)
    })
    .flatten();
    Some(AdmissionKey {
        tenant_id,
        agent_id,
        sign_in_id,
    })
}

async fn enrich_admission_events<'a>(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    records: &'a [OperationWriteRecord],
) -> InterfaceResult<Cow<'a, [OperationWriteRecord]>> {
    let mut batches: BTreeMap<(Uuid, Option<Uuid>), BTreeSet<Uuid>> = BTreeMap::new();
    let mut targets: Vec<(usize, AdmissionKey)> = Vec::new();
    for (index, record) in records.iter().enumerate() {
        if !is_admission_event(record) {
            continue;
        }
        let Some(key) = admission_lookup_key(record) else {
            continue;
        };
        batches
            .entry((key.tenant_id, key.sign_in_id))
            .or_default()
            .insert(key.agent_id);
        targets.push((index, key));
    }
    if targets.is_empty() {
        return Ok(Cow::Borrowed(records));
    }
    let mut loaded: HashMap<AdmissionKey, AgentAdmissionFacts> = HashMap::new();
    for ((tenant_id, sign_in_id), agent_ids) in batches {
        let ids: Vec<Uuid> = agent_ids.into_iter().collect();
        let facts = state
            .agent_admission_facts(transaction, tenant_id, &ids, sign_in_id)
            .await?;
        for (agent_id, fact) in facts {
            loaded.insert(
                AdmissionKey {
                    tenant_id,
                    agent_id,
                    sign_in_id,
                },
                fact,
            );
        }
    }
    let mut owned = records.to_vec();
    for (index, key) in targets {
        let Some(facts) = loaded.get(&key) else {
            continue;
        };
        let metadata = &mut owned[index].metadata;
        metadata.insert("tool_code".into(), json!(facts.tool_code));
        metadata.insert("tool_kind".into(), json!(facts.tool_kind));
        metadata.insert("vendor_code".into(), json!(facts.vendor_code));
        metadata.insert("sponsor_id".into(), json!(facts.sponsor_id.to_string()));
    }
    Ok(Cow::Owned(owned))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WriteScope {
    Account(String),
    Server,
    Tenant(String),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteRecord<'a> {
    pub operation: WriteOperation,
    #[builder(default = None)]
    pub event_kind: Option<EventKind>,
    pub caller: Option<&'a Caller>,
    pub scope: &'a WriteScope,
    pub space_id: Option<String>,
    pub refs: &'a [Refs],
    #[builder(default = BTreeMap::new())]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

/// An authorized operation that requires a fresh sign-in.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FreshAsk<'a> {
    pub need: FreshNeed<'a>,
    pub action: FreshAction<'a>,
}

/// Request inputs the sign-in must cover.
#[derive(Clone, Copy, Debug)]
pub enum FreshNeed<'a> {
    /// The resolved content call and its query.
    Read(&'a RouteCall, &'a str),
    /// The write whose idempotency key has been claimed.
    Write(&'a KeyedWrite),
}

/// The operation's catalog name and the step a person confirms during reauthentication.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FreshAction<'a> {
    pub operation: &'a str,
    /// A code such as `step.add_run`. A registered catalog words `<step>`, `<step>_action` and
    /// `<step>_confirmed` with `$device` and, where the step has one, `$target`.
    pub step: &'static str,
    pub target: &'a str,
}

impl LibraryState {
    pub(crate) async fn session_is_fresh(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
    ) -> InterfaceResult<bool> {
        self.caller
            .session_is_fresh_in_transaction(transaction, caller)
            .await
    }

    /// Checks freshness on the operation's transaction after access and permission checks.
    pub async fn require_fresh_sign_in(
        &self,
        transaction: &DatabaseTransaction,
        caller: &Caller,
        ask: FreshAsk<'_>,
    ) -> InterfaceResult<()> {
        self.caller
            .require_fresh_sign_in_in_transaction(transaction, caller, ask)
            .await
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AgentWriteLimit {
    owner: (Uuid, Uuid),
    agent: String,
    limit: u32,
    retry_after: Duration,
    retry_at: ApiTime,
}

#[derive(Eq, PartialEq)]
struct AskedCall {
    caller: Caller,
    operation: WriteOperation,
    person_add: Option<PersonAddVia>,
}

fn holder_caller(tenant: &str, holder: Uuid) -> Caller {
    Caller::builder()
        .person_id(holder.to_string())
        .tenant_id(tenant)
        .tenant_kind(TenantKind::Org)
        .org_role(None)
        .agent(None)
        .agent_sign_in_id(None)
        .channel(Some(crate::ActorChannel::Web))
        .build()
}

enum WritePurpose {
    Commit,
    Preview,
}

enum WriteProgress {
    Completed,
    Empty,
    Pending,
}

fn allowed(allowance: Allowance, token: Option<&crate::TokenIdentity>) -> Result<(), CallerError> {
    match allowance {
        Allowance::Allowed => Ok(()),
        Allowance::Hold(_) => Err(CallerError::AgentRequired),
        Allowance::Refused(refusal) => Err(CallerError::Refused(refusal)),
        Allowance::TokenHeld(reason) => Err(CallerError::TokenHeld {
            name: token.map(|token| token.name.clone()),
            reason,
        }),
    }
}

fn defers_allowance(operation: WriteOperation, subject: Option<WriteSubject<'_>>) -> bool {
    let unresolved_ask = matches!(
        subject,
        Some(WriteSubject::ControlOperation { subject: None, .. })
    );
    unresolved_ask
        || matches!(
            operation,
            WriteOperation::AddMember
                | WriteOperation::ChangeSpace
                | WriteOperation::CreateSpace
                | WriteOperation::DeleteSpace
                | WriteOperation::RestoreSpace
        )
}

fn person_add_origin(
    operation: WriteOperation,
    subject: Option<WriteSubject<'_>>,
) -> Option<PersonAddVia> {
    match subject {
        Some(WriteSubject::AddPerson(offer)) => Some(offer.via),
        Some(
            WriteSubject::Account(_)
            | WriteSubject::ControlOperation { .. }
            | WriteSubject::Person(_)
            | WriteSubject::PersonChange { .. }
            | WriteSubject::SpaceRoleCap { .. }
            | WriteSubject::SpaceVisibility(_)
            | WriteSubject::Tenant(_),
        )
        | None => (operation == WriteOperation::AddPerson).then_some(PersonAddVia::Caller),
    }
}

/// Builds and boxes a large future in a frame that returns before the first poll.
/// A debug build would keep several copies of it in an awaiting caller's frame, even under `Box::pin`.
pub(crate) fn boxed<F: Future>(make: impl FnOnce() -> F) -> Pin<Box<F>> {
    Box::pin(make())
}

pub(crate) fn object_refs(kind: &str, id: Uuid, space_id: Option<Uuid>) -> Refs {
    Refs::builder()
        .space_id(space_id)
        .record(Some(object_ref(kind, id)))
        .build()
}

pub(crate) fn object_ref(kind: &str, id: Uuid) -> RecordRef {
    RecordRef::builder().kind(kind).id(id).build()
}

async fn journal_erasures(
    journal: Option<&dyn PersonalContextJournal>,
    erasures: &[ErasureRecord],
) -> InterfaceResult<()> {
    let Some(journal) = journal else {
        return Ok(());
    };
    for record in erasures {
        journal.journal(record).await?;
    }
    Ok(())
}

async fn rollback_rate_limit_savepoint(savepoint: DatabaseTransaction) {
    if let Err(cause) = savepoint.rollback().await {
        tracing::error!(%cause, "could not roll back rate-limit savepoint");
    }
}
