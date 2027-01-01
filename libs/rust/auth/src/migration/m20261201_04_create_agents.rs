use lorebay_types::INDEXED_LINE_CEILING;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, blob, blob_null, boolean, boolean_null, json_binary_null, text, text_null,
    text_uniq, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null, uuid_uniq,
};

use super::identifiers::*;
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(oauth_client()).await?;
        manager.create_table(agent()).await?;
        manager.create_table(agent_sign_in()).await?;
        manager.create_table(agent_sign_in_agent()).await?;
        manager.create_table(agent_session()).await?;
        manager.create_table(space_agent_delivery()).await?;
        manager.create_table(hand_off()).await?;
        manager.create_table(oauth_code()).await?;
        manager.create_table(refresh_token_history()).await?;
        manager.create_table(token_signing_key()).await?;
        manager
            .create_index(
                Index::create()
                    .name("token_signing_key_singleton_key")
                    .table(TokenSigningKey::Table)
                    .col(TokenSigningKey::Singleton)
                    .unique()
                    .and_where(Expr::col(TokenSigningKey::ExpiresAt).is_null())
                    .to_owned(),
            )
            .await?;
        for definition in agent_indexes() {
            manager.create_index(definition).await?;
        }
        manager
            .create_index(index(
                "space_agent_delivery_tenant_id_space_id_idx",
                SpaceAgentDelivery::Table,
                [SpaceAgentDelivery::TenantId, SpaceAgentDelivery::SpaceId],
            ))
            .await?;
        Ok(())
    }
}

fn agent_indexes() -> [IndexCreateStatement; 12] {
    [
        hand_off_account_index(),
        index(
            "hand_off_tenant_id_agent_sign_in_id_idx",
            HandOff::Table,
            [HandOff::TenantId, HandOff::AgentSignInId],
        ),
        agent_sign_in_agent_index(),
        index(
            "agent_sign_in_account_tenant_id_idx",
            AgentSignIn::Table,
            [
                AgentSignIn::AccountId,
                AgentSignIn::TenantId,
                AgentSignIn::Id,
            ],
        ),
        index(
            "agent_sign_in_ended_at_idx",
            AgentSignIn::Table,
            [AgentSignIn::EndedAt],
        ),
        index(
            "agent_sign_in_tenant_id_space_id_idx",
            AgentSignIn::Table,
            [AgentSignIn::TenantId, AgentSignIn::SpaceId],
        ),
        index(
            "oauth_code_oauth_client_id_idx",
            OauthCode::Table,
            [OauthCode::OauthClientId],
        ),
        index(
            "refresh_token_history_agent",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::AgentSignInId],
        ),
        index(
            "refresh_token_history_sign_in",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::PersonSignInId],
        ),
        index(
            "refresh_token_history_session_id_idx",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::SessionId],
        ),
        index(
            "refresh_token_history_expiry",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::ExpiresAt],
        ),
        index(
            "refresh_token_history_rotated_at_idx",
            RefreshTokenHistory::Table,
            [RefreshTokenHistory::RotatedAt],
        ),
    ]
}

fn hand_off_account_index() -> IndexCreateStatement {
    index(
        "hand_off_account_id_idx",
        HandOff::Table,
        [HandOff::AccountId],
    )
}

fn agent_sign_in_agent_index() -> IndexCreateStatement {
    index(
        "agent_sign_in_agent_tenant_id_agent_id_idx",
        AgentSignInAgent::Table,
        [AgentSignInAgent::TenantId, AgentSignInAgent::AgentId],
    )
}

