use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::FromRef;
use axum::http::{Extensions, Method, Request, StatusCode};
use axum::response::Response;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lorebay_auth::{
    AccountInbound, AgentSignInTimers, AuthState, ClaimsConfig, Identity, OrgTenant,
    OutsideAccount, SignUpMode, account_purge_functions, create_session_route,
    default_account_store, default_sign_up_policy, delete_account, profile_routes,
    state as auth_state, token_verifier,
};
use lorebay_database::{Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_http::{
    ClientIp, ListenerKind, ProblemSettings, apply_problems, default_rate_limit_store,
};
use lorebay_notifications::{
    Choice, DigestFrequency, DigestSetting, QuietDays, ensure_digest_settings_in,
    notification_preferences, set_digest_setting,
};
use lorebay_problem::ExitCodes;
use lorebay_server::{AppState, OssMigrator, Server, ServerBuilder};
use lorebay_storage::{
    Config as StorageConfig, ErasureRegistry, KeyProvider, default_blob_store,
    default_key_provider, purge_functions as storage_purge_functions,
};
use lorebay_types::{Bases, Clock, Parts, SystemClock};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, FromQueryResult};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;
use uuid::Uuid;

use self::identity_fixture::{FakeHostedStore, FakeIssuer, IssuerGuard, TestSigningKey};
use crate::auth_boundary::{SESSION_DEVICE, mounted_body, mounted_request};
use crate::helpers::{Fixture, seed_library};
use crate::listeners::{configure, serve};

lorebay_testkit::identity_fixture!();

const DELETE_WAIT: Duration = Duration::from_secs(20);
const POLL_DELAY: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, FromQueryResult, PartialEq)]
struct StoredSetting {
    account_id: Uuid,
    frequency: String,
    hour: i16,
    skip_quiet: bool,
    next_slot_at: Option<DateTimeUtc>,
    fanout: Option<Value>,
    progress: Option<Value>,
    updated_at: DateTimeUtc,
}

struct PreAccounts {
    default: Uuid,
    off: Uuid,
    scheduled: Uuid,
    erased: Uuid,
}

struct IdentityFixture {
    issuer: FakeIssuer,
    guard: IssuerGuard,
    key: TestSigningKey,
}

pub(super) async fn verify_startup_defaults_backfill_and_purge() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let identity = start_identity(&mut fixture).await?;
    let database = migrate_and_connect(&fixture).await?;
    let auth = pre_upgrade_auth(&fixture, &database).await?;
    let accounts = create_pre_upgrade_accounts(&auth, &identity.issuer.url).await?;
    assert_eq!(count_digest_settings(&database).await?, 0);

    set_berlin_via_profile_route(&auth, &identity, "pre-default").await?;
    assert_eq!(count_digest_settings(&database).await?, 0);
    let (off_before, scheduled_before) =
        seed_existing_preferences(&fixture, &database, &accounts).await?;
    database.connection().clone().close().await?;

    let (default_saved, off_saved, scheduled_saved) = verify_first_restart(
        &fixture,
        &identity,
        &accounts,
        (&off_before, &scheduled_before),
    )
    .await?;
    verify_second_restart(&fixture, (&default_saved, &off_saved, &scheduled_saved)).await?;
    verify_erasure_and_post_purge_restart(&fixture, &identity, accounts.erased).await?;

    identity.guard.finish().await?;
    fixture.close().await;
    Ok(())
}

async fn start_identity(fixture: &mut Fixture) -> Result<IdentityFixture> {
    let (issuer, guard) = FakeIssuer::start().await?;
    let key = TestSigningKey::new("defaults")?;
    issuer.publish(&[&key]);
    fixture.config.identity.sign_up = SignUpMode::Open;
    fixture.config.identity.issuers = vec![issuer.config(ClaimsConfig::default())];
    Ok(IdentityFixture { issuer, guard, key })
}

