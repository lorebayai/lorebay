pub use suggestions::*;
mod suggestion_anchors;
mod suggestions;
pub use catch_up::*;
pub(crate) mod agent_approval_departure;
mod catch_up;
pub use account_join_prompt::*;
pub use agent_departure::*;
pub use agent_departure_notice::*;
pub use agent_file_input::*;
pub use agent_file_links::*;
pub use agent_file_reports::*;
pub use agent_file_stores::*;
pub use agent_files::*;
mod attached_addresses;
mod file_deletion;
pub use file_compare::*;
pub use file_restore::*;
mod file_gone;
mod file_search;
mod file_text_index;
pub use agent_list::*;
pub use agent_members::*;
pub use agent_prompts::*;
pub use agent_session_tasks::*;
pub use agent_space_access::archived_agent_refusal;
pub use agent_space_access::*;
pub use agent_waiting::*;
pub use agent_waiting_list::*;
pub use audit::*;
pub use comment_notification_reads::*;
pub use file_deletion::*;
pub use file_search::*;
pub use file_text_index::FILE_SEARCH_SURFACE;
pub(crate) use file_text_index::IndexFileTextsJob;
mod comment_notification_reads;
mod control_files;
pub use change_reading::{ChangeReading, ReadingLine, change_holds};
mod change_reading;
mod confirmation;
pub(crate) use confirmation::*;
mod control_members;
pub use control_members::departing_agent_line;
mod control_operations;
pub use control_operations::{
    ControlOperation, ControlOperations, ControlRequest, OwnSubject, ResolveAsk, ResolvedAsk,
    Verdict,
};
mod control_agents;
mod decision_channel;
mod request_forms;
pub use decision_notifications::*;
pub use request_forms::*;
mod decision_notifications;
pub use comments::*;
mod agent_spend;
mod comments;
mod display_caller;
mod done_lately;
mod export_build;
mod export_comments;
mod export_goals;
mod export_storage;
mod export_tasks;
mod exports;
mod returned_failed;
mod task_outcomes;
pub use agent_spend::*;
pub use done_lately::*;
pub use export_build::BuildExportsJob;
pub use returned_failed::*;
pub use task_outcomes::*;
mod export_revocation;
pub(crate) use agent_files::file_display_name;
pub use connect_tool::first_connect_tool_named_at;
pub use export_revocation::{REVOKE_EXPORTS_LEASE, RevokeExportsJob};
pub use export_storage::{end_exports_started_by, export_location_owners, export_purge_functions};
pub use exports::*;
pub use id::{decode_task_id, encode_task_id, random_secret_hex};
pub use inbox_requests::*;
pub use inbox_tasks::*;
pub use join_prompt_connect::{JOIN_PROMPT_TOOLS, connect_tool_kind};
pub(crate) use knowledge::display_name_or_derived;
pub use knowledge::*;
pub use knowledge_diff::*;
pub use standing_acceptances::*;
mod knowledge_diff;
pub use knowledge_batch_approve::*;
pub use knowledge_erase::*;
pub use knowledge_erasure::knowledge_erasure_purge_functions;
pub use knowledge_error::*;
mod knowledge_file_calls;
mod knowledge_files;
pub use knowledge_file_calls::{
    MAX_NEW_FILES, NewKnowledgeFile, start_knowledge_change, start_knowledge_create,
};
pub use knowledge_files::*;
pub use knowledge_flags::*;
pub use knowledge_health::*;
pub use knowledge_history::*;
pub use knowledge_input::*;
pub use knowledge_list::*;
pub use knowledge_marks::*;
pub use knowledge_part5::*;
pub use knowledge_proposals::*;
pub use knowledge_provenance::*;
pub use knowledge_reads::*;
pub use knowledge_rules::*;
pub use latest_results::*;
pub use live::*;
pub use notification_reads::*;
pub use pagination::{Page, PageOptions, PageSizeError};
pub use people::*;
pub use person_grants::*;
mod outside_reroutes;
pub(crate) use outside_reroutes::{flush_outside_reroutes, open_outside_waiters};
mod latest_results;
mod personal_context;
mod personal_context_erasure;
mod personal_tokens;
pub use person_request_apply::*;
pub use person_request_input::*;
pub use person_request_list::*;
pub use person_request_revise::*;
pub use person_request_revisions::*;
pub use person_request_withdraw::*;
pub use person_requests::*;
pub use personal_context::*;
pub use personal_context_erasure::*;
pub use personal_tokens::*;
mod goals;
mod home;
pub use goals::*;
pub(crate) use goals::{
    goal_successor, offer_goals_in, pass_ineligible_goals, pass_ineligible_goals_with_targets,
    preview_passing_goals, preview_passing_goals_with_targets,
};
pub use home::*;
pub use space_layout::*;
pub use space_news::*;
mod view_choice;
pub use view_choice::*;
mod previews;
mod turned_down;
pub use previews::*;
mod pins;
pub use pins::*;
pub use plugin_suggestion::*;
mod record_deletion;
pub use record_deletion::record_deletion_purge_functions;
mod request_approve_host;
mod request_ask;
mod request_reads;
pub use request_reads::*;
mod request_words_removed_notice;
pub use request_words_removed_notice::*;
mod request_decide;
pub(crate) use request_decide::live_database_now;
mod request_hand_off;
pub use request_hand_off::*;
mod request_hold_job;
mod request_notifications;
mod request_reminders;
pub use request_approve_host::*;
pub use request_arrivals::*;
pub(crate) use request_arrivals::{NewArrival, arrival_active_model};
pub use request_ask::*;
pub use request_decide::*;
pub use request_hold_job::*;
pub use request_notifications::*;
pub use request_reminders::*;
mod search;
pub use search::*;
mod session_delivery;
pub use session_delivery::*;
mod storage_totals;
pub use storage_totals::*;
mod short_links;
mod step_ups;
mod storage_events;
pub use short_links::*;
pub use space_access::{
    AgentSpace, AgentSpaceChoice, Namespace, SpaceAccessError, SpaceReference, SpaceRole,
    SpaceRoleError, read_namespace, resolve_agent_space, resolve_caller_namespace, resolve_space,
};
pub(crate) use space_access::{
    check_active_person, require_active_person, role_in_space, tenant_space,
};
pub use space_archive::*;
pub use space_delete::*;
pub use space_files::*;
pub use space_hold::{
    SpaceHold, SpaceHoldInput, SpaceHoldResult, SpaceHoldScope, change_space_hold,
    change_space_hold_in,
};
pub use space_role_cap::*;
pub use space_rows_purge::{
    delete_batch, purge_row_batches, require_deletion, space_rows_purge_functions,
};
pub(crate) use space_state::{ArchiveRule, HeldRequest, archive_rule};
pub use space_state::{SpaceEntry, open_space};
pub use spaces::*;
pub(crate) use spaces::{build_space, created_join_waiting};
pub use step_ups::*;
pub use task_access::{TaskAccessError, TaskStateHint};
pub use task_endings::*;
pub use task_filter::*;
pub use task_group::*;
pub use task_history::*;
pub use task_holds::*;
pub use task_input::*;
pub use task_leases::*;
pub(crate) use task_links::PERSON_SUBTASKS_MAX;
pub use task_links::{
    RemoveTaskBlockerInput, RemovedBlocker, TaskKnowledgeLink, TaskLink, remove_task_blocker,
};
pub use task_list::*;
pub use task_not_me::*;
pub use task_outline::*;
pub use task_passages::{TaskPassageError, resolve_result_passages};
pub use task_result_sections::*;
pub use task_results::*;
pub use task_review::*;
pub use task_state::*;
pub use task_stepped_in::*;
pub use task_time_jobs::*;
pub use task_verdicts::*;
pub use task_verified::*;
pub use tasks::*;
mod task_stepped_in;
pub use tenant_counts::*;
pub use tenant_input::*;
pub use tenant_rows_purge::tenant_purge_functions;
pub use tenants::*;
pub use upload_address::upload_address_caller;
pub use waiting_requests::*;

