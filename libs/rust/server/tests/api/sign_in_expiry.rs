use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use axum::http::{HeaderMap, Method, StatusCode};
use lorebay_auth::{AuthState, WEB_API_SURFACE, caller_resolver};
use lorebay_core::CallerResolver;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_types::{Clock, unix_millis};
use serde_json::{Value, json};
use tokio::runtime::Builder;
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tracing::instrument::WithSubscriber;
use tracing::span::Id;
use tracing::{Dispatch, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context as LayerContext, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

use crate::auth_boundary::{
    PASSWORD, PEOPLE, SESSION_DEVICE, caller_parts, credential_body, credential_request,
    credential_request_with_device, log_in, with_auth,
};
use crate::helpers::{Fixture, SteppedClock};

const DAY: Duration = Duration::from_secs(86_400);
const HOUR: Duration = Duration::from_secs(3_600);
const MILLIS: Duration = Duration::from_millis(1);
const MINUTE: Duration = Duration::from_secs(60);

fn next_whole_utc_hour() -> Result<SystemTime> {
    let wall_millis = unix_millis(SystemTime::now())?;
    let hour_millis = 3_600_000_i64;
    let aligned = wall_millis - wall_millis.rem_euclid(hour_millis) + hour_millis;
    Ok(UNIX_EPOCH + Duration::from_millis(u64::try_from(aligned)?))
}

struct BeginWritePause {
    entered: Mutex<Option<oneshot::Sender<()>>>,
    resume: Mutex<mpsc::Receiver<()>>,
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for BeginWritePause {
    fn on_close(&self, id: Id, context: LayerContext<'_, S>) {
        let Some(span) = context.span(&id) else {
            return;
        };
        if span.metadata().target() == "sea_orm::database::transaction"
            && span.metadata().name() == "commit"
            && let Some(entered) = self.entered.lock().unwrap().take()
        {
            entered.send(()).unwrap();
            self.resume
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    }
}

async fn sign_in_session(auth: &AuthState) -> Result<Value> {
    credential_body(
        credential_request_with_device(
            auth,
            (
                Method::POST,
                "/me/sessions",
                json!({"method": "password", "login": "alice", "password": PASSWORD}),
                None,
            ),
            Some(SESSION_DEVICE),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await
}

async fn refresh_session(auth: &AuthState, token: &str, expected: StatusCode) -> Result<Value> {
    credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/sign-in/refresh",
                json!({"refresh_token": token}),
                None,
            ),
        )
        .await?,
        expected,
    )
    .await
}

async fn auth_people(auth: &AuthState, token: &str, expected: StatusCode) -> Result<()> {
    credential_body(
        credential_request(auth, (Method::GET, PEOPLE, json!({}), Some(token))).await?,
        expected,
    )
    .await?;
    Ok(())
}

async fn resolve_bearer(resolver: &dyn CallerResolver, token: &str) -> Result<bool> {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse()?);
    Ok(resolver.resolve(&headers).await?.is_some())
}

fn forge_signature(token: &str) -> String {
    let (header_and_claims, signature) = token.rsplit_once('.').unwrap();
    let flipped = if signature.starts_with('A') { 'B' } else { 'A' };
    format!("{header_and_claims}.{flipped}{}", &signature[1..])
}

#[tokio::test]
async fn sign_in_expiry_boundaries_hold_at_the_exact_instant() {
    let mut fixture = Fixture::new().await;
    fixture.config.identity.access_token_lifetime_seconds = 200 * 86_400;
    fixture.config.identity.refresh_token_lifetime_seconds = 200 * 86_400;
    with_auth(&fixture, async |mut auth, source_parts| {
        let base = next_whole_utc_hour()?;
        let clock = Arc::new(SteppedClock::new(base));
        auth.clock = clock.clone() as Arc<dyn Clock>;
        let parts = caller_parts(&fixture, (&auth, &source_parts), auth.org_tenant.clone()).await?;
        let resolver = caller_resolver(&parts, WEB_API_SURFACE)?;
        let options = DatabaseOptions::from_url(
            fixture
                .config
                .database_url
                .clone()
                .ok_or_else(|| anyhow::anyhow!("missing database URL"))?,
        )?;
        let stale_db = Database::connect(&options).await?;
        let mut stale_auth = auth.clone();
        stale_auth.database = stale_db.clone();
        let result = async {
            clock.set(UNIX_EPOCH + Duration::from_secs(1_000_000));
            let past_token = log_in(&auth).await?;
            auth_people(&auth, &past_token, StatusCode::OK).await?;
            assert!(resolve_bearer(resolver.as_ref(), &past_token).await?);
            clock.set(base);
            auth_people(&auth, &past_token, StatusCode::UNAUTHORIZED).await?;
            assert!(!resolve_bearer(resolver.as_ref(), &past_token).await?);
            run_expiry_schedule(&auth, &stale_auth, resolver.as_ref(), &clock, base).await
        }
        .await;
        stale_db.connection().clone().close().await?;
        result
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn run_expiry_schedule(
    auth: &AuthState,
    stale_auth: &AuthState,
    resolver: &dyn CallerResolver,
    clock: &SteppedClock,
    base: SystemTime,
) -> Result<()> {
    let [a1, a2, b, c, d, h] = [
        log_in(auth).await?,
        log_in(auth).await?,
        log_in(auth).await?,
        log_in(auth).await?,
        log_in(auth).await?,
        log_in(auth).await?,
    ];
    let [s1, s2, e, f, g] = [
        sign_in_session(auth).await?,
        sign_in_session(auth).await?,
        sign_in_session(auth).await?,
        sign_in_session(auth).await?,
        sign_in_session(auth).await?,
    ];

    clock.set(base + DAY);
    let e_r1 = refresh_session(auth, e["refresh_token"].as_str().unwrap(), StatusCode::OK).await?;
    let f_replaced = f["refresh_token"].as_str().unwrap().to_owned();
    let f_r1 = refresh_session(auth, &f_replaced, StatusCode::OK).await?;
    let g_replaced = g["refresh_token"].as_str().unwrap().to_owned();
    let g_r1 = refresh_session(auth, &g_replaced, StatusCode::OK).await?;

    clock.set(base + 89 * DAY);
    auth_people(auth, &b, StatusCode::OK).await?;
    assert!(resolve_bearer(resolver, &c).await?);
    let forged_d = forge_signature(&d);
    auth_people(auth, &forged_d, StatusCode::UNAUTHORIZED).await?;
    assert!(!resolve_bearer(resolver, &forged_d).await?);

    overlap_hour_write(auth, stale_auth, clock, base, (&c, &h)).await?;

    assert_cli_expiry_legs(auth, resolver, clock, base, (&a1, &a2, &b, &c, &d, &h)).await?;

    assert_session_expiry_legs(
        auth,
        clock,
        base,
        (&s1, &s2),
        (&e_r1, &f_replaced, &f_r1, &g_replaced, &g_r1),
    )
    .await
}

async fn overlap_hour_write(
    auth: &AuthState,
    stale_auth: &AuthState,
    clock: &SteppedClock,
    base: SystemTime,
    (c, h): (&str, &str),
) -> Result<()> {
    let (entered, observed) = oneshot::channel();
    let (release, resume) = mpsc::channel();
    let dispatch = Dispatch::new(tracing_subscriber::registry().with(BeginWritePause {
        entered: Mutex::new(Some(entered)),
        resume: Mutex::new(resume),
    }));
    let actor = stale_auth.clone();
    let h_stale = h.to_owned();
    let stale = thread::spawn(move || {
        Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(auth_people(&actor, &h_stale, StatusCode::OK).with_subscriber(dispatch))
    });
    timeout(Duration::from_secs(5), observed).await??;

    clock.set(base + 89 * DAY + HOUR);
    auth_people(auth, c, StatusCode::OK).await?;
    auth_people(auth, h, StatusCode::OK).await?;
    let _ = release.send(());
    spawn_blocking(move || {
        stale
            .join()
            .map_err(|_| anyhow::anyhow!("stale thread panicked"))
    })
    .await???;
    Ok(())
}

async fn assert_cli_expiry_legs(
    auth: &AuthState,
    resolver: &dyn CallerResolver,
    clock: &SteppedClock,
    base: SystemTime,
    (a1, a2, b, c, d, h): (&str, &str, &str, &str, &str, &str),
) -> Result<()> {
    clock.set(base + 90 * DAY - MILLIS);
    auth_people(auth, a1, StatusCode::OK).await?;

    clock.set(base + 90 * DAY);
    auth_people(auth, a2, StatusCode::UNAUTHORIZED).await?;
    assert!(!resolve_bearer(resolver, a2).await?);

    clock.set(base + 120 * DAY);
    auth_people(auth, d, StatusCode::UNAUTHORIZED).await?;
    assert!(!resolve_bearer(resolver, d).await?);

    clock.set(base + 178 * DAY);
    assert!(resolve_bearer(resolver, b).await?);

    clock.set(base + 179 * DAY + 30 * MINUTE);
    assert!(resolve_bearer(resolver, c).await?);
    assert!(resolve_bearer(resolver, h).await?);
    Ok(())
}

async fn assert_session_expiry_legs(
    auth: &AuthState,
    clock: &SteppedClock,
    base: SystemTime,
    (s1, s2): (&Value, &Value),
    (e_r1, f_replaced, f_r1, g_replaced, g_r1): (&Value, &str, &Value, &str, &Value),
) -> Result<()> {
    clock.set(base + 400 * DAY - MILLIS);
    refresh_session(auth, s1["refresh_token"].as_str().unwrap(), StatusCode::OK).await?;
    refresh_session(auth, f_replaced, StatusCode::UNAUTHORIZED).await?;
    refresh_session(
        auth,
        f_r1["refresh_token"].as_str().unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await?;

    clock.set(base + 400 * DAY);
    refresh_session(
        auth,
        s2["refresh_token"].as_str().unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    refresh_session(auth, g_replaced, StatusCode::UNAUTHORIZED).await?;
    refresh_session(
        auth,
        g_r1["refresh_token"].as_str().unwrap(),
        StatusCode::OK,
    )
    .await?;

    clock.set(base + 400 * DAY + HOUR);
    refresh_session(
        auth,
        e_r1["refresh_token"].as_str().unwrap(),
        StatusCode::OK,
    )
    .await?;
    Ok(())
}
