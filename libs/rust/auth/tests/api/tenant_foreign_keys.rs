use std::fmt::Debug;

use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use lorebay_core::{NewSpace, create_space_as_owner};
use lorebay_database::Database;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, ExecResult, SqlErr, StatementBuilder};
use uuid::Uuid;

use super::helpers::{AuthHarness, cli_sign_in, future_org_id, past_org_id, token, with_database};
use super::tokens::token_caller;

#[derive(DeriveIden)]
enum Agent {
    AccountId,
    CreatedAt,
    DisconnectCause,
    DisconnectedAt,
    DisconnectedBy,
    Id,
    Name,
    NameKey,
    RefusalCode,
    RefusalDetail,
    SponsorPersonId,
    Table,
    TenantId,
    UpdatedAt,
    VendorCode,
    VendorName,
}

#[derive(DeriveIden)]
enum AgentSession {
    AgentId,
    AgentSignInId,
    CreatedAt,
    Id,
    SessionKey,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceAgentDelivery {
    AgentAdmission,
    AgentId,
    AgentSignInId,
    CreatedAt,
    Id,
    SessionKey,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum AgentSignIn {
    AccountId,
    CreatedAt,
    EndActorId,
    EndReason,
    EndedAt,
    FirstUsedAt,
    Id,
    Kind,
    LastRefusedName,
    LastUsedAt,
    OauthClientId,
    Posts,
    PostsSource,
    RedirectUri,
    RefreshExpiresAt,
    RefreshTokenHash,
    SoftwareVersion,
    SponsorPersonId,
    Table,
    TenantId,
    ToolCode,
    ToolName,
    UnusedNotifiedAt,
    VendorCode,
    VendorName,
    VendorStrength,
}

#[derive(DeriveIden)]
enum AgentSignInAgent {
    AgentId,
    AgentSignInId,
    ConfirmedAt,
    CreatedAt,
    EndedAt,
    EndedBy,
    Id,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum ConsentHandOff {
    AccountId,
    AgentId,
    AgentSignInId,
    CreatedAt,
    Decision,
    ExpiresAt,
    Id,
    JoinCode,
    Kind,
    Name,
    SpaceId,
    Table,
    TakenAt,
    TenantId,
    Token,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum OauthClient {
    ClientId,
    ClientName,
    CreatedAt,
    FirstAuthorizedAt,
    Id,
    Metadata,
    Table,
}

#[derive(DeriveIden)]
enum OauthCode {
    AccountId,
    AgentSignInId,
    CodeChallenge,
    CodeHash,
    CreatedAt,
    ExchangedAt,
    ExpiresAt,
    Id,
    OauthClientId,
    Posts,
    PostsSource,
    RedirectUri,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum PersonSignIn {
    AccountId,
    CreatedAt,
    DeviceName,
    EndReason,
    EndedAt,
    ExpiresAt,
    Id,
    LastUsedAt,
    PersonId,
    RefreshTokenHash,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SetupLink {
    CodeHash,
    CreatedAt,
    Email,
    EmailKey,
    ExpiresAt,
    Id,
    IssuedBy,
    Revision,
    Role,
    Table,
    TenantId,
    UpdatedAt,
    UsedAt,
}

struct Fixtures {
    account_a: Uuid,
    account_b: Uuid,
    agent_a: Uuid,
    agent_b: Uuid,
    later: DateTime<FixedOffset>,
    now: DateTime<FixedOffset>,
    oauth_client_id: Uuid,
    org_a: Uuid,
    org_b: Uuid,
    person_a: Uuid,
    person_b: Uuid,
    sign_in_a: Uuid,
    sign_in_b: Uuid,
    space_a: Uuid,
    space_b: Uuid,
}

#[tokio::test]
async fn auth_composite_foreign_keys_refuse_cross_tenant_links() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let ctx = seed_fixtures(&harness).await?;
        let database = &db.database;

        verify_person_sign_in(database, &ctx).await?;
        verify_agent(database, &ctx).await?;
        verify_agent_sign_in(database, &ctx).await?;
        verify_agent_sign_in_agent(database, &ctx).await?;
        verify_agent_session(database, &ctx).await?;
        verify_space_agent_delivery(database, &ctx).await?;
        verify_consent_hand_off(database, &ctx).await?;
        verify_oauth_code(database, &ctx).await?;
        verify_setup_link(database, &ctx).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn update_saves_agent_name_and_key_at_indexed_line_ceiling() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let ctx = seed_fixtures(&harness).await?;
        let owner = (ctx.org_a, ctx.account_a, ctx.person_a);
        insert_agent(&db.database, ctx.agent_a, owner, None, &ctx).await?;
        let name = random_four_byte_text(500)?;

        let values = [
            (Agent::Name, name.as_str().into()),
            (Agent::NameKey, name.to_lowercase().into()),
        ];
        let statement = Query::update()
            .table(Agent::Table)
            .values(values)
            .and_where(Expr::col(Agent::Id).eq(ctx.agent_a))
            .to_owned();
        let saved = exec_write(&db.database, &statement).await?;

        assert_eq!(saved.rows_affected(), 1);
        Ok(())
    })
    .await
}

fn random_four_byte_text(length: usize) -> Result<String> {
    let mut bytes = vec![0; length * 2];
    getrandom::fill(&mut bytes)?;
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| 0x1_0000 + u32::from(u16::from_le_bytes(pair)))
        .map(|code| char::from_u32(code).context("not a character"))
        .collect()
}

async fn seed_fixtures(harness: &AuthHarness) -> Result<Fixtures> {
    let (org_a, org_b) = (past_org_id(1), future_org_id(1));
    harness.create_org(org_a, "org-a").await?;
    harness.create_org(org_b, "org-b").await?;
    let (auth_a, _) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
    let (auth_b, _) = harness.apply_org(org_b, "org-b", &["bob"]).await?;

    let alice_cli = cli_sign_in(&auth_a, "alice").await?;
    let bob_cli = cli_sign_in(&auth_b, "bob").await?;
    let caller_a = token_caller(&auth_a, token(&alice_cli)?, "org-a").await?;
    let caller_b = token_caller(&auth_b, token(&bob_cli)?, "org-b").await?;
    let space_a =
        create_space_as_owner(&auth_a.library, &caller_a, NewSpace::new("A".into(), None)?)
            .await?
            .id
            .parse()?;
    let space_b =
        create_space_as_owner(&auth_b.library, &caller_b, NewSpace::new("B".into(), None)?)
            .await?
            .id
            .parse()?;

    let now = Utc::now().fixed_offset();
    let oauth_client_id = insert_oauth_client(&harness.state.database, now).await?;

    Ok(Fixtures {
        account_a: caller_a
            .account_id
            .context("missing alice account")?
            .parse()?,
        account_b: caller_b
            .account_id
            .context("missing bob account")?
            .parse()?,
        agent_a: Uuid::now_v7(),
        agent_b: Uuid::now_v7(),
        later: now + TimeDelta::hours(1),
        now,
        oauth_client_id,
        org_a,
        org_b,
        person_a: caller_a.person_id.parse()?,
        person_b: caller_b.person_id.parse()?,
        sign_in_a: Uuid::now_v7(),
        sign_in_b: Uuid::now_v7(),
        space_a,
        space_b,
    })
}

async fn insert_oauth_client(db: &Database, now: DateTime<FixedOffset>) -> Result<Uuid> {
    let oauth_client_id = Uuid::now_v7();
    exec_write(
        db,
        &Query::insert()
            .into_table(OauthClient::Table)
            .columns([
                OauthClient::Id,
                OauthClient::ClientId,
                OauthClient::ClientName,
                OauthClient::Metadata,
                OauthClient::CreatedAt,
                OauthClient::FirstAuthorizedAt,
            ])
            .values_panic([
                oauth_client_id.into(),
                Uuid::now_v7().into(),
                "test-client".into(),
                "{}".into(),
                now.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
            ])
            .to_owned(),
    )
    .await?;
    Ok(oauth_client_id)
}

async fn verify_person_sign_in(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_person_sign_in(
            db,
            Uuid::now_v7(),
            (ctx.account_b, ctx.org_a, ctx.person_b),
            ctx,
        )
        .await,
        "person_sign_in cross-tenant insert",
    );
    let valid_id = Uuid::now_v7();
    insert_person_sign_in(db, valid_id, (ctx.account_a, ctx.org_a, ctx.person_a), ctx).await?;
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(PersonSignIn::Table)
                .value(PersonSignIn::PersonId, ctx.person_b)
                .and_where(Expr::col(PersonSignIn::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "person_sign_in cross-tenant person_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(PersonSignIn::Table)
                .value(PersonSignIn::TenantId, ctx.org_b)
                .and_where(Expr::col(PersonSignIn::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "person_sign_in cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_agent(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_agent(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.account_a, ctx.person_b),
            None,
            ctx,
        )
        .await,
        "agent cross-tenant sponsor insert",
    );
    assert_fk_error(
        insert_agent(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.account_a, ctx.person_a),
            Some(ctx.person_b),
            ctx,
        )
        .await,
        "agent cross-tenant disconnected_by insert",
    );
    insert_agent(
        db,
        ctx.agent_a,
        (ctx.org_a, ctx.account_a, ctx.person_a),
        None,
        ctx,
    )
    .await?;
    insert_agent(
        db,
        ctx.agent_b,
        (ctx.org_b, ctx.account_b, ctx.person_b),
        None,
        ctx,
    )
    .await?;
    insert_agent(
        db,
        Uuid::now_v7(),
        (ctx.org_a, ctx.account_a, ctx.person_a),
        Some(ctx.person_a),
        ctx,
    )
    .await?;
    verify_agent_updates(db, ctx).await
}

async fn verify_agent_updates(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(Agent::Table)
                .value(Agent::SponsorPersonId, ctx.person_b)
                .and_where(Expr::col(Agent::Id).eq(ctx.agent_a))
                .to_owned(),
        )
        .await,
        "agent cross-tenant sponsor update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(Agent::Table)
                .value(Agent::DisconnectedAt, ctx.now)
                .value(Agent::DisconnectCause, "disconnected")
                .value(Agent::DisconnectedBy, ctx.person_b)
                .and_where(Expr::col(Agent::Id).eq(ctx.agent_a))
                .to_owned(),
        )
        .await,
        "agent cross-tenant disconnected_by update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(Agent::Table)
                .value(Agent::TenantId, ctx.org_b)
                .and_where(Expr::col(Agent::Id).eq(ctx.agent_a))
                .to_owned(),
        )
        .await,
        "agent cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_agent_sign_in(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_agent_sign_in(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.account_a, ctx.person_b),
            None,
            ctx,
        )
        .await,
        "agent_sign_in cross-tenant sponsor insert",
    );
    assert_fk_error(
        insert_agent_sign_in(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.account_a, ctx.person_a),
            Some(ctx.person_b),
            ctx,
        )
        .await,
        "agent_sign_in cross-tenant end_actor_id insert",
    );
    insert_agent_sign_in(
        db,
        ctx.sign_in_a,
        (ctx.org_a, ctx.account_a, ctx.person_a),
        None,
        ctx,
    )
    .await?;
    insert_agent_sign_in(
        db,
        ctx.sign_in_b,
        (ctx.org_b, ctx.account_b, ctx.person_b),
        None,
        ctx,
    )
    .await?;
    insert_agent_sign_in(
        db,
        Uuid::now_v7(),
        (ctx.org_a, ctx.account_a, ctx.person_a),
        Some(ctx.person_a),
        ctx,
    )
    .await?;
    verify_agent_sign_in_updates(db, ctx).await
}