fn oauth_client() -> TableCreateStatement {
    Table::create()
        .table(OauthClient::Table)
        .col(uuid(OauthClient::Id).primary_key())
        .col(uuid_uniq(OauthClient::ClientId))
        .col(text(OauthClient::ClientName))
        .col(text(OauthClient::Metadata))
        .col(timestamp_with_time_zone(OauthClient::CreatedAt))
        .col(timestamp_with_time_zone_null(
            OauthClient::FirstAuthorizedAt,
        ))
        .col(text_null(OauthClient::MetadataUrl).unique_key())
        .check((
            "oauth_client_metadata_url_check",
            Expr::col(OauthClient::MetadataUrl)
                .is_null()
                .or(length(OauthClient::MetadataUrl).lte(2048)),
        ))
        .col(timestamp_with_time_zone_null(
            OauthClient::MetadataFetchedAt,
        ))
        .col(text_null(OauthClient::MetadataRefusal))
        .check((
            "oauth_client_metadata_refusal_check",
            Expr::col(OauthClient::MetadataRefusal).is_in([
                "client_id_mismatch",
                "invalid_document",
                "response",
                "too_large",
            ]),
        ))
        .to_owned()
}

fn agent_sign_in() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(AgentSignIn::Table)
        .col(uuid(AgentSignIn::Id).primary_key())
        .col(uuid(AgentSignIn::AccountId))
        .col(uuid(AgentSignIn::TenantId))
        .col(uuid(AgentSignIn::OauthClientId))
        .col(text_null(AgentSignIn::RedirectUri))
        .col(uuid(AgentSignIn::SponsorPersonId))
        .col(text(AgentSignIn::Kind))
        .check((
            "agent_sign_in_kind_check",
            Expr::col(AgentSignIn::Kind).is_in(["tool", "unattended_run"]),
        ))
        .col(uuid_null(AgentSignIn::SpaceId))
        .col(timestamp_with_time_zone_null(AgentSignIn::FirstUsedAt))
        .col(timestamp_with_time_zone_null(AgentSignIn::LastUsedAt))
        .col(timestamp_with_time_zone_null(AgentSignIn::UnusedNotifiedAt))
        .col(boolean(AgentSignIn::PluginOfferPending).default(false))
        .col(timestamp_with_time_zone_null(AgentSignIn::EndedAt))
        .col(text_null(AgentSignIn::EndReason))
        .col(uuid_null(AgentSignIn::EndActorId))
        .check(("agent_sign_in_ending_check", agent_sign_in_ending()))
        .col(text(AgentSignIn::ToolName))
        .col(text_null(AgentSignIn::ToolCode))
        .col(text_null(AgentSignIn::SoftwareVersion))
        .col(text_null(AgentSignIn::VendorCode))
        .col(text(AgentSignIn::VendorName))
        .col(text(AgentSignIn::VendorStrength))
        .check((
            "agent_sign_in_vendor_strength_check",
            Expr::col(AgentSignIn::VendorStrength).is_in([
                "verified",
                "declared",
                "self_described",
            ]),
        ))
        .col(boolean(AgentSignIn::Posts))
        .col(text_null(AgentSignIn::PostsSource))
        .check((
            "agent_sign_in_posts_source_check",
            Expr::col(AgentSignIn::PostsSource).is_in(["person", "tool"]),
        ))
        .col(text_null(AgentSignIn::RefreshTokenHash).unique_key())
        .col(timestamp_with_time_zone_null(AgentSignIn::RefreshExpiresAt))
        .col(text_null(AgentSignIn::RunCodeHash).unique_key())
        .col(timestamp_with_time_zone_null(AgentSignIn::RunCodeExpiresAt))
        .check(("agent_sign_in_credential_check", agent_sign_in_credential()))
        .col(text_null(AgentSignIn::RenewalTokenHash))
        .col(big_integer(AgentSignIn::RenewalTokenGeneration).default(0))
        .col(timestamp_with_time_zone(AgentSignIn::CreatedAt));
    add_agent_sign_in_foreign_keys(&mut table);
    table
}

