//! Accounts, sign-in, sessions, tokens and the OAuth server.

use std::sync::Arc;

pub use account_mail::*;
pub use account_store::*;
pub use bot_check::*;
pub use browser_session::*;
pub use caller::{AGENT_HEADER, PersonAccount, SESSION_HEADER, bearer, reads_agent_headers};
pub use caller_resolver::*;
pub use client_document::*;
pub use config::*;
pub use database_accounts::*;
pub use domain::account_deletion::account_is_live;
pub use domain::operator_record::*;
pub use domain::{
    add_person_control_operation, agent_control_operations, person_control_operations,
    token_control_operations,
};
pub use messages::*;

pub use domain::{
    access::{AgentCaller, PersonCaller, PersonSignIn},
    account_deletion::{
        AccountDeletionError, FinishCloseInput, delete_account, finish_account_close,
    },
    account_stop::{change_account_stop, org_person_account},
    agent_notices::event_kinds,
    agent_session_start::{
        check_session_start, get_session_start, get_session_start_with_news,
        get_space_session_start, join_org_as_caller, join_space_as_caller,
        join_space_as_caller_with_news, list_agent_arrivals, list_agent_arrivals_with_news,
        read_space_session_start, read_space_session_start_with_news,
    },
    agents::{agent_hears_next_chat, audit_agent_names, live_agent_tools},
    caller::{BrowserCallerError, PersonCallerError, VerifiedCaller},
    credential_cleanup::{CredentialCleanupError, RemovedCredentials, remove_expired_credentials},
    named_agents::{
        AgentControl, CreateSpaceOutcome, JoinOrgInput, JoinSpaceInput, NamedAgentError, NamedJoin,
        bind_agent_session, create_space_as_named, create_space_for_agent, create_space_key,
        create_space_without_agent_name, decide_hand_off, disconnect_agent,
        disconnect_agent_for_sponsor, disconnect_sign_in, join_org, join_org_key, join_space,
        join_space_key, named_space_key,
    },
    operator::{
        AccountExportBinding, AccountExportCore, CancelActInput, ExportedAccount, ExportedAddress,
        ExportedAgentSignIn, ExportedAppearance, ExportedCliSignIn, ExportedDevice,
        ExportedLinkedSignIn, ExportedOrg, ExportedSession, FinishExportInput,
        OPERATOR_ACT_METADATA_KEY, OperatorAct, OperatorActActor, OperatorActState,
        OperatorCommand, RecordExportInput, StartCloseInput, StartedClose, cancel_operator_act,
        cancel_waiting_operator_acts_in, find_operator_act, finish_export, list_operator_acts,
        mark_close_mailed, operator_act_actors_in, operator_act_reasons_in, read_account_export_in,
        record_export, resolve_account_target, start_account_close,
    },
    operator_message::{
        MessageCounts, MessageLease, MessageRecipient, MessageRecipientState,
        OperatorActRecipientRow, StartMessageInput, claim_operator_message,
        mark_operator_message_recipient, operator_act_recipients, preview_operator_message,
        release_operator_message, settle_operator_message_recipient, start_operator_message,
    },
    operator_org::{
        FinishOrgInput, OperatorRecipient, OperatorRecipientState, OrgDeletionHook,
        OrgObjectorsHook, OrgOwnerHook, OrgOwnerHookInput, StartOrgDeleteInput, StartOrgOwnerInput,
        StartedOrgDelete, StartedOrgOwner, finish_org_delete, finish_org_owner,
        mark_recipient_mailed, org_owner_done_recipients, start_org_delete, start_org_owner,
    },
    password::hash_password,
    people_admin::{OrgPersonChange, change_org_person_checked_in, change_org_person_in},
    person_sign_in::Identity,
    plugin_offer::{plugin_suggested, plugin_suggestion_due},
    profile::{ProfileChange, ProfileError, change_profile, person_time_zone},
    restore::release_credentials,
    server_admins::{give_server_admin_link, join_server_admins},
    session::parse_client_agent,
    tenant_deletion::{
        DeletionCounts, OrgDeletion, TenantDeletionError, TenantDeletionPreview, delete_org_tenant,
        delete_org_tenant_checked_in_write, delete_org_tenant_in_write, preview_delete_tenant,
        preview_delete_tenant_by_server,
    },
    token::rotate_signing_key,
    users::{UsersFileAccountMap, UsersFileAccounts},
};

pub use fresh_sign_in::{FreshCaller, FreshClaim, FreshWrite};
pub use host_reads::*;
pub use hosted::{
    AddOrgPersonError, CreateOrgError, CreatedOrg, InviteOrgPersonError, NewOrg,
    OrgPersonInvitation, OrgPersonJoin, add_org_person, create_org, create_org_in_write,
    invite_org_person,
};
pub use inbound::*;
pub use jobs::*;
pub use lorebay_core::OrgRole;
pub use me::{
    add_identity_route, appearance_routes, delete_account_route, delete_current_session_route,
    delete_session_route, list_identities_route, list_sessions_route, password_route,
    profile_routes, remove_identity_route,
};
pub use migration::*;
pub use notification_reads::*;
pub use oauth::{no_store_headers, oauth_routes};
pub use oidc_verifier::OutsideTokens;
pub use org_people::*;
pub use org_write::*;
pub use previous_email::*;
pub use previous_email_purge::account_purge_functions;
pub use problem::AuthProblem;
pub use retention::*;
pub use routes::*;
pub use setup_links::*;
pub use sign_in::*;
pub use sign_up_policy::*;
pub use space_rows_purge::space_purge_functions;
pub use state::*;
pub use tenant_rows_purge::tenant_purge_functions;
pub use token_verifier::*;

mod account_mail;
mod account_store;
mod bot_check;
mod browser_session;
mod caller;
mod caller_resolver;
mod client_document;
mod config;
mod database_accounts;
mod domain;
#[expect(
    dead_code,
    reason = "sea-orm-cli emits relations before all consumers exist"
)]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "sea-orm-cli emits column enums in database column order"
)]
mod entity;
mod fresh_sign_in;
mod host_reads;
mod hosted;
mod inbound;
mod jobs;
mod me;
mod messages;
mod migration;
mod notification_reads;
mod oauth;
mod oidc_verifier;
mod org_people;
mod org_write;
mod previous_email;
mod previous_email_purge;
mod problem;
mod rate_limit;
mod repository;
mod retention;
mod routes;
mod setup_links;
mod sign_in;
mod sign_up_policy;
mod space_rows_purge;
mod state;
mod telemetry;
mod tenant_rows_purge;
mod token_verifier;

/// Registers token stopping beside the consumers that receive its emitted events.
pub fn personal_token_consumer(
    log: lorebay_core::EventLog,
    clock: Arc<dyn lorebay_types::Clock>,
) -> Arc<dyn lorebay_core::ChangeConsumer> {
    domain::personal_token_lifecycle::consumer(log, clock)
}