async fn verify_agent_sign_in_updates(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSignIn::Table)
                .value(AgentSignIn::SponsorPersonId, ctx.person_b)
                .and_where(Expr::col(AgentSignIn::Id).eq(ctx.sign_in_a))
                .to_owned(),
        )
        .await,
        "agent_sign_in cross-tenant sponsor update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSignIn::Table)
                .value(AgentSignIn::EndedAt, ctx.now)
                .value(AgentSignIn::EndReason, "disconnected")
                .value(AgentSignIn::EndActorId, ctx.person_b)
                .and_where(Expr::col(AgentSignIn::Id).eq(ctx.sign_in_a))
                .to_owned(),
        )
        .await,
        "agent_sign_in cross-tenant end_actor_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSignIn::Table)
                .value(AgentSignIn::TenantId, ctx.org_b)
                .and_where(Expr::col(AgentSignIn::Id).eq(ctx.sign_in_a))
                .to_owned(),
        )
        .await,
        "agent_sign_in cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_agent_sign_in_agent(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_agent_sign_in_agent(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.sign_in_b, ctx.agent_a),
            None,
            ctx,
        )
        .await,
        "agent_sign_in_agent cross-tenant sign_in insert",
    );
    assert_fk_error(
        insert_agent_sign_in_agent(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.sign_in_a, ctx.agent_b),
            None,
            ctx,
        )
        .await,
        "agent_sign_in_agent cross-tenant agent insert",
    );
    assert_fk_error(
        insert_agent_sign_in_agent(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.sign_in_a, ctx.agent_a),
            Some(ctx.person_b),
            ctx,
        )
        .await,
        "agent_sign_in_agent cross-tenant ended_by insert",
    );
    let valid_id = Uuid::now_v7();
    insert_agent_sign_in_agent(
        db,
        valid_id,
        (ctx.org_a, ctx.sign_in_a, ctx.agent_a),
        None,
        ctx,
    )
    .await?;
    verify_agent_sign_in_agent_updates(db, valid_id, ctx).await
}