fn add_agent_sign_in_foreign_keys(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("agent_sign_in_tenant_id_id_key")
                .unique()
                .col(AgentSignIn::TenantId)
                .col(AgentSignIn::Id),
        )
        .index(
            Index::create()
                .name("agent_sign_in_renewal_token_hash_key")
                .unique()
                .col(AgentSignIn::RenewalTokenHash),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_tenant_id_sponsor_person_id_fkey")
                .from(
                    AgentSignIn::Table,
                    (AgentSignIn::TenantId, AgentSignIn::SponsorPersonId),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_tenant_id_end_actor_id_fkey")
                .from(
                    AgentSignIn::Table,
                    (AgentSignIn::TenantId, AgentSignIn::EndActorId),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_tenant_id_space_id_fkey")
                .from(
                    AgentSignIn::Table,
                    (AgentSignIn::TenantId, AgentSignIn::SpaceId),
                )
                .to(Space::Table, (Space::TenantId, Space::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_oauth_client_id_fkey")
                .from(AgentSignIn::Table, AgentSignIn::OauthClientId)
                .to(OauthClient::Table, OauthClient::Id),
        );
}

/// Tool sign-ins keep the checked redirect address; unattended runs have none.
fn agent_sign_in_redirect_uri() -> Cond {
    Cond::any()
        .add(
            Expr::col(AgentSignIn::Kind)
                .eq("tool")
                .and(Expr::col(AgentSignIn::RedirectUri).is_not_null()),
        )
        .add(
            Expr::col(AgentSignIn::Kind)
                .eq("unattended_run")
                .and(Expr::col(AgentSignIn::RedirectUri).is_null()),
        )
}

/// A waiting unattended run holds its one-time code; every other row holds a refresh credential.
/// Tool sign-ins keep the checked redirect address; unattended runs have none.
fn agent_sign_in_credential() -> Cond {
    let holds = |column| Expr::col(column).is_not_null();
    let lacks = |column| Expr::col(column).is_null();
    let run = || Expr::col(AgentSignIn::Kind).eq("unattended_run");
    Cond::all()
        .add(
            Cond::any()
                .add(
                    Cond::all()
                        .add(holds(AgentSignIn::RefreshTokenHash))
                        .add(holds(AgentSignIn::RefreshExpiresAt))
                        .add(lacks(AgentSignIn::RunCodeHash))
                        .add(lacks(AgentSignIn::RunCodeExpiresAt)),
                )
                .add(
                    Cond::all()
                        .add(lacks(AgentSignIn::RefreshTokenHash))
                        .add(lacks(AgentSignIn::RefreshExpiresAt))
                        .add(holds(AgentSignIn::RunCodeHash))
                        .add(holds(AgentSignIn::RunCodeExpiresAt))
                        .add(run()),
                ),
        )
        .add(Cond::any().add(lacks(AgentSignIn::SpaceId)).add(run()))
        .add(agent_sign_in_redirect_uri())
}

fn agent_sign_in_ending() -> Cond {
    Cond::any()
        .add(
            Expr::col(AgentSignIn::EndedAt)
                .is_null()
                .and(Expr::col(AgentSignIn::EndReason).is_null())
                .and(Expr::col(AgentSignIn::EndActorId).is_null()),
        )
        .add(
            Expr::col(AgentSignIn::EndedAt)
                .is_not_null()
                .and(Expr::col(AgentSignIn::EndReason).is_not_null())
                .and(Expr::col(AgentSignIn::EndReason).is_in([
                    "account_deleted",
                    "agent_disconnected",
                    "code_replayed",
                    "disconnected",
                    "left",
                    "refresh_reused",
                    "removed",
                    "restored",
                    "unused",
                ])),
        )
}

fn oauth_code() -> TableCreateStatement {
    Table::create()
        .table(OauthCode::Table)
        .col(uuid(OauthCode::Id).primary_key())
        .col(text_uniq(OauthCode::CodeHash))
        .col(uuid(OauthCode::AccountId))
        .col(uuid(OauthCode::TenantId))
        .col(uuid(OauthCode::OauthClientId))
        .col(text(OauthCode::RedirectUri))
        .col(text(OauthCode::CodeChallenge))
        .col(boolean_null(OauthCode::Posts))
        .col(text_null(OauthCode::PostsSource))
        .check((
            "oauth_code_posts_source_check",
            Expr::col(OauthCode::PostsSource).is_in(["person", "tool"]),
        ))
        .col(timestamp_with_time_zone(OauthCode::CreatedAt))
        .col(timestamp_with_time_zone(OauthCode::ExpiresAt))
        .col(timestamp_with_time_zone_null(OauthCode::ExchangedAt))
        .col(uuid_null(OauthCode::AgentSignInId))
        .foreign_key(
            ForeignKey::create()
                .name("oauth_code_tenant_id_agent_sign_in_id_fkey")
                .from(
                    OauthCode::Table,
                    (OauthCode::TenantId, OauthCode::AgentSignInId),
                )
                .to(AgentSignIn::Table, (AgentSignIn::TenantId, AgentSignIn::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("oauth_code_account_id_fkey")
                .from(OauthCode::Table, OauthCode::AccountId)
                .to(Account::Table, Account::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("oauth_code_tenant_id_fkey")
                .from(OauthCode::Table, OauthCode::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("oauth_code_oauth_client_id_fkey")
                .from(OauthCode::Table, OauthCode::OauthClientId)
                .to(OauthClient::Table, OauthClient::Id),
        )
        .to_owned()
}

fn refresh_token_history() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(RefreshTokenHistory::Table)
        .col(uuid(RefreshTokenHistory::Id).primary_key())
        .col(text_uniq(RefreshTokenHistory::TokenHash))
        .col(uuid_null(RefreshTokenHistory::AgentSignInId))
        .col(uuid_null(RefreshTokenHistory::PersonSignInId))
        .col(uuid_null(RefreshTokenHistory::SessionId))
        .col(timestamp_with_time_zone(RefreshTokenHistory::ExpiresAt))
        .col(timestamp_with_time_zone(RefreshTokenHistory::RotatedAt))
        .col(blob_null(RefreshTokenHistory::EncryptedSuccessor))
        .check((
            "refresh_token_history_owner_check",
            only_one_owner(
                RefreshTokenHistory::AgentSignInId,
                RefreshTokenHistory::PersonSignInId,
                RefreshTokenHistory::SessionId,
            )
            .or(only_one_owner(
                RefreshTokenHistory::PersonSignInId,
                RefreshTokenHistory::AgentSignInId,
                RefreshTokenHistory::SessionId,
            ))
            .or(only_one_owner(
                RefreshTokenHistory::SessionId,
                RefreshTokenHistory::AgentSignInId,
                RefreshTokenHistory::PersonSignInId,
            )),
        ));
    for (owner, target) in [
        (
            RefreshTokenHistory::AgentSignInId,
            AgentSignIn::Table.into_iden(),
        ),
        (
            RefreshTokenHistory::PersonSignInId,
            PersonSignIn::Table.into_iden(),
        ),
    ] {
        table.foreign_key(
            ForeignKey::create()
                .from(RefreshTokenHistory::Table, owner)
                .to(target, Alias::new("id"))
                .on_delete(ForeignKeyAction::Cascade),
        );
    }
    table.foreign_key(
        ForeignKey::create()
            .name("refresh_token_history_session_id_fkey")
            .from(RefreshTokenHistory::Table, RefreshTokenHistory::SessionId)
            .to(Session::Table, Session::Id)
            .on_delete(ForeignKeyAction::NoAction),
    );
    table
}

fn only_one_owner(
    present: RefreshTokenHistory,
    first_absent: RefreshTokenHistory,
    second_absent: RefreshTokenHistory,
) -> Expr {
    Expr::col(present)
        .is_not_null()
        .and(Expr::col(first_absent).is_null())
        .and(Expr::col(second_absent).is_null())
}

fn token_signing_key() -> TableCreateStatement {
    Table::create()
        .table(TokenSigningKey::Table)
        .col(uuid(TokenSigningKey::Id))
        .col(boolean(TokenSigningKey::Singleton))
        .col(uuid(TokenSigningKey::MasterKeyId))
        .col(blob(TokenSigningKey::WrappedKey))
        .col(timestamp_with_time_zone(TokenSigningKey::CreatedAt))
        .col(timestamp_with_time_zone_null(TokenSigningKey::ExpiresAt))
        .primary_key(
            Index::create()
                .name("token_signing_key_pkey")
                .col(TokenSigningKey::Id),
        )
        .check((
            "token_signing_key_singleton_check",
            Expr::col(TokenSigningKey::Singleton).eq(true),
        ))
        .to_owned()
}

fn agent() -> TableCreateStatement {
    Table::create()
        .table(Agent::Table)
        .col(uuid(Agent::Id).primary_key())
        .col(uuid(Agent::TenantId))
        .col(uuid(Agent::AccountId))
        .col(uuid(Agent::SponsorPersonId))
        .col(text(Agent::Name))
        .col(text(Agent::NameKey))
        .col(text_null(Agent::RefusalCode))
        .col(json_binary_null(Agent::RefusalValues))
        .col(text_null(Agent::VendorCode))
        .col(text(Agent::VendorName))
        .col(timestamp_with_time_zone_null(Agent::DisconnectedAt))
        .col(uuid_null(Agent::DisconnectedBy))
        .col(text_null(Agent::DisconnectCause))
        .check(("agent_disconnect_check", agent_disconnect()))
        .col(timestamp_with_time_zone(Agent::CreatedAt))
        .col(timestamp_with_time_zone(Agent::UpdatedAt))
        .index(
            Index::create()
                .name("agent_tenant_id_id_key")
                .unique()
                .col(Agent::TenantId)
                .col(Agent::Id),
        )
        .index(
            Index::create()
                .name("agent_tenant_id_sponsor_person_id_name_key_key")
                .unique()
                .col(Agent::TenantId)
                .col(Agent::SponsorPersonId)
                .col(Agent::NameKey),
        )
        .check((
            "agent_name_check",
            length(Agent::Name).between(1, INDEXED_LINE_CEILING),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("agent_tenant_id_sponsor_person_id_fkey")
                .from(Agent::Table, (Agent::TenantId, Agent::SponsorPersonId))
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_tenant_id_disconnected_by_fkey")
                .from(Agent::Table, (Agent::TenantId, Agent::DisconnectedBy))
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn agent_disconnect() -> Cond {
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(Agent::DisconnectedAt).is_null())
                .add(Expr::col(Agent::DisconnectedBy).is_null())
                .add(Expr::col(Agent::DisconnectCause).is_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(Agent::DisconnectedAt).is_not_null())
                .add(Expr::col(Agent::DisconnectCause).is_not_null())
                .add(Expr::col(Agent::DisconnectCause).is_in([
                    "disconnected",
                    "removed",
                    "left",
                    "account_deleted",
                ])),
        )
}

fn agent_sign_in_agent() -> TableCreateStatement {
    Table::create()
        .table(AgentSignInAgent::Table)
        .col(uuid(AgentSignInAgent::Id).primary_key())
        .col(uuid(AgentSignInAgent::TenantId))
        .col(uuid(AgentSignInAgent::AgentSignInId))
        .col(uuid(AgentSignInAgent::AgentId))
        .col(timestamp_with_time_zone(AgentSignInAgent::ConfirmedAt))
        .col(timestamp_with_time_zone_null(AgentSignInAgent::EndedAt))
        .col(uuid_null(AgentSignInAgent::EndedBy))
        .check((
            "agent_sign_in_agent_ended_by_check",
            Expr::col(AgentSignInAgent::EndedAt)
                .is_not_null()
                .or(Expr::col(AgentSignInAgent::EndedBy).is_null()),
        ))
        .col(timestamp_with_time_zone(AgentSignInAgent::CreatedAt))
        .col(timestamp_with_time_zone(AgentSignInAgent::UpdatedAt))
        .index(
            Index::create()
                .name("agent_sign_in_agent_tenant_id_agent_sign_in_id_agent_id_key")
                .unique()
                .col(AgentSignInAgent::TenantId)
                .col(AgentSignInAgent::AgentSignInId)
                .col(AgentSignInAgent::AgentId),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_agent_tenant_id_agent_sign_in_id_fkey")
                .from(
                    AgentSignInAgent::Table,
                    (AgentSignInAgent::TenantId, AgentSignInAgent::AgentSignInId),
                )
                .to(AgentSignIn::Table, (AgentSignIn::TenantId, AgentSignIn::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_agent_tenant_id_agent_id_fkey")
                .from(
                    AgentSignInAgent::Table,
                    (AgentSignInAgent::TenantId, AgentSignInAgent::AgentId),
                )
                .to(Agent::Table, (Agent::TenantId, Agent::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_sign_in_agent_tenant_id_ended_by_fkey")
                .from(
                    AgentSignInAgent::Table,
                    (AgentSignInAgent::TenantId, AgentSignInAgent::EndedBy),
                )
                .to(SpacePerson::Table, (SpacePerson::TenantId, SpacePerson::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn agent_session() -> TableCreateStatement {
    Table::create()
        .table(AgentSession::Table)
        .col(uuid(AgentSession::Id).primary_key())
        .col(uuid(AgentSession::TenantId))
        .col(uuid(AgentSession::AgentSignInId))
        .col(text(AgentSession::SessionKey))
        .check((
            "agent_session_session_key_check",
            length(AgentSession::SessionKey).lte(256),
        ))
        .col(uuid(AgentSession::AgentId))
        .col(timestamp_with_time_zone(AgentSession::UpdatedAt))
        .col(timestamp_with_time_zone(AgentSession::CreatedAt))
        .index(
            Index::create()
                .name("agent_session_tenant_id_agent_sign_in_id_session_key_key")
                .unique()
                .col(AgentSession::TenantId)
                .col(AgentSession::AgentSignInId)
                .col(AgentSession::SessionKey),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_session_tenant_id_agent_sign_in_id_fkey")
                .from(
                    AgentSession::Table,
                    (AgentSession::TenantId, AgentSession::AgentSignInId),
                )
                .to(AgentSignIn::Table, (AgentSignIn::TenantId, AgentSignIn::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_session_tenant_id_agent_id_fkey")
                .from(
                    AgentSession::Table,
                    (AgentSession::TenantId, AgentSession::AgentId),
                )
                .to(Agent::Table, (Agent::TenantId, Agent::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn space_agent_delivery() -> TableCreateStatement {
    Table::create()
        .table(SpaceAgentDelivery::Table)
        .col(uuid(SpaceAgentDelivery::Id).primary_key())
        .col(uuid(SpaceAgentDelivery::TenantId))
        .col(uuid(SpaceAgentDelivery::AgentSignInId))
        .col(uuid(SpaceAgentDelivery::AgentId))
        .col(text(SpaceAgentDelivery::SessionKey))
        .check((
            "space_agent_delivery_session_key_check",
            length(SpaceAgentDelivery::SessionKey).lte(258),
        ))
        .col(uuid(SpaceAgentDelivery::SpaceId))
        .col(uuid(SpaceAgentDelivery::AgentAdmission))
        .col(timestamp_with_time_zone(SpaceAgentDelivery::CreatedAt))
        .col(timestamp_with_time_zone(SpaceAgentDelivery::UpdatedAt))
        .index(
            Index::create()
                .name("space_agent_delivery_tenant_sign_in_agent_session_key")
                .unique()
                .col(SpaceAgentDelivery::TenantId)
                .col(SpaceAgentDelivery::AgentSignInId)
                .col(SpaceAgentDelivery::AgentId)
                .col(SpaceAgentDelivery::SessionKey),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_agent_delivery_tenant_sign_in_agent_fkey")
                .from(
                    SpaceAgentDelivery::Table,
                    (
                        SpaceAgentDelivery::TenantId,
                        SpaceAgentDelivery::AgentSignInId,
                        SpaceAgentDelivery::AgentId,
                    ),
                )
                .to(
                    AgentSignInAgent::Table,
                    (
                        AgentSignInAgent::TenantId,
                        AgentSignInAgent::AgentSignInId,
                        AgentSignInAgent::AgentId,
                    ),
                )
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_agent_delivery_tenant_id_space_id_fkey")
                .from(
                    SpaceAgentDelivery::Table,
                    (SpaceAgentDelivery::TenantId, SpaceAgentDelivery::SpaceId),
                )
                .to(Space::Table, (Space::TenantId, Space::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn hand_off() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(HandOff::Table)
        .col(uuid(HandOff::Id).primary_key())
        .col(text_uniq(HandOff::Token))
        .col(uuid_null(HandOff::TenantId))
        .col(uuid(HandOff::AccountId))
        .col(uuid_null(HandOff::AgentSignInId))
        .col(uuid_null(HandOff::AgentId))
        .col(uuid_null(HandOff::SpaceId))
        .col(text_null(HandOff::JoinCode))
        .check(("hand_off_space_join_code_check", hand_off_space_join_code()))
        .col(text_null(HandOff::Name))
        .check((
            "hand_off_name_check",
            Expr::col(HandOff::Name)
                .is_null()
                .or(length(HandOff::Name).between(1, INDEXED_LINE_CEILING)),
        ))
        .col(text(HandOff::Kind))
        .col(text(HandOff::Decision))
        .col(text_null(HandOff::Answer))
        .col(timestamp_with_time_zone(HandOff::CreatedAt))
        .col(timestamp_with_time_zone(HandOff::ExpiresAt))
        .col(timestamp_with_time_zone_null(HandOff::TakenAt))
        .col(timestamp_with_time_zone(HandOff::UpdatedAt))
        .check(("hand_off_kind_check", hand_off_kind()))
        .check((
            "hand_off_answer_check",
            Expr::col(HandOff::Answer).is_in(["connect", "cancel"]),
        ));
    add_hand_off_foreign_keys(&mut table);
    table
}

fn hand_off_kind() -> Cond {
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(HandOff::Kind).eq("consent"))
                .add(Expr::col(HandOff::Decision).is_in(["second_agent", "second_sign_in"]))
                .add(Expr::col(HandOff::TenantId).is_not_null())
                .add(Expr::col(HandOff::AgentSignInId).is_not_null())
                .add(Expr::col(HandOff::Name).is_not_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(HandOff::Kind).eq("step_up"))
                .add(Expr::col(HandOff::Decision).is_in(["delete_account"]))
                .add(Expr::col(HandOff::TenantId).is_null())
                .add(Expr::col(HandOff::AgentSignInId).is_null())
                .add(Expr::col(HandOff::AgentId).is_null())
                .add(Expr::col(HandOff::SpaceId).is_null())
                .add(Expr::col(HandOff::JoinCode).is_null())
                .add(Expr::col(HandOff::Name).is_null())
                .add(Expr::col(HandOff::Answer).is_null()),
        )
}

fn add_hand_off_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(
            ForeignKey::create()
                .name("hand_off_tenant_id_agent_sign_in_id_fkey")
                .from(HandOff::Table, (HandOff::TenantId, HandOff::AgentSignInId))
                .to(AgentSignIn::Table, (AgentSignIn::TenantId, AgentSignIn::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("hand_off_tenant_id_agent_id_fkey")
                .from(HandOff::Table, (HandOff::TenantId, HandOff::AgentId))
                .to(Agent::Table, (Agent::TenantId, Agent::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(
            ForeignKey::create()
                .name("hand_off_tenant_id_space_id_fkey")
                .from(HandOff::Table, (HandOff::TenantId, HandOff::SpaceId))
                .to(Space::Table, (Space::TenantId, Space::Id))
                .on_delete(ForeignKeyAction::NoAction),
        );
}

fn hand_off_space_join_code() -> Cond {
    Cond::any()
        .add(
            Expr::col(HandOff::SpaceId)
                .is_null()
                .and(Expr::col(HandOff::JoinCode).is_null()),
        )
        .add(
            Expr::col(HandOff::SpaceId)
                .is_not_null()
                .and(Expr::col(HandOff::JoinCode).is_not_null()),
        )
}