use jiff::tz::TimeZone;
use lorebay_http::ApiTime;
use lorebay_messages::{Message, TimeStyle, Value, ceil_minute, message};
use lorebay_types::{
    CALLER_ACCOUNT_DELETED_CODE, CALLER_ACCOUNT_STOPPED_CODE, CLI_SIGN_IN_ENDED_CODE,
    SESSION_ENDED_CODE, SESSION_FRESH_SIGN_IN_REQUIRED_CODE, SESSION_SECOND_STEP_REQUIRED_CODE,
    Secret,
};
use std::time::Duration;
use thiserror::Error;

use crate::{Refusal, messages};

/// Stored cause explaining why a CLI sign-in ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CliSignInEndReason {
    Expired,
    Recovered,
    RefreshReused,
    Removed,
    Reset,
    Restored,
    SignedOut,
    SignedOutElsewhere,
    Unused,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum CallerError {
    AccountDeleted,
    AccountStopped,
    AgentDisconnected(Message),
    AgentNoSpace(Message),
    AgentNotFound,
    AgentNotNamed,
    AgentRequired,
    AgentSignInEnded {
        reason: String,
        sentence: Message,
    },
    AgentSponsorDeparted(Message),
    AgentTooManyWrites {
        agent: String,
        /// The writes the agent may make in one minute.
        limit: u32,
        retry_after: Duration,
        retry_at: ApiTime,
        zone: TimeZone,
    },
    CliConfirmationReplaced {
        challenge: Option<Secret<String>>,
    },
    #[error("{}", cli_sign_in_ended(device, *reason, host, *idle).english())]
    CliSignInEnded {
        device: String,
        reason: CliSignInEndReason,
        host: String,
        /// `sign_in.cli_idle`, which an unused sign-in's sentence states.
        idle: Duration,
    },
    FreshSignInRequired {
        challenge: Option<Secret<String>>,
    },
    /// A `Lorebay-Agent` or `Lorebay-Session` header the call cannot use.
    InvalidCallerHeader {
        header: &'static str,
        too_long: bool,
    },
    InvalidSession,
    OtherNamespace {
        own: String,
    },
    PersonRequired,
    /// The caller policy's or Entitlements' refusal.
    Refused(Refusal),
    SecondStepRequired,
    SessionEnded,
    TokenExpired {
        name: String,
        at: String,
    },
    TokenHeld {
        name: Option<String>,
        reason: Message,
    },
    TokenRevoked {
        name: String,
    },
    TokenStopped {
        name: String,
        reason: String,
    },
    TokenWaiting {
        name: String,
        whom: String,
    },
    TokensOff,
}