async fn verify_agent_sign_in_agent_updates(
    db: &Database,
    valid_id: Uuid,
    ctx: &Fixtures,
) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSignInAgent::Table)
                .value(AgentSignInAgent::AgentSignInId, ctx.sign_in_b)
                .and_where(Expr::col(AgentSignInAgent::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "agent_sign_in_agent cross-tenant sign_in update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSignInAgent::Table)
                .value(AgentSignInAgent::AgentId, ctx.agent_b)
                .and_where(Expr::col(AgentSignInAgent::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "agent_sign_in_agent cross-tenant agent update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSignInAgent::Table)
                .value(AgentSignInAgent::EndedAt, ctx.now)
                .value(AgentSignInAgent::EndedBy, ctx.person_b)
                .and_where(Expr::col(AgentSignInAgent::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "agent_sign_in_agent cross-tenant ended_by update",
    );
    exec_write(
        db,
        &Query::update()
            .table(AgentSignInAgent::Table)
            .value(AgentSignInAgent::EndedAt, ctx.now)
            .value(AgentSignInAgent::EndedBy, ctx.person_a)
            .and_where(Expr::col(AgentSignInAgent::Id).eq(valid_id))
            .to_owned(),
    )
    .await?;
    Ok(())
}

async fn verify_agent_session(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_agent_session(db, (ctx.org_a, ctx.sign_in_b, ctx.agent_a), ctx).await,
        "agent_session cross-tenant sign_in insert",
    );
    assert_fk_error(
        insert_agent_session(db, (ctx.org_a, ctx.sign_in_a, ctx.agent_b), ctx).await,
        "agent_session cross-tenant agent insert",
    );
    let valid_id = Uuid::now_v7();
    insert_agent_session_with_id(db, valid_id, (ctx.org_a, ctx.sign_in_a, ctx.agent_a), ctx)
        .await?;
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSession::Table)
                .value(AgentSession::AgentSignInId, ctx.sign_in_b)
                .and_where(Expr::col(AgentSession::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "agent_session cross-tenant sign_in update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSession::Table)
                .value(AgentSession::AgentId, ctx.agent_b)
                .and_where(Expr::col(AgentSession::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "agent_session cross-tenant agent update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(AgentSession::Table)
                .value(AgentSession::TenantId, ctx.org_b)
                .and_where(Expr::col(AgentSession::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "agent_session cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_space_agent_delivery(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_space_agent_delivery(
            db,
            (ctx.org_a, ctx.sign_in_b, ctx.agent_a, ctx.space_a),
            ctx,
        )
        .await,
        "space_agent_delivery cross-tenant sign_in insert",
    );
    assert_fk_error(
        insert_space_agent_delivery(
            db,
            (ctx.org_a, ctx.sign_in_a, ctx.agent_b, ctx.space_a),
            ctx,
        )
        .await,
        "space_agent_delivery cross-tenant agent insert",
    );
    assert_fk_error(
        insert_space_agent_delivery(
            db,
            (ctx.org_a, ctx.sign_in_a, ctx.agent_a, ctx.space_b),
            ctx,
        )
        .await,
        "space_agent_delivery cross-tenant space_id insert",
    );
    let valid_id = Uuid::now_v7();
    insert_space_agent_delivery_with_id(
        db,
        valid_id,
        (ctx.org_a, ctx.sign_in_a, ctx.agent_a, ctx.space_a),
        ctx,
    )
    .await?;
    verify_space_agent_delivery_updates(db, valid_id, ctx).await
}

async fn verify_space_agent_delivery_updates(
    db: &Database,
    valid_id: Uuid,
    ctx: &Fixtures,
) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(SpaceAgentDelivery::Table)
                .value(SpaceAgentDelivery::AgentSignInId, ctx.sign_in_b)
                .and_where(Expr::col(SpaceAgentDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "space_agent_delivery cross-tenant sign_in update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(SpaceAgentDelivery::Table)
                .value(SpaceAgentDelivery::AgentId, ctx.agent_b)
                .and_where(Expr::col(SpaceAgentDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "space_agent_delivery cross-tenant agent update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(SpaceAgentDelivery::Table)
                .value(SpaceAgentDelivery::SpaceId, ctx.space_b)
                .and_where(Expr::col(SpaceAgentDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "space_agent_delivery cross-tenant space_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(SpaceAgentDelivery::Table)
                .value(SpaceAgentDelivery::TenantId, ctx.org_b)
                .and_where(Expr::col(SpaceAgentDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "space_agent_delivery cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_consent_hand_off(db: &Database, ctx: &Fixtures) -> Result<()> {
    assert_fk_error(
        insert_hand_off(db, (ctx.org_a, ctx.sign_in_b, None, ctx.space_a), ctx).await,
        "consent_hand_off cross-tenant sign_in insert",
    );
    assert_fk_error(
        insert_hand_off(
            db,
            (ctx.org_a, ctx.sign_in_a, Some(ctx.agent_b), ctx.space_a),
            ctx,
        )
        .await,
        "consent_hand_off cross-tenant agent insert",
    );
    assert_fk_error(
        insert_hand_off(db, (ctx.org_a, ctx.sign_in_a, None, ctx.space_b), ctx).await,
        "consent_hand_off cross-tenant space_id insert",
    );
    for (label, space_id, join_code) in [
        (
            "consent_hand_off space_id without join_code",
            Some(ctx.space_a),
            None,
        ),
        (
            "consent_hand_off join_code without space_id",
            None,
            Some("sample-join-code"),
        ),
    ] {
        let result = insert_hand_off_with_id(
            db,
            Uuid::now_v7(),
            (ctx.org_a, ctx.sign_in_a, Some(ctx.agent_a), space_id),
            join_code,
            ctx,
        )
        .await;
        assert!(result.is_err(), "{label}: expected check violation");
    }
    let valid_id = Uuid::now_v7();
    insert_hand_off_with_id(
        db,
        valid_id,
        (ctx.org_a, ctx.sign_in_a, None, Some(ctx.space_a)),
        Some("sample-join-code"),
        ctx,
    )
    .await?;
    verify_consent_hand_off_updates(db, valid_id, ctx).await
}

async fn verify_consent_hand_off_updates(
    db: &Database,
    valid_id: Uuid,
    ctx: &Fixtures,
) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(ConsentHandOff::Table)
                .value(ConsentHandOff::SpaceId, ctx.space_b)
                .and_where(Expr::col(ConsentHandOff::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "consent_hand_off cross-tenant space_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(ConsentHandOff::Table)
                .value(ConsentHandOff::AgentId, ctx.agent_b)
                .and_where(Expr::col(ConsentHandOff::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "consent_hand_off cross-tenant agent_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(ConsentHandOff::Table)
                .value(ConsentHandOff::AgentSignInId, ctx.sign_in_b)
                .and_where(Expr::col(ConsentHandOff::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "consent_hand_off cross-tenant sign_in update",
    );
    exec_write(
        db,
        &Query::update()
            .table(ConsentHandOff::Table)
            .value(ConsentHandOff::AgentId, ctx.agent_a)
            .and_where(Expr::col(ConsentHandOff::Id).eq(valid_id))
            .to_owned(),
    )
    .await?;
    Ok(())
}

async fn verify_oauth_code(db: &Database, ctx: &Fixtures) -> Result<()> {
    let missing_tenant = Uuid::now_v7();
    assert_fk_error(
        insert_oauth_code(db, Uuid::now_v7(), ctx.org_a, Some(ctx.sign_in_b), ctx).await,
        "oauth_code cross-tenant sign_in insert",
    );
    assert_fk_error(
        insert_oauth_code(db, Uuid::now_v7(), missing_tenant, None, ctx).await,
        "oauth_code null sign_in nonexistent tenant insert",
    );
    insert_oauth_code(db, Uuid::now_v7(), ctx.org_a, None, ctx).await?;

    let disposable_sign_in = Uuid::now_v7();
    insert_agent_sign_in(
        db,
        disposable_sign_in,
        (ctx.org_a, ctx.account_a, ctx.person_a),
        None,
        ctx,
    )
    .await?;
    let code_id = Uuid::now_v7();
    insert_oauth_code(db, code_id, ctx.org_a, Some(disposable_sign_in), ctx).await?;
    verify_oauth_code_updates(db, code_id, disposable_sign_in, ctx).await
}

async fn verify_oauth_code_updates(
    db: &Database,
    code_id: Uuid,
    disposable_sign_in: Uuid,
    ctx: &Fixtures,
) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(OauthCode::Table)
                .value(OauthCode::AgentSignInId, ctx.sign_in_b)
                .and_where(Expr::col(OauthCode::Id).eq(code_id))
                .to_owned(),
        )
        .await,
        "oauth_code cross-tenant sign_in update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(OauthCode::Table)
                .value(OauthCode::TenantId, ctx.org_b)
                .and_where(Expr::col(OauthCode::Id).eq(code_id))
                .to_owned(),
        )
        .await,
        "oauth_code cross-tenant tenant_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::delete()
                .from_table(AgentSignIn::Table)
                .and_where(Expr::col(AgentSignIn::Id).eq(disposable_sign_in))
                .to_owned(),
        )
        .await,
        "oauth_code ON DELETE NO ACTION refuses deleting referenced agent_sign_in",
    );
    exec_write(
        db,
        &Query::delete()
            .from_table(OauthCode::Table)
            .and_where(Expr::col(OauthCode::Id).eq(code_id))
            .to_owned(),
    )
    .await?;
    exec_write(
        db,
        &Query::delete()
            .from_table(AgentSignIn::Table)
            .and_where(Expr::col(AgentSignIn::Id).eq(disposable_sign_in))
            .to_owned(),
    )
    .await?;
    Ok(())
}

async fn verify_setup_link(db: &Database, ctx: &Fixtures) -> Result<()> {
    let missing_tenant = Uuid::now_v7();
    assert_fk_error(
        insert_setup_link(db, Uuid::now_v7(), ctx.org_a, Some(ctx.person_b), ctx).await,
        "setup_link cross-tenant issued_by insert",
    );
    assert_fk_error(
        insert_setup_link(db, Uuid::now_v7(), missing_tenant, None, ctx).await,
        "setup_link null issued_by nonexistent tenant insert",
    );
    insert_setup_link(db, Uuid::now_v7(), ctx.org_a, None, ctx).await?;
    let valid_id = Uuid::now_v7();
    insert_setup_link(db, valid_id, ctx.org_a, Some(ctx.person_a), ctx).await?;
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(SetupLink::Table)
                .value(SetupLink::IssuedBy, ctx.person_b)
                .and_where(Expr::col(SetupLink::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "setup_link cross-tenant issued_by update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(SetupLink::Table)
                .value(SetupLink::TenantId, ctx.org_b)
                .and_where(Expr::col(SetupLink::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "setup_link cross-tenant tenant_id update",
    );
    Ok(())
}

async fn insert_person_sign_in(
    db: &Database,
    id: Uuid,
    (account_id, tenant_id, person_id): (Uuid, Uuid, Uuid),
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(PersonSignIn::Table)
            .columns([
                PersonSignIn::Id,
                PersonSignIn::AccountId,
                PersonSignIn::TenantId,
                PersonSignIn::PersonId,
                PersonSignIn::DeviceName,
                PersonSignIn::RefreshTokenHash,
                PersonSignIn::CreatedAt,
                PersonSignIn::LastUsedAt,
                PersonSignIn::ExpiresAt,
                PersonSignIn::EndedAt,
                PersonSignIn::EndReason,
            ])
            .values_panic([
                id.into(),
                account_id.into(),
                tenant_id.into(),
                person_id.into(),
                "Laptop".into(),
                id.simple().to_string().into(),
                ctx.now.into(),
                ctx.now.into(),
                ctx.later.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<String>::None.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_agent(
    db: &Database,
    id: Uuid,
    (tenant_id, account_id, sponsor_person_id): (Uuid, Uuid, Uuid),
    disconnected_by: Option<Uuid>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    let (disconnected_at, cause) = disconnected_by
        .map(|_| (Some(ctx.now), Some("disconnected")))
        .unwrap_or((None, None));
    exec_write(
        db,
        &Query::insert()
            .into_table(Agent::Table)
            .columns([
                Agent::Id,
                Agent::TenantId,
                Agent::AccountId,
                Agent::SponsorPersonId,
                Agent::Name,
                Agent::NameKey,
                Agent::RefusalCode,
                Agent::RefusalDetail,
                Agent::VendorCode,
                Agent::VendorName,
                Agent::DisconnectedAt,
                Agent::DisconnectedBy,
                Agent::DisconnectCause,
                Agent::CreatedAt,
                Agent::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                tenant_id.into(),
                account_id.into(),
                sponsor_person_id.into(),
                format!("Agent {id}").into(),
                format!("agent-{id}").into(),
                Option::<String>::None.into(),
                Option::<String>::None.into(),
                Option::<String>::None.into(),
                "Vendor".into(),
                disconnected_at.into(),
                disconnected_by.into(),
                cause.into(),
                ctx.now.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

fn agent_sign_in_columns() -> [AgentSignIn; 25] {
    [
        AgentSignIn::Id,
        AgentSignIn::AccountId,
        AgentSignIn::TenantId,
        AgentSignIn::OauthClientId,
        AgentSignIn::RedirectUri,
        AgentSignIn::SponsorPersonId,
        AgentSignIn::Kind,
        AgentSignIn::LastRefusedName,
        AgentSignIn::FirstUsedAt,
        AgentSignIn::LastUsedAt,
        AgentSignIn::UnusedNotifiedAt,
        AgentSignIn::EndedAt,
        AgentSignIn::EndReason,
        AgentSignIn::EndActorId,
        AgentSignIn::ToolName,
        AgentSignIn::ToolCode,
        AgentSignIn::SoftwareVersion,
        AgentSignIn::VendorCode,
        AgentSignIn::VendorName,
        AgentSignIn::VendorStrength,
        AgentSignIn::Posts,
        AgentSignIn::PostsSource,
        AgentSignIn::RefreshTokenHash,
        AgentSignIn::RefreshExpiresAt,
        AgentSignIn::CreatedAt,
    ]
}

async fn insert_agent_sign_in(
    db: &Database,
    id: Uuid,
    (tenant_id, account_id, sponsor_person_id): (Uuid, Uuid, Uuid),
    end_actor_id: Option<Uuid>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    let (ended_at, end_reason) = end_actor_id
        .map(|_| (Some(ctx.now), Some("disconnected")))
        .unwrap_or((None, None));
    exec_write(
        db,
        &Query::insert()
            .into_table(AgentSignIn::Table)
            .columns(agent_sign_in_columns())
            .values_panic([
                id.into(),
                account_id.into(),
                tenant_id.into(),
                ctx.oauth_client_id.into(),
                "http://127.0.0.1/callback".into(),
                sponsor_person_id.into(),
                "tool".into(),
                Option::<String>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                ended_at.into(),
                end_reason.into(),
                end_actor_id.into(),
                "Tool".into(),
                Option::<String>::None.into(),
                Option::<String>::None.into(),
                Option::<String>::None.into(),
                "Vendor".into(),
                "self_described".into(),
                false.into(),
                Option::<String>::None.into(),
                id.simple().to_string().into(),
                ctx.later.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_agent_sign_in_agent(
    db: &Database,
    id: Uuid,
    (tenant_id, agent_sign_in_id, agent_id): (Uuid, Uuid, Uuid),
    ended_by: Option<Uuid>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    let ended_at = ended_by.map(|_| ctx.now);
    exec_write(
        db,
        &Query::insert()
            .into_table(AgentSignInAgent::Table)
            .columns([
                AgentSignInAgent::Id,
                AgentSignInAgent::TenantId,
                AgentSignInAgent::AgentSignInId,
                AgentSignInAgent::AgentId,
                AgentSignInAgent::ConfirmedAt,
                AgentSignInAgent::EndedAt,
                AgentSignInAgent::EndedBy,
                AgentSignInAgent::CreatedAt,
                AgentSignInAgent::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                tenant_id.into(),
                agent_sign_in_id.into(),
                agent_id.into(),
                ctx.now.into(),
                ended_at.into(),
                ended_by.into(),
                ctx.now.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_agent_session(
    db: &Database,
    ids: (Uuid, Uuid, Uuid),
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    insert_agent_session_with_id(db, Uuid::now_v7(), ids, ctx).await
}

async fn insert_agent_session_with_id(
    db: &Database,
    id: Uuid,
    (tenant_id, agent_sign_in_id, agent_id): (Uuid, Uuid, Uuid),
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(AgentSession::Table)
            .columns([
                AgentSession::Id,
                AgentSession::TenantId,
                AgentSession::AgentSignInId,
                AgentSession::SessionKey,
                AgentSession::AgentId,
                AgentSession::UpdatedAt,
                AgentSession::CreatedAt,
            ])
            .values_panic([
                id.into(),
                tenant_id.into(),
                agent_sign_in_id.into(),
                id.simple().to_string().into(),
                agent_id.into(),
                ctx.now.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_space_agent_delivery(
    db: &Database,
    ids: (Uuid, Uuid, Uuid, Uuid),
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    insert_space_agent_delivery_with_id(db, Uuid::now_v7(), ids, ctx).await
}

async fn insert_space_agent_delivery_with_id(
    db: &Database,
    id: Uuid,
    (tenant_id, agent_sign_in_id, agent_id, space_id): (Uuid, Uuid, Uuid, Uuid),
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(SpaceAgentDelivery::Table)
            .columns([
                SpaceAgentDelivery::Id,
                SpaceAgentDelivery::TenantId,
                SpaceAgentDelivery::AgentSignInId,
                SpaceAgentDelivery::AgentId,
                SpaceAgentDelivery::SessionKey,
                SpaceAgentDelivery::SpaceId,
                SpaceAgentDelivery::AgentAdmission,
                SpaceAgentDelivery::CreatedAt,
                SpaceAgentDelivery::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                tenant_id.into(),
                agent_sign_in_id.into(),
                agent_id.into(),
                format!("p:{id}").into(),
                space_id.into(),
                Uuid::now_v7().into(),
                ctx.now.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_hand_off(
    db: &Database,
    ids: (Uuid, Uuid, Option<Uuid>, Uuid),
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    insert_hand_off_with_id(
        db,
        Uuid::now_v7(),
        (ids.0, ids.1, ids.2, Some(ids.3)),
        Some("sample-join-code"),
        ctx,
    )
    .await
}

async fn insert_hand_off_with_id(
    db: &Database,
    id: Uuid,
    (tenant_id, agent_sign_in_id, agent_id, space_id): (Uuid, Uuid, Option<Uuid>, Option<Uuid>),
    join_code: Option<&str>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(ConsentHandOff::Table)
            .columns([
                ConsentHandOff::Id,
                ConsentHandOff::Token,
                ConsentHandOff::TenantId,
                ConsentHandOff::AccountId,
                ConsentHandOff::AgentSignInId,
                ConsentHandOff::AgentId,
                ConsentHandOff::SpaceId,
                ConsentHandOff::JoinCode,
                ConsentHandOff::Name,
                ConsentHandOff::Kind,
                ConsentHandOff::Decision,
                ConsentHandOff::CreatedAt,
                ConsentHandOff::ExpiresAt,
                ConsentHandOff::TakenAt,
                ConsentHandOff::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                id.simple().to_string().into(),
                tenant_id.into(),
                ctx.account_a.into(),
                agent_sign_in_id.into(),
                agent_id.into(),
                space_id.into(),
                join_code.into(),
                "Scout".into(),
                "second_agent".into(),
                Option::<String>::None.into(),
                ctx.now.into(),
                ctx.later.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_oauth_code(
    db: &Database,
    id: Uuid,
    tenant_id: Uuid,
    agent_sign_in_id: Option<Uuid>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(OauthCode::Table)
            .columns([
                OauthCode::Id,
                OauthCode::CodeHash,
                OauthCode::AccountId,
                OauthCode::TenantId,
                OauthCode::OauthClientId,
                OauthCode::RedirectUri,
                OauthCode::CodeChallenge,
                OauthCode::Posts,
                OauthCode::PostsSource,
                OauthCode::CreatedAt,
                OauthCode::ExpiresAt,
                OauthCode::ExchangedAt,
                OauthCode::AgentSignInId,
            ])
            .values_panic([
                id.into(),
                id.simple().to_string().into(),
                ctx.account_a.into(),
                tenant_id.into(),
                ctx.oauth_client_id.into(),
                "http://127.0.0.1:49152/callback".into(),
                "challenge".into(),
                Option::<bool>::None.into(),
                Option::<String>::None.into(),
                ctx.now.into(),
                ctx.later.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                agent_sign_in_id.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_setup_link(
    db: &Database,
    id: Uuid,
    tenant_id: Uuid,
    issued_by: Option<Uuid>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    let hex_hash = format!("{:064x}", id.as_u128());
    exec_write(
        db,
        &Query::insert()
            .into_table(SetupLink::Table)
            .columns([
                SetupLink::Id,
                SetupLink::TenantId,
                SetupLink::Role,
                SetupLink::Email,
                SetupLink::EmailKey,
                SetupLink::IssuedBy,
                SetupLink::CodeHash,
                SetupLink::Revision,
                SetupLink::ExpiresAt,
                SetupLink::UsedAt,
                SetupLink::CreatedAt,
                SetupLink::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                tenant_id.into(),
                "member".into(),
                Option::<String>::None.into(),
                Option::<String>::None.into(),
                issued_by.into(),
                hex_hash.into(),
                1_i32.into(),
                ctx.later.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                ctx.now.into(),
                ctx.now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn exec_write<S: StatementBuilder>(db: &Database, stmt: &S) -> Result<ExecResult, DbErr> {
    let tx = db.begin_write().await?;
    let result = tx.execute(stmt).await;
    match result {
        Ok(value) => {
            db.commit_write(tx).await?;
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

fn assert_fk_error<T: Debug>(result: Result<T, DbErr>, label: &str) {
    assert!(
        matches!(
            &result,
            Err(error) if matches!(
                error.sql_err(),
                Some(SqlErr::ForeignKeyConstraintViolation(_))
            )
        ),
        "{label}: expected foreign key violation, got {result:?}"
    );
}