async fn migrate_and_connect(fixture: &Fixture) -> Result<Database> {
    let url = fixture
        .config
        .database_url
        .clone()
        .context("missing database_url")?;
    let options = DatabaseOptions::from_url(url)?;
    let migrator = options.connect_for_migrations().await?;
    migrate(&migrator, OssMigrator, HostMigrations::default()).await?;
    let migrations = migrator
        .query_all(
            Query::select()
                .column(Alias::new("version"))
                .from(Alias::new("lorebay_migration")),
        )
        .await?;
    assert_eq!(migrations.len(), 17);
    migrator.close().await?;
    Ok(Database::connect(&options).await?)
}

async fn pre_upgrade_auth(fixture: &Fixture, database: &Database) -> Result<AuthState> {
    let mut parts = Parts::default();
    let storage = StorageConfig::builder()
        .key_file(fixture.directory.path().join("keys"))
        .path(fixture.directory.path().join("blobs"))
        .build();
    let blobs = default_blob_store(&storage).await?;
    let keys: Arc<dyn KeyProvider> = default_key_provider(&storage);
    let bases: Bases = fixture.config.bases.resolve()?;
    let org_tenant = OrgTenant::default();
    parts.insert(fixture.config.identity.clone());
    parts.insert(
        AgentSignInTimers::builder()
            .unused(fixture.config.timers.sign_in_unused)
            .disconnect(fixture.config.timers.sign_in_disconnect)
            .retention(fixture.config.timers.sign_in_retention)
            .build(),
    );
    parts.insert(org_tenant.clone());
    parts.insert(database.clone());
    parts.insert(database.connection().clone());
    parts.insert(seed_library(fixture, database).await?);
    parts.insert(ErasureRegistry::new(
        [storage_purge_functions(), account_purge_functions()].concat(),
        Vec::new(),
    )?);
    parts.insert(blobs);
    parts.insert(Arc::new(SystemClock) as Arc<dyn Clock>);
    parts.insert(keys);
    parts.insert(bases.clone());
    parts.insert(default_account_store(&fixture.config.identity));
    parts.insert(default_rate_limit_store(&fixture.config.http));
    parts.insert(default_sign_up_policy(&fixture.config.identity));
    parts.insert(Arc::new(
        Identity::new(
            &fixture.config.identity,
            bases.api.as_str(),
            &parts,
            org_tenant,
        )
        .await?,
    ));
    parts.insert(token_verifier(&parts)?);
    auth_state(&parts)
}

async fn create_pre_upgrade_accounts(auth: &AuthState, issuer: &str) -> Result<PreAccounts> {
    let inbound = AccountInbound::new(auth.clone());
    let make = async |subject: &str| {
        inbound
            .ensure_account(
                OutsideAccount::builder()
                    .issuer(issuer)
                    .subject(subject)
                    .email(Some(format!("{subject}@example.com")))
                    .email_verified(true)
                    .build(),
            )
            .await
    };
    Ok(PreAccounts {
        default: make("pre-default").await?,
        off: make("pre-off").await?,
        scheduled: make("pre-scheduled").await?,
        erased: make("pre-erased").await?,
    })
}

async fn set_berlin_via_profile_route(
    auth: &AuthState,
    identity: &IdentityFixture,
    subject: &str,
) -> Result<()> {
    let router = apply_problems(
        Router::new()
            .route("/me/sessions", create_session_route())
            .merge(profile_routes())
            .with_state(auth.clone()),
        ProblemSettings::builder()
            .host("Lorebay")
            .exit_codes(ExitCodes::Include)
            .build(),
    );
    let jwt = sign_hosted_jwt(identity, subject)?;
    let session_res = internal_call(
        &router,
        Method::POST,
        "/me/sessions",
        Some(&jwt),
        json!({"method":"hosted"}),
    )
    .await?;
    assert_eq!(session_res.status(), StatusCode::CREATED);
    let patch_res = internal_call(
        &router,
        Method::PATCH,
        "/me/profile",
        Some(&jwt),
        json!({"time_zone":"Europe/Berlin"}),
    )
    .await?;
    assert_eq!(patch_res.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&to_bytes(patch_res.into_body(), 65_536).await?)?;
    assert_eq!(body["time_zone"], "Europe/Berlin");
    Ok(())
}

