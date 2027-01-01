use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    Caller, CommentNoticeRemoval, InboxRecordFact, InboxTask, OfferedGoal, ProposalFacts,
    TargetKind,
};
use lorebay_messages::{AccountLanguage, Value};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

/// Batched recipient reads for the notifications pipeline and delivery.
pub trait RecipientDirectory: Send + Sync {
    /// Each person's account, through the link that outlives a removal.
    ///
    /// An absent or purged link may be omitted. Return an error if the read failed or is incomplete.
    fn accounts<'a>(
        &'a self,
        tenant_id: Uuid,
        person_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Uuid>>>;

    /// The accounts among these whose deletion has started.
    fn deleting<'a>(&'a self, account_ids: &'a [Uuid]) -> BoxFuture<'a, Result<HashSet<Uuid>>>;

    /// Each account's profile time zone, an IANA name. Use an explicit UTC name for UTC.
    /// A missing or malformed answer leaves civil-time scheduling unavailable.
    fn time_zones<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>>;

    /// Reads profile time zones inside an open write transaction.
    fn time_zones_in<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, String>>> {
        self.time_zones(account_ids)
    }

    /// Each account's chosen and detected language. An account with neither may be omitted.
    fn languages<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountLanguage>>>;

    /// Current email state for each account read, including explicit absence and deletion.
    /// An omitted result means the read is incomplete.
    fn email_accounts<'a>(
        &'a self,
        accounts: &'a [AccountEmailRead],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountEmailState>>>;

    /// The stop of each account a server ever stopped; the others are left out.
    fn account_stops<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, AccountStop>>>;

    /// Reads each candidate with this reader's current access and, for digest items, mutes.
    /// A digest slot in Notice context checks current namespace access and names.
    /// DigestUpdate context checks access and mutes for each Inbox item.
    /// Missing results and errors leave the affected candidates unavailable.
    fn read_notifications<'a>(
        &'a self,
        reader: &'a NotificationReader,
        candidates: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>>;

    /// Reads candidates with current access inside an open write transaction.
    fn read_notifications_in<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        reader: &'a NotificationReader,
        candidates: &'a [NotificationCandidate],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, CurrentNotification>>> {
        self.read_notifications(reader, candidates)
    }

    /// Current task facts for a digest, after checking the recipient's task and space access.
    fn read_digest_tasks<'a>(
        &'a self,
        _reader: &'a NotificationReader,
        _records: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, InboxTask>>> {
        Box::pin(ready(Ok(HashMap::new())))
    }

    /// The address an `account.email_changed` event replaced, while it is kept.
    /// The caller treats an absent required address as a handler failure. Errors from the
    /// read preserve their cause and carry safe diagnostics without the address.
    fn previous_address(&self, event_id: Uuid) -> BoxFuture<'_, Result<Option<String>>>;

    /// Reads once per intake batch; storage-backed directories override the legacy bridge with a bulk read.
    fn previous_addresses<'a>(
        &'a self,
        event_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Option<String>>>> {
        Box::pin(async move {
            let mut addresses = HashMap::new();
            for id in event_ids.iter().copied().collect::<BTreeSet<_>>() {
                addresses.insert(id, self.previous_address(id).await?);
            }
            Ok(addresses)
        })
    }

    /// The tenant ID and person ID of each account's Personal namespace.
    fn personal_namespaces<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, (Uuid, Uuid)>>>;

    /// Each account's active tenant and person IDs, including its Personal namespace.
    #[expect(
        clippy::type_complexity,
        reason = "The port exposes account, tenant and person IDs directly."
    )]
    fn tenants<'a>(
        &'a self,
        account_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, Vec<(Uuid, Uuid)>>>>;

    /// Display names by ID of people, agents, spaces, orgs and tokens: each the name itself, or
    /// a phrase such as `personal_org` builds.
    fn names<'a>(&'a self, ids: &'a [Uuid]) -> BoxFuture<'a, Result<BTreeMap<Uuid, Value>>>;

    /// Each space's `namespace/space` web path, for links to the space and its records.
    /// Asks only for spaces the authorized read just named to the reader.
    /// Spaces left out, and the default of no spaces, get no link.
    fn space_paths<'a>(
        &'a self,
        _space_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<BTreeMap<Uuid, String>>> {
        Box::pin(ready(Ok(BTreeMap::new())))
    }

    /// The candidates identical in words and options to an earlier open question from the same
    /// asker to the same person, as `(request_id, person_id)` pairs, read from Core's current text.
    /// The candidates name no asker: Core compares the asker, words and options, and answers a pair
    /// only while its earlier request is open and still waits on the person. Return an error if
    /// the read failed or is incomplete.
    fn identical_questions<'a>(
        &'a self,
        candidates: &'a [IdenticalAsk],
    ) -> BoxFuture<'a, Result<HashSet<(Uuid, Uuid)>>>;

    /// Kept names of moments the account is a recipient of, whose objects may be gone. Answer as
    /// Core's `FactsReader::Recipient` with every person ID the account holds or has held in any
    /// tenant, removed ones included: a moment may belong to another tenant than the namespace.
    fn moment_facts<'a>(
        &'a self,
        reader: &'a NotificationReader,
        event_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, Value>>>>;

    /// Reads kept moment names inside an open write transaction.
    fn moment_facts_in<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        reader: &'a NotificationReader,
        event_ids: &'a [Uuid],
    ) -> BoxFuture<'a, Result<HashMap<Uuid, BTreeMap<Uuid, Value>>>> {
        self.moment_facts(reader, event_ids)
    }
}