impl CallerError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AccountDeleted => CALLER_ACCOUNT_DELETED_CODE,
            Self::AccountStopped => CALLER_ACCOUNT_STOPPED_CODE,
            Self::AgentRequired => "task.agent_only",
            Self::AgentDisconnected(_) => "agent.disconnected",
            Self::AgentNoSpace(_) => "agent.no_space",
            Self::AgentNotNamed => "agent.not_named",
            Self::AgentNotFound => "not_found.generic",
            Self::AgentTooManyWrites { .. } => "agent.too_many_writes",
            Self::AgentSponsorDeparted(_) => "agent_sign_in.ended",
            Self::AgentSignInEnded { .. } => "agent_sign_in.ended",
            Self::CliSignInEnded { .. } => CLI_SIGN_IN_ENDED_CODE,
            Self::FreshSignInRequired { .. } | Self::CliConfirmationReplaced { .. } => {
                SESSION_FRESH_SIGN_IN_REQUIRED_CODE
            }
            Self::PersonRequired => "caller.person_only",
            Self::InvalidSession | Self::InvalidCallerHeader { .. } => "validation.failed",
            Self::OtherNamespace { .. } => "not_found.generic",
            Self::Refused(refusal) => refusal.code,
            Self::SecondStepRequired => SESSION_SECOND_STEP_REQUIRED_CODE,
            Self::SessionEnded => SESSION_ENDED_CODE,
            Self::TokenExpired { .. } => "token.expired",
            Self::TokenHeld { .. } => "token.held",
            Self::TokenRevoked { .. } => "token.revoked",
            Self::TokenStopped { .. } => "token.stopped",
            Self::TokenWaiting { .. } => "token.waiting",
            Self::TokensOff => "server.feature_unsupported",
        }
    }

    /// The refusal's words.
    pub fn message(&self) -> Message {
        match self {
            Self::AccountDeleted => message!(messages, "core-caller-account-deleted"),
            Self::AccountStopped => message!(messages, "core-caller-account-stopped"),
            Self::AgentDisconnected(sentence)
            | Self::AgentNoSpace(sentence)
            | Self::AgentSignInEnded { sentence, .. }
            | Self::AgentSponsorDeparted(sentence) => sentence.clone(),
            Self::AgentNotFound => message!(messages, "core-not-found-generic-short"),
            Self::AgentNotNamed => message!(messages, "core-agent-not-named"),
            Self::AgentRequired => message!(messages, "task-agent-only"),
            Self::AgentTooManyWrites {
                agent,
                limit,
                retry_at,
                zone,
                ..
            } => agent_write_limit_message(agent, *limit, *retry_at, zone),
            Self::CliConfirmationReplaced { .. } | Self::FreshSignInRequired { .. } => {
                message!(messages, "core-session-fresh-sign-in-required")
            }
            Self::CliSignInEnded {
                device,
                reason,
                host,
                idle,
            } => cli_sign_in_ended(device, *reason, host, *idle),
            Self::InvalidCallerHeader { header, too_long } => {
                caller_header_message(header, *too_long)
            }
            Self::InvalidSession => {
                message!(messages, "core-validation-failed-session-key-too-long")
            }
            Self::OtherNamespace { own } => message!(
                messages,
                "core-not-found-other-namespace",
                own = Value::Text(own.clone())
            ),
            Self::PersonRequired => message!(messages, "caller-person-only"),
            Self::Refused(refusal) => refusal.sentence.clone(),
            Self::SecondStepRequired => message!(messages, "core-session-second-step-required"),
            Self::SessionEnded => message!(messages, "core-session-ended"),
            Self::TokenExpired { name, at } => message!(
                messages,
                "token-expired",
                name = Value::Text(name.clone()),
                at = Value::Text(at.clone())
            ),
            Self::TokenRevoked { name } => {
                message!(messages, "token-revoked", name = Value::Text(name.clone()))
            }
            Self::TokenHeld { name, reason } => token_held(name.as_deref(), reason),
            Self::TokenWaiting { name, whom } => token_waiting(name, whom),
            Self::TokenStopped { name, reason } => message!(
                messages,
                "token-stopped",
                name = Value::Text(name.clone()),
                reason = Value::Text(reason.clone())
            ),
            Self::TokensOff => message!(messages, "token-off"),
        }
    }
}

