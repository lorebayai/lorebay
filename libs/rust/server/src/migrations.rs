use std::collections::BTreeSet;

use anyhow::Result;
use lorebay_database::MigrationSet;
use sea_orm::sea_query::{Alias, IntoIden, Order, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DynIden};
use sea_orm_migration::{MigrationTrait, MigratorTrait, SchemaManager, async_trait};
use thiserror::Error;

/// Tables the OSS migration set owns, excluding its migration history.
pub const OSS_TABLES: &[&str] = &[
    "account",
    "account_change",
    "account_deletion",
    "account_email_change",
    "account_link",
    "account_identity",
    "account_password",
    "account_person",
    "account_previous_email",
    "agent",
    "agent_activity",
    "agent_arrival",
    "agent_arrival_ack",
    "agent_arrival_counter",
    "agent_departure_notice",
    "agent_org_join",
    "agent_session",
    "agent_sign_in",
    "agent_sign_in_agent",
    "appearance",
    "audit_event",
    "change_card",
    "change_index_instance",
    "consumer_position",
    "device",
    "device_sign_in_request",
    "digest_setting",
    "erasure_entries",
    "erasure_journal_mark",
    "erasure_tombstones",
    "event",
    "export",
    "export_contents",
    "export_revocation_position",
    "hand_off",
    "home_open",
    "home_pin",
    "home_state",
    "home_widget",
    "idempotency_item",
    "idempotency_run",
    "indexed_change",
    "job_lease",
    "last_look",
    "live_outbox",
    "member",
    "moment_fact",
    "moment_fact_scope",
    "mute",
    "notification",
    "notification_batch_window",
    "notification_code",
    "notification_code_length",
    "notification_delivery",
    "notification_generation",
    "notification_preference",
    "notification_read",
    "notification_relay_item",
    "oauth_client",
    "oauth_code",
    "operator_act",
    "operator_act_recipient",
    "parked_event",
    "person_sign_in",
    "personal_token",
    "preview_grant",
    "purge_rows",
    "rate_limit",
    "refresh_token_history",
    "render_job",
    "restore_state",
    "scope_keys",
    "seen_change",
    "seen_position",
    "server_reset",
    "server_setting",
    "session",
    "setup_link",
    "setup_link_confirm",
    "short_link",
    "sign_in_attempt_receipt",
    "sign_up_allowlist",
    "space",
    "space_agent_approval",
    "space_agent_delivery",
    "space_agent_file",
    "space_agent_file_report",
    "space_agent_file_version",
    "space_comment",
    "space_comment_target",
    "space_connect_tool",
    "space_checkpoint",
    "space_hold",
    "space_goal",
    "space_goal_terms",
    "space_goal_proposal_version",
    "space_goal_check",
    "space_goal_term_check",
    "space_goal_pursuit",
    "space_goal_finding",
    "space_goal_plan",
    "space_goal_plan_drop",
    "space_goal_plan_item",
    "space_goal_plan_item_check",
    "space_goal_plan_milestone",
    "space_goal_plan_milestone_check",
    "space_goal_round",
    "space_goal_spend_report",
    "space_goal_period",
    "space_goal_update",
    "space_goal_update_result",
    "space_goal_round_decision",
    "space_goal_round_found",
    "space_goal_verifier",
    "space_knowledge",
    "space_knowledge_approval_outcome",
    "space_knowledge_mark",
    "space_knowledge_mark_outcome",
    "space_knowledge_proposal",
    "space_knowledge_proposal_revision",
    "space_knowledge_proposal_view",
    "space_knowledge_read",
    "space_knowledge_version",
    "space_layout",
    "space_member_suggestion",
    "space_member_suggestion_anchor",
    "space_person",
    "space_personal_context",
    "space_personal_context_proposal",
    "space_person_request",
    "space_pin",
    "space_pin_lock",
    "space_request_assignment",
    "space_request_attachment_span",
    "space_request_hold",
    "space_request_opener",
    "space_request_relay",
    "space_request_rotation",
    "space_search_name",
    "space_file_text",
    "space_setup_card_dismiss",
    "space_setup_card_hide",
    "space_view_choice",
    "space_slug",
    "space_step_up",
    "space_task",
    "space_task_blocker",
    "space_task_goal_history",
    "space_task_knowledge",
    "space_task_result",
    "space_task_result_decision",
    "space_task_result_deliverable",
    "space_task_result_open_note",
    "space_task_verdict",
    "space_task_verified_item",
    "space_task_verified_outcome",
    "space_tenant",
    "space_tenant_slug",
    "token_signing_key",
    "trim_plan",
    "trim_plan_version",
    "trim_run",
];