/// A question to check against the open questions waiting on the same person.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct IdenticalAsk {
    pub request_id: Uuid,
    pub person_id: Uuid,
    pub tenant_id: Uuid,
    /// The person's earlier questions that may still be open, in the order their emails were owed.
    pub earlier: Vec<Uuid>,
}

/// An account lookup for a send attempt. A stored address needs only an account status check.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountEmailRead {
    pub account_id: Uuid,
    pub lookup: EmailLookup,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailLookup {
    Status,
    VerifiedAddress,
}

#[derive(Clone, Eq, PartialEq)]
pub enum AccountEmailState {
    /// An active account when only its status was requested.
    Active,
    Deleting,
    Gone,
    /// An active account without the requested verified address.
    Unverified,
    Verified {
        address: String,
    },
}

/// What a server's stops mean for an account that was ever stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountStop {
    /// The account works again: email starts with what is new since `at`, when it last started.
    Restarted { at: DateTime<Utc> },
    /// Only the notice of a removal from an org and the account's security notices are emailed.
    Stopped,
}

/// The account and namespace from which one batch of candidates must be checked.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationReader {
    pub account_id: Uuid,
    pub tenant_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    /// The authenticated Inbox caller. Scheduled delivery uses the recipient identity instead.
    #[builder(default = None)]
    pub caller: Option<Caller>,
}

/// A stable event or slot whose content must be checked again at send.
/// Inbox and relay candidates can name an event by ID when their rows omit its kind and schema.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationSource {
    Event {
        id: Uuid,
        kind: Option<String>,
        schema_version: Option<i16>,
    },
    Slot {
        at: DateTime<Utc>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationReadKind {
    DigestUpdate,
    Notice,
    /// Read by source event ID; `record_id` is only a target hint.
    RelayDecision {
        record_id: Option<Uuid>,
    },
    Request,
}

/// One immutable object identity, with no recorded keys or tokens.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationObject {
    pub kind: String,
    pub id: Uuid,
}

/// The immutable object IDs and version recorded for an event.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationRefs {
    pub record: Option<NotificationObject>,
    pub outermost: Option<NotificationObject>,
    pub version: Option<i64>,
}

/// A stored candidate sent to the Host's current access and state read.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationCandidate {
    pub id: Uuid,
    pub source: NotificationSource,
    pub type_key: String,
    pub kind: NotificationReadKind,
    pub refs: NotificationRefs,
    pub space_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub enum CurrentNotification {
    /// The reader cannot open the candidate, or muted it in the digest.
    Denied,
    Ready(NotificationFacts),
    /// The request stops waiting for this reader.
    Resolved,
}

/// Current render facts from the same authorized read.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationFacts {
    /// Display names by ID, including proposal entry titles.
    pub names: BTreeMap<Uuid, Value>,
    /// The AI tool's vendor code of each agent or agent sign-in the email marks, by its ID.
    #[builder(default = BTreeMap::new())]
    pub vendor_codes: BTreeMap<Uuid, String>,
    /// The approved entry path or decline reason visible to this reader.
    #[builder(default = None)]
    pub proposal: Option<ProposalFacts>,
    #[builder(default = 0)]
    pub identical_open_requests: u32,
    /// What a request email of Core's request types states; a Ready answer for one without it retries.
    #[builder(default = None)]
    pub request: Option<Box<RequestFacts>>,
    /// Current comment facts, read only for an authorized recipient.
    #[builder(default = None)]
    pub comment: Option<Box<CommentNoticeFacts>>,
    /// Current facts for a Reply or Relayed update, read only for its authorized recipient.
    #[builder(default = None)]
    pub decision: Option<Box<DecisionFacts>>,
    /// Current goal title and short link, read only for an authorized recipient.
    #[builder(default = None)]
    pub goal: Option<Box<GoalNoticeFacts>>,
    /// The ID and current name of the person of the update's agent; none once they are erased.
    /// A request's names already word its agent with the person, so its answer may omit this.
    #[builder(default = None)]
    pub agent_sponsor: Option<(Uuid, String)>,
    /// Reason recorded on the operator act for `account.exported`, never stored in events or fields.
    #[builder(default = None)]
    pub operator_reason: Option<String>,
}