async fn internal_call(
    router: &Router,
    method: Method,
    path: &str,
    bearer: Option<&str>,
    body: Value,
) -> Result<Response> {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .extension(ListenerKind::Internal)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .extension(Extensions::default())
        .header("content-type", "application/json")
        .header("lorebay-device", SESSION_DEVICE);
    if let Some(token) = bearer {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    Ok(router
        .clone()
        .oneshot(request.body(Body::from(body.to_string()))?)
        .await?)
}

fn sign_hosted_jwt(identity: &IdentityFixture, subject: &str) -> Result<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(identity
        .key
        .sign(&json!({
            "iss": identity.issuer.url,
            "aud": "identity-conformance",
            "sub": subject,
            "sid": Uuid::now_v7().to_string(),
            "amr": ["pwd"],
            "auth_time": now,
            "iat": now,
            "exp": now + 3600,
            "email": format!("{subject}@example.com"),
            "email_verified": true,
        }))?
        .expose()
        .clone())
}

async fn seed_existing_preferences(
    fixture: &Fixture,
    database: &Database,
    accounts: &PreAccounts,
) -> Result<(StoredSetting, StoredSetting)> {
    let timer = fixture.config.timers.digest;
    set_digest_setting(
        database,
        &DigestSetting::builder()
            .account_id(accounts.off)
            .frequency(DigestFrequency::Off)
            .hour(8_u8)
            .quiet_days(QuietDays::Skip)
            .zone(TimeZone::UTC)
            .build(),
        &SystemClock,
        timer,
    )
    .await?;
    set_digest_setting(
        database,
        &DigestSetting::builder()
            .account_id(accounts.scheduled)
            .frequency(DigestFrequency::Weekly)
            .hour(15_u8)
            .quiet_days(QuietDays::Send)
            .zone(TimeZone::get("America/New_York")?)
            .build(),
        &SystemClock,
        timer,
    )
    .await?;
    let off = read_digest_setting(database, accounts.off)
        .await?
        .context("pre_off")?;
    let scheduled = read_digest_setting(database, accounts.scheduled)
        .await?
        .context("pre_scheduled")?;
    assert_eq!(off.frequency, "off");
    assert!(off.next_slot_at.is_none());
    assert!(scheduled.next_slot_at.is_some() && scheduled.progress.is_some());
    Ok((off, scheduled))
}

async fn verify_first_restart(
    fixture: &Fixture,
    identity: &IdentityFixture,
    accounts: &PreAccounts,
    (off_before, scheduled_before): (&StoredSetting, &StoredSetting),
) -> Result<(StoredSetting, StoredSetting, StoredSetting)> {
    let (send, recv) = channel();
    let builder = server_with_store(fixture, identity, move |auth| Ok(send.send(auth)?));
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.context("missing Public listener")?;
    let running_auth = recv.recv()?;

    let cli = cli_token_for_hosted(public, internal, identity, "pre-default").await?;
    let profile_res =
        mounted_request(public, ("GET", "/api/v1/me/profile", Some(&cli), "", "")).await;
    assert_eq!(
        mounted_body(&profile_res, 200)["time_zone"],
        "Europe/Berlin"
    );

    let database = connect(fixture).await?;
    let default_rows = read_digest_settings(&database, accounts.default).await?;
    assert_eq!(default_rows.len(), 1);
    let default_saved = default_rows[0].clone();
    assert_berlin_default(&default_saved)?;
    assert_eq!(
        read_digest_setting(&database, accounts.off).await?.as_ref(),
        Some(off_before)
    );
    assert_eq!(
        notification_preferences(database.connection(), accounts.off)
            .await?
            .digest,
        Choice::Off
    );
    assert_eq!(
        read_digest_setting(&database, accounts.scheduled)
            .await?
            .as_ref(),
        Some(scheduled_before)
    );

    let fresh = AccountInbound::new(running_auth)
        .ensure_account(
            OutsideAccount::builder()
                .issuer(identity.issuer.url.clone())
                .subject("fresh-account")
                .email(Some("fresh@example.com".to_owned()))
                .email_verified(true)
                .build(),
        )
        .await?;
    let fresh_setting = read_digest_setting(&database, fresh)
        .await?
        .context("fresh default")?;
    assert_utc_default(&fresh_setting)?;
    database.connection().clone().close().await?;
    serving.abort();
    let _ = serving.await;
    Ok((default_saved, off_before.clone(), scheduled_before.clone()))
}

