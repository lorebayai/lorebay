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
enum AgentSignIn {
    AccountId,
    CreatedAt,
    EndActorId,
    EndReason,
    EndedAt,
    FirstUsedAt,
    Id,
    Kind,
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
enum HandOff {
    AccountId,
    AgentId,
    AgentSignInId,
    Answer,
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
enum PersonalToken {
    AccountId,
    Can,
    CreatedAt,
    ExpiresAt,
    Id,
    LastUsedAt,
    Name,
    PersonId,
    SecretHash,
    Table,
    TenantId,
    UpdatedAt,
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
    later: DateTime<FixedOffset>,
    now: DateTime<FixedOffset>,
    oauth_client_id: Uuid,
    org_a: Uuid,
    person_a: Uuid,
    sign_in_a: Uuid,
    space_a: Uuid,
}

#[tokio::test]
async fn nullable_tenant_keys_refuse_nonexistent_tenant() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let ctx = seed_fixtures(&harness).await?;
        let database = &db.database;
        let missing_tenant = Uuid::now_v7();

        assert_fk_error(
            insert_oauth_code(database, Uuid::now_v7(), missing_tenant, None, &ctx).await,
            "oauth_code null sign_in nonexistent tenant insert",
        );
        assert_fk_error(
            insert_setup_link(database, Uuid::now_v7(), missing_tenant, None, &ctx).await,
            "setup_link null issued_by nonexistent tenant insert",
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn hand_off_check_requires_space_id_and_join_code_together() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let ctx = seed_fixtures(&harness).await?;
        let database = &db.database;
        insert_agent_sign_in(database, ctx.sign_in_a, &ctx).await?;

        for (label, space_id, join_code) in [
            (
                "hand_off space_id without join_code",
                Some(ctx.space_a),
                None,
            ),
            (
                "hand_off join_code without space_id",
                None,
                Some("sample-join-code"),
            ),
        ] {
            let result = insert_hand_off(database, ctx.sign_in_a, space_id, join_code, &ctx).await;
            assert!(result.is_err(), "{label}: expected check violation");
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn personal_token_refuses_person_of_another_org() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (org_a, org_b) = (future_org_id(1), past_org_id(1));
        let (account_a, person_a) = seed_org_person(&harness, org_a, "org-a", "alice").await?;
        let (account_b, person_b) = seed_org_person(&harness, org_b, "org-b", "bob").await?;
        let now = Utc::now().fixed_offset();
        let later = now + TimeDelta::hours(1);
        let database = &db.database;

        assert_fk_error(
            insert_personal_token(
                database,
                Uuid::now_v7(),
                (account_b, org_a, person_b),
                (now, later),
            )
            .await,
            "personal_token cross-tenant insert",
        );
        let valid_id = Uuid::now_v7();
        insert_personal_token(
            database,
            valid_id,
            (account_a, org_a, person_a),
            (now, later),
        )
        .await?;
        assert_fk_error(
            exec_write(
                database,
                &Query::update()
                    .table(PersonalToken::Table)
                    .value(PersonalToken::PersonId, person_b)
                    .and_where(Expr::col(PersonalToken::Id).eq(valid_id))
                    .to_owned(),
            )
            .await,
            "personal_token cross-tenant person_id update",
        );
        Ok(())
    })
    .await
}

async fn seed_org_person(
    harness: &AuthHarness,
    org_id: Uuid,
    slug: &str,
    username: &str,
) -> Result<(Uuid, Uuid)> {
    harness.create_org(org_id, slug).await?;
    let (auth, _) = harness.apply_org(org_id, slug, &[username]).await?;
    let cli = cli_sign_in(&auth, username).await?;
    let caller = token_caller(&auth, token(&cli)?, slug).await?;
    let account_id = caller
        .account_id
        .with_context(|| format!("missing {username} account"))?
        .parse()?;
    Ok((account_id, caller.person_id.parse()?))
}

async fn seed_fixtures(harness: &AuthHarness) -> Result<Fixtures> {
    let org_a = future_org_id(1);
    harness.create_org(org_a, "org-a").await?;
    let (auth_a, _) = harness.apply_org(org_a, "org-a", &["alice"]).await?;
    let alice_cli = cli_sign_in(&auth_a, "alice").await?;
    let caller_a = token_caller(&auth_a, token(&alice_cli)?, "org-a").await?;
    let space_a =
        create_space_as_owner(&auth_a.library, &caller_a, NewSpace::new("A".into(), None)?)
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
        later: now + TimeDelta::hours(1),
        now,
        oauth_client_id,
        org_a,
        person_a: caller_a.person_id.parse()?,
        sign_in_a: Uuid::now_v7(),
        space_a,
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

fn agent_sign_in_columns() -> [AgentSignIn; 24] {
    [
        AgentSignIn::Id,
        AgentSignIn::AccountId,
        AgentSignIn::TenantId,
        AgentSignIn::OauthClientId,
        AgentSignIn::RedirectUri,
        AgentSignIn::SponsorPersonId,
        AgentSignIn::Kind,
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
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(AgentSignIn::Table)
            .columns(agent_sign_in_columns())
            .values_panic([
                id.into(),
                ctx.account_a.into(),
                ctx.org_a.into(),
                ctx.oauth_client_id.into(),
                "http://127.0.0.1/callback".into(),
                ctx.person_a.into(),
                "tool".into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<String>::None.into(),
                Option::<Uuid>::None.into(),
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

async fn insert_hand_off(
    db: &Database,
    agent_sign_in_id: Uuid,
    space_id: Option<Uuid>,
    join_code: Option<&str>,
    ctx: &Fixtures,
) -> Result<ExecResult, DbErr> {
    let id = Uuid::now_v7();
    exec_write(
        db,
        &Query::insert()
            .into_table(HandOff::Table)
            .columns([
                HandOff::Id,
                HandOff::Token,
                HandOff::TenantId,
                HandOff::AccountId,
                HandOff::AgentSignInId,
                HandOff::AgentId,
                HandOff::SpaceId,
                HandOff::JoinCode,
                HandOff::Name,
                HandOff::Kind,
                HandOff::Decision,
                HandOff::Answer,
                HandOff::CreatedAt,
                HandOff::ExpiresAt,
                HandOff::TakenAt,
                HandOff::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                id.simple().to_string().into(),
                ctx.org_a.into(),
                ctx.account_a.into(),
                agent_sign_in_id.into(),
                Option::<Uuid>::None.into(),
                space_id.into(),
                join_code.into(),
                "Scout".into(),
                "consent".into(),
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

async fn insert_personal_token(
    db: &Database,
    id: Uuid,
    (account_id, tenant_id, person_id): (Uuid, Uuid, Uuid),
    (now, later): (DateTime<FixedOffset>, DateTime<FixedOffset>),
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(PersonalToken::Table)
            .columns([
                PersonalToken::Id,
                PersonalToken::AccountId,
                PersonalToken::TenantId,
                PersonalToken::PersonId,
                PersonalToken::Name,
                PersonalToken::Can,
                PersonalToken::SecretHash,
                PersonalToken::ExpiresAt,
                PersonalToken::LastUsedAt,
                PersonalToken::CreatedAt,
                PersonalToken::UpdatedAt,
            ])
            .values_panic([
                id.into(),
                account_id.into(),
                tenant_id.into(),
                person_id.into(),
                "bot".into(),
                "read".into(),
                id.simple().to_string().into(),
                later.into(),
                now.into(),
                now.into(),
                now.into(),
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