fn token_held(name: Option<&str>, reason: &Message) -> Message {
    match name {
        Some(name) => message!(
            messages,
            "token-held",
            name = Value::Text(name.into()),
            reason = Value::Message(reason.clone())
        ),
        None => reason.clone(),
    }
}

fn token_waiting(name: &str, whom: &str) -> Message {
    message!(
        messages,
        "token-waiting",
        name = Value::Text(name.into()),
        whom = Value::Text(whom.into())
    )
}

/// The user-facing `cli_sign_in.ended` detail sentence.
pub fn cli_sign_in_ended(
    device: &str,
    reason: CliSignInEndReason,
    host: &str,
    idle: Duration,
) -> Message {
    let device = Value::Text(device.to_owned());
    let host = Value::Text(host.to_owned());
    match reason {
        CliSignInEndReason::Expired => message!(
            messages,
            "core-cli-sign-in-ended-expired",
            device = device,
            host = host
        ),
        CliSignInEndReason::Recovered => message!(
            messages,
            "core-cli-sign-in-ended-recovered",
            device = device,
            host = host
        ),
        CliSignInEndReason::RefreshReused => message!(
            messages,
            "core-cli-sign-in-ended-refresh-reused",
            device = device,
            host = host
        ),
        CliSignInEndReason::Removed => message!(
            messages,
            "core-cli-sign-in-ended-removed",
            device = device,
            host = host
        ),
        CliSignInEndReason::Reset => message!(
            messages,
            "core-cli-sign-in-ended-reset",
            device = device,
            host = host
        ),
        CliSignInEndReason::Restored => message!(
            messages,
            "core-cli-sign-in-ended-restored",
            device = device,
            host = host
        ),
        CliSignInEndReason::SignedOut => message!(
            messages,
            "core-cli-sign-in-ended-signed-out",
            device = device,
            host = host
        ),
        CliSignInEndReason::SignedOutElsewhere => message!(
            messages,
            "core-cli-sign-in-ended-signed-out-elsewhere",
            device = device,
            host = host
        ),
        CliSignInEndReason::Unused => message!(
            messages,
            "core-cli-sign-in-ended-unused",
            device = device,
            host = host,
            idle = Value::Duration(idle)
        ),
    }
}

fn agent_write_limit_message(
    agent: &str,
    limit: u32,
    retry_at: ApiTime,
    zone: &TimeZone,
) -> Message {
    message!(
        messages,
        "agent-too-many-writes",
        agent = Value::Text(agent.to_owned()),
        limit = Value::Count(i64::from(limit)),
        retry_at = Value::Time {
            at: ceil_minute(retry_at.0),
            zone: Some(zone.clone()),
            style: TimeStyle::Offset,
        }
    )
}

pub(super) fn reject_nul<E>(value: &str, error: impl FnOnce() -> E) -> Result<(), E> {
    if value.contains('\0') {
        return Err(error());
    }
    Ok(())
}