async fn cli_token_for_hosted(
    public: SocketAddr,
    internal: SocketAddr,
    identity: &IdentityFixture,
    subject: &str,
) -> Result<String> {
    let hosted = sign_hosted_jwt(identity, subject)?;
    let session_headers = format!(
        "Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\nLorebay-Client-Address: 127.0.0.1\r\n"
    );
    let session_req = (
        "POST",
        "/v1/me/sessions",
        Some(hosted.as_str()),
        session_headers.as_str(),
        r#"{"method":"hosted"}"#,
    );
    mounted_body(&mounted_request(internal, session_req).await, 201);
    let codes = form_post(public, "/api/oauth/device", "client_id=lorebay-cli").await;
    let user_code = codes["user_code"].as_str().context("missing user_code")?;
    let device_code = codes["device_code"]
        .as_str()
        .context("missing device_code")?;
    let confirm_path = format!("/v1/me/device-requests/{user_code}");
    let json_headers = "Content-Type: application/json\r\nLorebay-Client-Address: 127.0.0.1\r\n";
    let confirm_req = (
        "POST",
        confirm_path.as_str(),
        Some(hosted.as_str()),
        json_headers,
        r#"{"decision":"confirm"}"#,
    );
    mounted_body(&mounted_request(internal, confirm_req).await, 200);
    let token_form = format!(
        "grant_type=urn:ietf:params:oauth:grant-type:device_code&client_id=lorebay-cli&device_code={device_code}"
    );
    let tokens = form_post(public, "/api/oauth/token", &token_form).await;
    Ok(tokens["access_token"]
        .as_str()
        .context("missing cli access_token")?
        .to_owned())
}

async fn form_post(addr: SocketAddr, path: &str, body: &str) -> Value {
    let headers = "Content-Type: application/x-www-form-urlencoded\r\n";
    let request = ("POST", path, None, headers, body);
    mounted_body(&mounted_request(addr, request).await, 200)
}

async fn verify_second_restart(
    fixture: &Fixture,
    (default_saved, off_saved, scheduled_saved): (&StoredSetting, &StoredSetting, &StoredSetting),
) -> Result<()> {
    drop(Server::builder(fixture.config.clone()).build().await?);
    let database = connect(fixture).await?;
    assert_eq!(
        read_digest_setting(&database, default_saved.account_id)
            .await?
            .as_ref(),
        Some(default_saved)
    );
    assert_eq!(
        read_digest_setting(&database, off_saved.account_id)
            .await?
            .as_ref(),
        Some(off_saved)
    );
    assert_eq!(
        notification_preferences(database.connection(), off_saved.account_id)
            .await?
            .digest,
        Choice::Off
    );
    assert_eq!(
        read_digest_setting(&database, scheduled_saved.account_id)
            .await?
            .as_ref(),
        Some(scheduled_saved)
    );
    database.connection().clone().close().await?;
    Ok(())
}