/// Reasons startup refuses a schema before applying any migration.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum MigrationRefusal {
    #[error("Database was written by an earlier release.")]
    EarlierSchema,
    #[error(
        "Database holds migration {version}, which this build doesn't have; it was written by a newer build."
    )]
    NewerBuild { version: String },
}

/// The ordered OSS set, returning typed schema refusals for Hosts to present.
#[derive(Clone, Copy, Debug, Default)]
pub struct OssMigrator;

#[async_trait::async_trait]
impl MigrationSet for OssMigrator {
    fn history_table(&self) -> DynIden {
        OssMigrationSet::migration_table_name()
    }

    fn protected_tables(&self) -> &'static [&'static str] {
        OSS_TABLES
    }

    async fn apply(&self, database: &DatabaseTransaction) -> Result<()> {
        reject_unknown_versions(database).await?;
        reject_earlier_schema(database).await?;
        OssMigrationSet::up(database, None).await?;
        Ok(())
    }
}

// Databases that hold this name have text checks below the ceilings.
const EARLIER_TENANCY: &str = "m20261201_01_create_tenancy";

struct OssMigrationSet;

#[async_trait::async_trait]
impl MigratorTrait for OssMigrationSet {
    fn migration_table_name() -> DynIden {
        Alias::new("lorebay_migration").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations: Vec<_> = [
            lorebay_core::migrations(),
            lorebay_storage::migrations(),
            lorebay_http::migrations(),
            lorebay_jobs::migrations(),
            lorebay_live::migrations(),
            lorebay_notifications::migrations(),
            lorebay_audit::migrations(),
            lorebay_auth::migrations(),
            crate::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        // A crate's files aren't adjacent in the order, so the file names set it.
        migrations.sort_by(|left, right| left.name().cmp(right.name()));
        migrations
    }
}

async fn reject_unknown_versions(database: &DatabaseTransaction) -> Result<()> {
    if !SchemaManager::new(database)
        .has_table("lorebay_migration")
        .await?
    {
        return Ok(());
    }
    let known: BTreeSet<_> = OssMigrationSet::migrations()
        .into_iter()
        .map(|migration| migration.name().to_owned())
        .collect();
    let rows = database
        .query_all(
            Query::select()
                .column(Alias::new("version"))
                .from(OssMigrationSet::migration_table_name())
                .order_by(Alias::new("version"), Order::Asc),
        )
        .await?;
    let versions = rows
        .iter()
        .map(|row| row.try_get_by_index(0))
        .collect::<Result<Vec<String>, _>>()?;
    if versions.iter().any(|version| version == EARLIER_TENANCY) {
        return Err(MigrationRefusal::EarlierSchema.into());
    }
    if let Some(version) = versions
        .into_iter()
        .find(|version| !known.contains(version))
    {
        return Err(MigrationRefusal::NewerBuild { version }.into());
    }
    Ok(())
}

async fn reject_earlier_schema(database: &DatabaseTransaction) -> Result<()> {
    let manager = SchemaManager::new(database);
    if manager.has_table("space_migration").await?
        || manager.has_table("seaql_migrations").await?
        || manager.has_table("space_artifact").await?
        || (manager.has_table("lorebay_migration").await?
            && !manager.has_table("space_tenant").await?)
    {
        return Err(MigrationRefusal::EarlierSchema.into());
    }
    Ok(())
}