mod agent_file_input;
mod agent_file_links;
mod agent_file_reports;
mod agent_file_stores;
mod agent_files;
mod agent_list;
mod agent_prompts;
mod audit;
mod control_knowledge;
mod file_compare;
mod file_restore;
pub(crate) mod file_scan;
pub(crate) mod id;
mod inbox_requests;
mod inbox_tasks;
pub(crate) mod key;
mod knowledge;
mod knowledge_batch_approve;
mod knowledge_erase;
mod knowledge_erase_version;
mod knowledge_erasure;
mod knowledge_error;
mod knowledge_flags;
mod knowledge_hash;
mod knowledge_health;
mod knowledge_held_edit;
mod knowledge_history;
mod knowledge_input;
mod knowledge_link_index;
mod knowledge_links;
mod knowledge_list;
mod knowledge_marks;
mod knowledge_not_me;
mod knowledge_part5;
mod knowledge_proposal_erase;
mod knowledge_proposals;
mod knowledge_provenance;
mod knowledge_reads;
mod knowledge_search;
mod knowledge_snippet;
pub use knowledge_not_me::*;
mod knowledge_rebase;
mod knowledge_rules;
mod live;
mod metrics;
mod notification_reads;
pub(crate) mod pagination;
mod people;
mod person_grants;
mod person_request_apply;
mod person_request_events;
mod person_request_input;
mod person_request_list;
pub(crate) use person_request_list::open_proposal_outdated;
mod person_request_revise;
mod person_request_revisions;
mod person_request_withdraw;
mod person_requests;
mod proposal_notices;
mod request_arrivals;
mod request_arrivals_format;
pub(crate) mod request_routing;
mod space_access;
mod space_archive;
mod space_delete;
mod space_files;
pub(crate) mod space_hold;
mod space_layout;
mod space_news;
mod space_role_cap;
mod space_rows_purge;
mod space_slug;
pub(crate) mod space_state;
mod spaces;
pub(crate) mod stored;
mod task_access;
mod task_endings;
mod task_filter;
mod task_group;
mod task_history;
mod task_holds;
mod task_input;
mod task_leases;
mod task_links;
mod task_list;
mod task_marks;
mod task_offers;
pub use task_marks::AgentMark;
mod outline_text;
mod task_not_me;
mod task_outline;
mod task_passages;
mod task_result_sections;
mod task_results;
mod task_review;
mod task_state;
mod task_time_jobs;
mod task_verdicts;
mod task_verified;
mod tasks;
mod tenant_counts;
mod tenant_input;
mod tenant_rows_purge;
mod tenants;
mod time;
mod upload_address;
mod waiting_requests;

mod account_join_prompt;
mod agent_members;
mod connect_tool;
mod join_prompt_connect;
mod plugin_suggestion;
mod standing_acceptances;

mod agent_departure;
pub(crate) mod agent_departure_notice;
mod agent_session_tasks;
pub(crate) mod agent_space_access;
mod agent_waiting;
mod agent_waiting_list;

pub use agent_names::qualified_agent_name;
mod agent_names;

/// Validates the optional opaque session key before a transport selects or drops it.
pub fn validate_agent_session_key(session: Option<&str>) -> Result<(), CallerError> {
    if session.is_some_and(|key| key.len() > 256) {
        return Err(CallerError::InvalidSession);
    }
    Ok(())
}

/// A sentence only an agent reads, which stays English.
pub(in crate::domain) fn agent_only(sentence: impl Into<String>) -> Message {
    #[expect(
        clippy::disallowed_methods,
        reason = "agent-only refusal stays English"
    )]
    Message::verbatim(sentence.into())
}

pub(super) fn format_count(count: usize) -> String {
    let digits = count.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

mod request_not_me;
mod request_openings;
pub use request_not_me::*;
pub use request_openings::*;
mod request_relays;
mod task_snapshot;
mod verdict_not_me;

mod stored_reason;
pub use stored_reason::StoredReason;

fn caller_header_message(header: &str, too_long: bool) -> Message {
    if too_long {
        message!(
            messages,
            "core-validation-failed-caller-header-too-long",
            header = Value::Text(header.to_owned())
        )
    } else {
        message!(
            messages,
            "core-validation-failed-caller-header-missing",
            header = Value::Text(header.to_owned())
        )
    }
}
mod agent_org_join;
pub use agent_org_join::*;

mod file_trim;
pub use file_trim::*;

mod file_trim_purge;
pub use file_trim_purge::trim_purge_functions;

mod operator_record;
pub use operator_record::*;
mod record_field_catalogue;
mod record_field_copies;
mod record_field_erasure;
mod record_field_goal_catalogue;
mod record_field_goal_copies;
pub use record_field_erasure::*;