async fn verify_erasure_and_post_purge_restart(
    fixture: &Fixture,
    identity: &IdentityFixture,
    erased: Uuid,
) -> Result<()> {
    let (send, recv) = channel();
    let builder = server_with_store(fixture, identity, move |auth| Ok(send.send(auth)?));
    let (serving, _) = serve(builder).await;
    let running_auth = recv.recv()?;
    delete_account(&running_auth, erased).await?;

    let database = connect(fixture).await?;
    timeout(DELETE_WAIT, async {
        loop {
            if is_account_fully_purged(&database, erased).await? {
                return Ok::<_, anyhow::Error>(());
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .context("timed out waiting for account erasure and digest purge")??;
    serving.abort();
    let _ = serving.await;

    drop(Server::builder(fixture.config.clone()).build().await?);
    assert!(read_digest_settings(&database, erased).await?.is_empty());
    let reinserted = database
        .write(async |tx| {
            ensure_digest_settings_in(tx, &[erased], &SystemClock, fixture.config.timers.digest)
                .await
        })
        .await?;
    assert_eq!(reinserted, 0);
    assert!(read_digest_settings(&database, erased).await?.is_empty());
    database.connection().clone().close().await?;
    Ok(())
}

fn server_with_store(
    fixture: &Fixture,
    identity: &IdentityFixture,
    on_auth: impl FnOnce(AuthState) -> Result<()> + Send + Sync + 'static,
) -> ServerBuilder {
    let store = Arc::new(FakeHostedStore::new(identity.issuer.url.clone()));
    let store_init = store.clone();
    Server::builder(fixture.config.clone())
        .account_store(store)
        .initialize(move |state: &AppState| {
            let auth = AuthState::from_ref(state);
            store_init.bind(AccountInbound::new(auth.clone()))?;
            on_auth(auth)
        })
}

async fn is_account_fully_purged(database: &Database, account_id: Uuid) -> Result<bool> {
    let conn = database.connection();
    let account_gone = conn
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("account"))
                .and_where(Expr::col(Alias::new("id")).eq(account_id)),
        )
        .await?
        .is_none();
    let tombstone = conn
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("erasure_tombstones"))
                .and_where(Expr::col(Alias::new("scope_kind")).eq("account"))
                .and_where(Expr::col(Alias::new("scope_id")).eq(account_id))
                .and_where(Expr::col(Alias::new("cause")).eq("deletion")),
        )
        .await?
        .is_some();
    let purge_done = conn
        .query_one(
            Query::select()
                .column(Alias::new("done_at"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("scope_kind")).eq("account"))
                .and_where(Expr::col(Alias::new("scope_id")).eq(account_id))
                .and_where(Expr::col(Alias::new("done_at")).is_not_null()),
        )
        .await?
        .is_some();
    let setting_gone = read_digest_settings(database, account_id).await?.is_empty();
    Ok(account_gone && tombstone && purge_done && setting_gone)
}

async fn connect(fixture: &Fixture) -> Result<Database> {
    Ok(Database::connect(&DatabaseOptions::from_url(
        fixture.config.database_url.clone().context("url")?,
    )?)
    .await?)
}

async fn count_digest_settings(database: &Database) -> Result<usize> {
    Ok(database
        .connection()
        .query_all(
            Query::select()
                .column(Alias::new("account_id"))
                .from(Alias::new("digest_setting")),
        )
        .await?
        .len())
}

async fn read_digest_setting(
    database: &Database,
    account_id: Uuid,
) -> Result<Option<StoredSetting>> {
    Ok(read_digest_settings(database, account_id)
        .await?
        .into_iter()
        .next())
}

async fn read_digest_settings(database: &Database, account_id: Uuid) -> Result<Vec<StoredSetting>> {
    let rows = database
        .connection()
        .query_all(
            Query::select()
                .columns(
                    [
                        "account_id",
                        "frequency",
                        "hour",
                        "skip_quiet",
                        "next_slot_at",
                        "fanout",
                        "progress",
                        "updated_at",
                    ]
                    .map(Alias::new),
                )
                .from(Alias::new("digest_setting"))
                .and_where(Expr::col(Alias::new("account_id")).eq(account_id)),
        )
        .await?;
    rows.iter()
        .map(|row| StoredSetting::from_query_result(row, "").map_err(Into::into))
        .collect()
}

fn assert_berlin_default(row: &StoredSetting) -> Result<()> {
    assert_zone_default(row, TimeZone::get("Europe/Berlin")?)
}

fn assert_utc_default(row: &StoredSetting) -> Result<()> {
    assert_zone_default(row, TimeZone::UTC)
}

fn assert_zone_default(row: &StoredSetting, zone: TimeZone) -> Result<()> {
    assert_eq!(row.frequency, "daily");
    assert_eq!(row.hour, 8);
    assert!(row.skip_quiet);
    assert!(row.fanout.is_none());
    let slot = row.next_slot_at.context("missing next_slot_at")?;
    let zoned = Timestamp::from_microsecond(slot.timestamp_micros())?.to_zoned_datetime(zone);
    assert_eq!((zoned.hour(), zoned.minute(), zoned.second()), (8, 0, 0));
    assert_eq!(
        row.progress,
        Some(json!({"next_period_key": format!(":daily:calendar:{}", zoned.date())}))
    );
    Ok(())
}