impl NotificationFacts {
    /// The name of the agent's person, where the reader is someone else.
    pub(crate) fn agent_person(&self, reader: Option<Uuid>) -> Option<String> {
        self.agent_sponsor
            .as_ref()
            .filter(|(person, _)| Some(*person) != reader)
            .map(|(_, name)| name.clone())
    }
}

/// The current title and short link of a goal referenced by an update.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalNoticeFacts {
    pub title: String,
    #[builder(default = None)]
    pub short_link: Option<String>,
}

/// The transient quote and record facts used to render a mention update.
#[derive(Clone)]
pub struct CommentNoticeFacts {
    pub quote: Option<String>,
    pub erased: bool,
    pub removal: Option<CommentNoticeRemoval>,
    pub link: Option<Url>,
    pub records: Vec<InboxRecordFact>,
}

impl Debug for CommentNoticeFacts {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CommentNoticeFacts")
            .finish_non_exhaustive()
    }
}

/// What a request email states, read from Core at send; names come in `NotificationFacts::names`.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestFacts {
    pub asker_id: Uuid,
    /// The agent that asked, where one did.
    #[builder(default = None)]
    pub asker_agent_id: Option<Uuid>,
    /// That agent's name alone, for the email that says "Lark asks you".
    #[builder(default = None)]
    pub asker_agent_name: Option<Value>,
    /// The asker as this reader calls them: a name, or a phrase such as `qualified_agent` builds.
    pub provenance: Value,
    pub target_key: Option<String>,
    /// The current title if the recipient may read it.
    pub target_title: Option<String>,
    /// A target removed since the request was written.
    #[builder(default = None)]
    pub missing_target: Option<TargetKind>,
    /// The asker's own words; for an Achievement request, the wordings of the goal's checks.
    pub words: String,
    pub options: Vec<String>,
    /// When it started blocking; set only for a Blocking request.
    pub blocking_since: Option<DateTime<Utc>>,
    /// When the request started waiting on this reader.
    pub waiting_since: DateTime<Utc>,
    /// The request's short link, opening its target with the request in view; on the server's web
    /// base, or the email omits it.
    pub link: Url,
    /// For a request passed on, the person it waited on before.
    pub passed_from: Option<Uuid>,
    /// True for a task offer, which accepts only one of its two options and no written answer.
    #[builder(default = false)]
    pub offer: bool,
    /// True for an agent's request to join a space, whose `words` the host writes.
    #[builder(default = false)]
    pub join: bool,
}

/// Authorized facts of a decision on a request or recorded in the reader’s name.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecisionFacts {
    pub decider_id: Option<Uuid>,
    pub decision: Option<String>,
    pub request_kind: String,
    pub target_key: Option<String>,
    pub target_title: Option<String>,
    pub words: Option<String>,
    pub space_id: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    pub link: Option<Url>,
    #[builder(default = None)]
    pub agent_id: Option<Uuid>,
    #[builder(default = None)]
    pub vendor_name: Option<String>,
    #[builder(default = None)]
    pub option_label: Option<String>,
    #[builder(default = false)]
    pub voided: bool,
    #[builder(default = None)]
    pub voided_by: Option<String>,
    #[builder(default = None)]
    pub asker_id: Option<Uuid>,
    #[builder(default = false)]
    pub can_not_me: bool,
    /// The recorded answer, where an agent recorded it.
    #[builder(default = None)]
    pub decision_id: Option<Uuid>,
    #[builder(default = None)]
    pub offered_goal: Option<OfferedGoal>,
}

impl Debug for AccountEmailState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Active => "Active",
            Self::Deleting => "Deleting",
            Self::Gone => "Gone",
            Self::Unverified => "Unverified",
            Self::Verified { .. } => "Verified { .. }",
        })
    }
}
