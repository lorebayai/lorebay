use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use jsonwebtoken::dangerous::insecure_decode_claims;
use lorebay_audit::{AuditQuery, list_audit_entries};
use lorebay_auth::{
    AuthState, OrgTenant, UsersFileAccounts, delete_account, delete_org_tenant,
    remove_expired_credentials,
};
use lorebay_core::{
    NewSpace, NewTenant, SpaceRole, TenantDetails, TenantKind, TenantSlug, WriteScope,
    add_space_member, create_space_as_owner, create_tenant, delete_tenant, get_space_join_prompt,
    people_in_tenant,
};
use lorebay_jobs::{InProcessLeases, JobRunner, ProcessRole, RunnerSettings, jobs};
use lorebay_storage::{ErasureRegistry, purge_functions};
use lorebay_types::{sha256_hex, unix_millis};
use sea_orm::ConnectionTrait;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::auth_boundary::{
    CREDENTIAL_REDIRECT, CREDENTIAL_VERIFIER, Mounted, PASSWORD, SESSION_DEVICE,
    credential_authorization, credential_body, credential_request, credential_request_with_device,
    log_in, with_auth, with_mounted_users,
};
use crate::helpers::{
    Fixture, Records, TestUsersFileAccountMap, recording_library, write_users_file,
};

use crate::helpers::cli_credentials;

const DAY: Duration = Duration::from_secs(86_400);
const UNUSED_CLIENT_LIFETIME: Duration = Duration::from_secs(7 * 86_400);

#[tokio::test]
async fn deleted_tenant_skips_cleanup_and_keeps_referenced_client() {
    let fixture = Fixture::new().await;
    with_auth(&fixture, async |mut auth, _| {
        let records = Records::default();
        auth.library = recording_library(&fixture, &auth.database, records.clone()).await?;
        let hidden_client = seed_deleted_tenant_rows(&auth).await?;
        let live_bearer = log_in(&auth).await?;
        let live_client = register_client(&auth, "Live Cleanup Client").await?;
        let live_code = approve_code(&auth, &live_client, &live_bearer).await?;
        set_time_by_hash(
            &auth,
            ("oauth_code", "code_hash", "expires_at"),
            &live_code,
            epoch_time()?,
        )
        .await?;
        let live_login = cli_login(&auth).await?;
        set_time_by_hash(
            &auth,
            ("person_sign_in", "refresh_token_hash", "expires_at"),
            live_login["refresh_token"].as_str().unwrap(),
            epoch_time()?,
        )
        .await?;

        records.lock().unwrap().clear();
        let removed = run_cleanup(&auth).await?;
        assert_eq!(removed.authorization_codes, 1);
        assert_eq!(removed.person_sign_ins, 1);
        assert_eq!(removed.unused_clients, 0);

        let committed: Vec<_> = records.lock().unwrap().iter().flatten().cloned().collect();
        let live_tenant = auth.org_tenant.get().context("missing live org")?;
        assert!(
            committed
                .iter()
                .all(|record| record.scope == WriteScope::Tenant(live_tenant.to_owned()))
        );
        assert_eq!(committed.len(), 2);
        assert!(
            read_auth_request(
                &auth,
                &credential_authorization(&auth, &hidden_client),
                &live_bearer
            )
            .await?
        );
        Ok(())
    })
    .await
    .unwrap();
    fixture.close().await;
}

async fn run_cleanup(auth: &AuthState) -> Result<lorebay_auth::RemovedCredentials> {
    Ok(remove_expired_credentials(
        &auth.database,
        &auth.library,
        auth.clock.as_ref(),
        UNUSED_CLIENT_LIFETIME,
        &auth.agent_timers,
    )
    .await?)
}

async fn seed_deleted_tenant_rows(auth: &AuthState) -> Result<String> {
    let deleted_tenant = create_secondary_org(auth, "deleted-org").await?;
    let mut deleted_auth = auth.clone();
    let org_holder = OrgTenant::default();
    org_holder.set(deleted_tenant.clone())?;
    deleted_auth.org_tenant = org_holder;

    let hidden_client = register_client(auth, "Hidden Client").await?;
    expire_client(auth, "Hidden Client", epoch_time()?).await?;
    let del_bearer = log_in(&deleted_auth).await?;
    let mut hidden_input = credential_authorization(&deleted_auth, &hidden_client);
    hidden_input["request"]["resource"] = json!(format!(
        "{}/deleted-org",
        auth.bases.mcp.as_str().trim_end_matches('/')
    ));
    let hidden_code = approve_input(&deleted_auth, hidden_input, &del_bearer).await?;
    set_time_by_hash(
        auth,
        ("oauth_code", "code_hash", "expires_at"),
        &hidden_code,
        epoch_time()?,
    )
    .await?;
    let del_login = cli_login(&deleted_auth).await?;
    set_time_by_hash(
        auth,
        ("person_sign_in", "refresh_token_hash", "expires_at"),
        del_login["refresh_token"].as_str().unwrap(),
        epoch_time()?,
    )
    .await?;
    let registry = ErasureRegistry::new(purge_functions(), Vec::new())?;
    auth.library
        .run_write(async |write| {
            delete_tenant(write, None, &deleted_tenant, TenantKind::Org, &registry).await
        })
        .await?;
    Ok(hidden_client)
}

async fn create_secondary_org(auth: &AuthState, slug: &str) -> Result<String> {
    let tenant_id = Uuid::now_v7().to_string();
    let details = TenantDetails::new(
        "Deleted Org".to_owned(),
        TenantSlug::try_from(slug.to_owned())?,
    )?;
    auth.library
        .run_write(async |write| {
            create_tenant(
                write,
                None,
                NewTenant::builder()
                    .kind(TenantKind::Org)
                    .creator_account_id(None)
                    .id(tenant_id.clone())
                    .details(details)
                    .creator_person_id(None)
                    .build(),
            )
            .await
        })
        .await?;
    let directory = TempDir::new()?;
    let users = write_users_file(directory.path(), "users.json", &["alice"]);
    UsersFileAccounts::load(&users, slug, Arc::new(TestUsersFileAccountMap))
        .await?
        .apply(auth, &tenant_id)
        .await?;
    Ok(tenant_id)
}

pub(super) async fn register_client(auth: &AuthState, name: &str) -> Result<String> {
    let body = credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/oauth/register",
                json!({
                    "client_name": name,
                    "redirect_uris": [CREDENTIAL_REDIRECT],
                    "token_endpoint_auth_method": "none"
                }),
                None,
            ),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(body["client_id"].as_str().unwrap().to_owned())
}

async fn browser_for(auth: &AuthState, bearer: &str) -> Result<String> {
    if insecure_decode_claims::<Value>(bearer)
        .is_ok_and(|claims| claims["kind"].as_str() != Some("person_sign_in"))
    {
        return Ok(bearer.to_owned());
    }
    let namespaces = credential_body(
        credential_request(
            auth,
            (Method::GET, "/namespaces", Value::Null, Some(bearer)),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let username = namespaces["items"][0]["slug"]
        .as_str()
        .context("missing personal namespace slug")?;
    let session = credential_body(
        credential_request_with_device(
            auth,
            (
                Method::POST,
                "/me/sessions",
                json!({"method": "password", "login": username, "password": PASSWORD}),
                None,
            ),
            Some(SESSION_DEVICE),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    Ok(session["access_token"]
        .as_str()
        .context("missing browser token")?
        .to_owned())
}

async fn read_auth_request(auth: &AuthState, input: &Value, bearer: &str) -> Result<bool> {
    let browser = browser_for(auth, bearer).await?;
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (key, value) in input["request"].as_object().context("missing request")? {
        query.append_pair(key, value.as_str().context("non-string parameter")?);
    }
    let path = format!("/me/sign-in-requests/authorize?{}", query.finish());
    let response =
        credential_request(auth, (Method::GET, &path, Value::Null, Some(&browser))).await?;
    Ok(response.status() == StatusCode::OK)
}

pub(super) async fn approve_code(auth: &AuthState, client: &str, bearer: &str) -> Result<String> {
    let input = credential_authorization(auth, client);
    approve_input(auth, input, bearer).await
}

async fn approve_input(auth: &AuthState, input: Value, bearer: &str) -> Result<String> {
    let browser = browser_for(auth, bearer).await?;
    anyhow::ensure!(
        read_auth_request(auth, &input, &browser).await?,
        "consent request read failed"
    );
    let body = credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                &format!(
                    "/namespaces/{}/sign-ins",
                    input["request"]["resource"]
                        .as_str()
                        .context("missing resource")?
                        .rsplit('/')
                        .next()
                        .context("missing namespace")?
                ),
                input,
                Some(&browser),
            ),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    let redirect = Url::parse(body["redirect"].as_str().unwrap())?;
    Ok(redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .context("missing code")?
        .1
        .into_owned())
}

pub(super) async fn exchange_code(auth: &AuthState, client: &str, code: &str) -> Result<Value> {
    credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/oauth/token",
                json!({
                    "grant_type": "authorization_code",
                    "client_id": client,
                    "code": code,
                    "redirect_uri": CREDENTIAL_REDIRECT,
                    "code_verifier": CREDENTIAL_VERIFIER
                }),
                None,
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

pub(super) async fn sign_in_session(auth: &AuthState) -> Result<Value> {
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

async fn cli_login(auth: &AuthState) -> Result<Value> {
    cli_credentials(auth, "alice").await
}

async fn refresh_oauth(auth: &AuthState, client: &str, refresh_token: &str) -> Result<Value> {
    credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/oauth/token",
                json!({
                    "grant_type": "refresh_token",
                    "client_id": client,
                    "refresh_token": refresh_token
                }),
                None,
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await
}

pub(super) async fn set_time_by_hash(
    auth: &AuthState,
    (table, hash_col, time_col): (&str, &str, &str),
    raw: &str,
    when: DateTimeWithTimeZone,
) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    let updated = tx
        .execute(
            Query::update()
                .table(Alias::new(table))
                .value(Alias::new(time_col), when)
                .and_where(Expr::col(Alias::new(hash_col)).eq(sha256_hex(raw))),
        )
        .await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(updated.rows_affected(), 1, "{table}");
    Ok(())
}

async fn expire_client(
    auth: &AuthState,
    client_name: &str,
    when: DateTimeWithTimeZone,
) -> Result<()> {
    let tx = auth.database.begin_write().await?;
    let updated = tx
        .execute(
            Query::update()
                .table(Alias::new("oauth_client"))
                .value(Alias::new("created_at"), when)
                .and_where(Expr::col(Alias::new("client_name")).eq(client_name)),
        )
        .await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(updated.rows_affected(), 1);
    Ok(())
}

fn epoch_time() -> Result<DateTimeWithTimeZone> {
    Ok("1970-01-01T00:00:00+00:00".parse()?)
}

pub(super) async fn age_rotated_at(auth: &AuthState, prior_refresh: &str) -> Result<()> {
    set_time_by_hash(
        auth,
        ("refresh_token_history", "token_hash", "rotated_at"),
        prior_refresh,
        timestamp_from(auth.clock.now() - Duration::from_secs(15))?,
    )
    .await
}

pub(super) fn timestamp_from(time: SystemTime) -> Result<DateTimeWithTimeZone> {
    let millis = unix_millis(time)?;
    let seconds = millis.div_euclid(1000);
    let nanos = u32::try_from(millis.rem_euclid(1000) * 1_000_000)?;
    Ok(DateTimeUtc::from_timestamp(seconds, nanos)
        .context("timestamp out of range")?
        .fixed_offset())
}

struct AgentRetentionSeed {
    team_id: Uuid,
    alice_id: Uuid,
    alpha_id: Uuid,
    beta_id: Uuid,
    prompt: lorebay_core::SpaceJoinPrompt,
    sid_expired: Uuid,
    sid_younger: String,
    sid_live: String,
    client_expired: String,
    client_never_auth: String,
    client_younger: String,
    client_live: String,
    expired_audit_id: Uuid,
    stale_audit_id: Uuid,
}

#[tokio::test]
async fn agent_sign_in_retention_sweeps_children_clients_and_audit() -> Result<()> {
    let mut fixture = Fixture::new().await;
    fixture.config.audit = true;
    fixture.config.identity.agent_sign_in_rate_limit = 50;
    let seed = seed_agent_retention_case(&fixture).await?;

    fixture.config.timers.sign_in_retention = Duration::from_secs(3_600);
    fixture.config.timers.oauth_client_unused = UNUSED_CLIENT_LIFETIME;
    with_auth(&fixture, async |auth, _| {
        verify_after_sweep(&auth, &seed).await
    })
    .await?;

    fixture.config.timers.sign_in_retention = Duration::from_secs(3_650 * 86_400);
    with_auth(&fixture, async |auth, _| {
        verify_widened_retention_readback(&auth, &seed).await
    })
    .await?;
    fixture.close().await;
    Ok(())
}

async fn team_get(auth: &AuthState, bearer: &str, path: &str) -> Result<Value> {
    credential_body(
        credential_request(auth, (Method::GET, path, Value::Null, Some(bearer))).await?,
        StatusCode::OK,
    )
    .await
}

async fn team_post(auth: &AuthState, bearer: &str, path: &str, body: Value) -> Result<Value> {
    credential_body(
        credential_request(auth, (Method::POST, path, body, Some(bearer))).await?,
        StatusCode::OK,
    )
    .await
}

async fn verify_widened_retention_readback(
    auth: &AuthState,
    seed: &AgentRetentionSeed,
) -> Result<()> {
    assert_sign_in_status(auth, &seed.sid_expired.to_string(), StatusCode::NOT_FOUND).await?;
    let bearer = log_in(auth).await?;
    let list = team_get(auth, &bearer, "/namespaces/team/sign-ins?limit=50").await?;
    let ids: Vec<&str> = list["items"]
        .as_array()
        .context("sign-ins list")?
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert!(!ids.contains(&seed.sid_expired.to_string().as_str()));
    assert!(ids.contains(&seed.sid_younger.as_str()));
    let younger = team_get(
        auth,
        &bearer,
        &format!("/namespaces/team/sign-ins/{}", seed.sid_younger),
    )
    .await?;
    assert!(
        younger["agents"]
            .as_array()
            .context("younger agents")?
            .iter()
            .any(|agent| agent["id"] == seed.beta_id.to_string())
    );
    let beta = team_get(
        auth,
        &bearer,
        &format!("/namespaces/team/agents/{}", seed.beta_id),
    )
    .await?;
    assert!(
        beta["sign_ins"]
            .as_array()
            .context("beta sign_ins")?
            .iter()
            .any(|row| row["id"] == seed.sid_younger)
    );
    Ok(())
}

async fn seed_agent_retention_case(fixture: &Fixture) -> Result<AgentRetentionSeed> {
    let mut out = None;
    with_auth(fixture, async |auth, _| {
        let bearer = log_in(&auth).await?;
        let team_str = auth.org_tenant.get().context("missing team")?.to_owned();
        let team_id = Uuid::parse_str(&team_str)?;
        let alice = people_in_tenant(auth.database.connection(), &team_str)
            .await?
            .into_iter()
            .find(|person| person.username == "alice")
            .context("missing alice person")?;
        let prompt = create_team_space_prompt(&auth, &team_str, &alice.id, "Team", "team").await?;
        let (sid_expired, client_expired, alpha_id, expired_audit_id) =
            seed_expired_sign_in(&auth, &bearer, team_id, &prompt).await?;
        let (sid_younger, client_younger, beta_id, stale_audit_id) =
            seed_younger_sign_in(&auth, &bearer, team_id, &prompt).await?;
        let client_never_auth = register_client(&auth, "Sweep Never Auth Client").await?;
        let (sid_live, client_live, _, _) =
            connect_team_client(&auth, &bearer, "Sweep Live Client").await?;
        backdate_retention_seed(
            &auth,
            sid_expired,
            &sid_younger,
            (expired_audit_id, stale_audit_id),
        )
        .await?;
        out = Some(AgentRetentionSeed {
            team_id,
            alice_id: Uuid::parse_str(&alice.id)?,
            alpha_id,
            beta_id,
            prompt,
            sid_expired,
            sid_younger,
            sid_live,
            client_expired,
            client_never_auth,
            client_younger,
            client_live,
            expired_audit_id,
            stale_audit_id,
        });
        Ok(())
    })
    .await?;
    out.context("retention seed missing")
}

fn team_caller(
    team_id: &str,
    person_id: &str,
    org_role: lorebay_core::OrgRole,
) -> lorebay_core::Caller {
    lorebay_core::Caller {
        sign_in_device: None,
        account_id: None,
        person_id: person_id.to_owned(),
        person_sign_in_id: None,
        tenant_id: team_id.to_owned(),
        agent: None,
        agent_sign_in_id: None,
        agent_session_key: None,
        channel: None,
        tenant_kind: TenantKind::Org,
        org_role: Some(org_role),
    }
}

async fn create_team_space_prompt(
    auth: &AuthState,
    team_id: &str,
    person_id: &str,
    name: &str,
    slug: &str,
) -> Result<lorebay_core::SpaceJoinPrompt> {
    let caller = team_caller(team_id, person_id, lorebay_core::OrgRole::Member);
    create_space_as_owner(&auth.library, &caller, NewSpace::new(name.into(), None)?).await?;
    Ok(get_space_join_prompt(&auth.library, &caller, slug).await?)
}

async fn connect_team_client(
    auth: &AuthState,
    bearer: &str,
    name: &str,
) -> Result<(String, String, String, Value)> {
    let client = register_client(auth, name).await?;
    let code = approve_code(auth, &client, bearer).await?;
    let tokens = exchange_code(auth, &client, &code).await?;
    let list = team_get(auth, bearer, "/namespaces/team/sign-ins?limit=50").await?;
    let sid = list["items"]
        .as_array()
        .context("sign-ins items")?
        .iter()
        .find(|item| item["client_id"] == client)
        .and_then(|item| item["id"].as_str())
        .context("missing sign-in id")?
        .to_owned();
    Ok((sid, client, code, tokens))
}

async fn seed_sign_in_with_dependents(
    auth: &AuthState,
    bearer: &str,
    team_id: Uuid,
    prompt: &lorebay_core::SpaceJoinPrompt,
    (client_name, agent_name, pending_name): (&str, &str, &str),
) -> Result<(Uuid, String, Uuid, Uuid)> {
    let (sid_str, client, orig_code, orig_tokens) =
        connect_team_client(auth, bearer, client_name).await?;
    let sid = Uuid::parse_str(&sid_str)?;
    let orig_refresh = orig_tokens["refresh_token"]
        .as_str()
        .context("agent refresh")?
        .to_owned();
    let rotated = refresh_oauth(auth, &client, &orig_refresh).await?;
    let agent_bearer = rotated["access_token"].as_str().context("rotated bearer")?;
    let joined = join_team_space(auth, agent_bearer, prompt, agent_name, StatusCode::OK).await?;
    let agent_id = joined["agent"]["id"]
        .as_str()
        .context("agent id")?
        .to_owned();
    team_get(
        auth,
        agent_bearer,
        &format!("/namespaces/team/agents/{agent_id}/session-start"),
    )
    .await?;
    team_get(
        auth,
        agent_bearer,
        &format!(
            "/namespaces/team/session-start?agent_id={agent_id}&session_id=s-retention&space={}",
            prompt.space.id
        ),
    )
    .await?;
    join_team_space_body(
        auth,
        agent_bearer,
        &prompt.space.id,
        json!({"name": pending_name, "code": prompt.join_code, "new_agent": true}),
        StatusCode::ACCEPTED,
    )
    .await?;
    let audit_id = wait_for_member_joined_audit(auth, team_id, sid).await?;
    disconnect_agent(auth, bearer, &agent_id).await?;
    assert_ended_grants_rejected_and_reason_kept(
        auth,
        bearer,
        (&client, &orig_code, &orig_refresh),
        &sid_str,
    )
    .await?;
    Ok((sid, client, Uuid::parse_str(&agent_id)?, audit_id))
}

async fn assert_ended_grants_rejected_and_reason_kept(
    auth: &AuthState,
    bearer: &str,
    (client, orig_code, orig_refresh): (&str, &str, &str),
    sid: &str,
) -> Result<()> {
    // Disconnected sign-in rejects replayed grants (deleted on disconnect via
    // end_connections) and preserves ending.reason.
    for grant in [
        json!({
            "grant_type": "authorization_code",
            "client_id": client,
            "code": orig_code,
            "redirect_uri": CREDENTIAL_REDIRECT,
            "code_verifier": CREDENTIAL_VERIFIER,
        }),
        json!({
            "grant_type": "refresh_token",
            "client_id": client,
            "refresh_token": orig_refresh,
        }),
    ] {
        let body = credential_body(
            credential_request(auth, (Method::POST, "/oauth/token", grant, None)).await?,
            StatusCode::BAD_REQUEST,
        )
        .await?;
        assert_eq!(body["error"], "invalid_grant");
    }
    let sign_in = credential_body(
        credential_request(
            auth,
            (
                Method::GET,
                &format!("/namespaces/team/sign-ins/{sid}"),
                Value::Null,
                Some(bearer),
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(sign_in["ending"]["reason"], "agent_disconnected");
    Ok(())
}

async fn seed_expired_sign_in(
    auth: &AuthState,
    bearer: &str,
    team_id: Uuid,
    prompt: &lorebay_core::SpaceJoinPrompt,
) -> Result<(Uuid, String, Uuid, Uuid)> {
    seed_sign_in_with_dependents(
        auth,
        bearer,
        team_id,
        prompt,
        ("Sweep Expired Client", "Alpha", "Gamma"),
    )
    .await
}

async fn seed_younger_sign_in(
    auth: &AuthState,
    bearer: &str,
    team_id: Uuid,
    prompt: &lorebay_core::SpaceJoinPrompt,
) -> Result<(String, String, Uuid, Uuid)> {
    let (sid, client, beta_id, stale_audit_id) = seed_sign_in_with_dependents(
        auth,
        bearer,
        team_id,
        prompt,
        ("Sweep Younger Client", "Beta", "Delta"),
    )
    .await?;
    Ok((sid.to_string(), client, beta_id, stale_audit_id))
}

async fn join_team_space(
    auth: &AuthState,
    bearer: &str,
    prompt: &lorebay_core::SpaceJoinPrompt,
    name: &str,
    status: StatusCode,
) -> Result<Value> {
    join_team_space_body(
        auth,
        bearer,
        &prompt.space.id,
        json!({"name": name, "code": prompt.join_code}),
        status,
    )
    .await
}

async fn join_team_space_body(
    auth: &AuthState,
    bearer: &str,
    space_id: &str,
    body: Value,
    status: StatusCode,
) -> Result<Value> {
    credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                &format!("/namespaces/team/spaces/{space_id}/join"),
                body,
                Some(bearer),
            ),
        )
        .await?,
        status,
    )
    .await
}

async fn disconnect_agent(auth: &AuthState, bearer: &str, agent_id: &str) -> Result<()> {
    credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                &format!("/namespaces/team/agents/{agent_id}/disconnect"),
                json!({"confirm": true}),
                Some(bearer),
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(())
}

async fn wait_for_member_joined_audit(auth: &AuthState, team_id: Uuid, sid: Uuid) -> Result<Uuid> {
    // Any open write transaction on the shared Postgres server, such as another scenario's
    // DROP DATABASE, holds the audit consumer behind the log's committed prefix until it ends.
    timeout(Duration::from_secs(60), async {
        loop {
            let entries = list_audit_entries(
                auth.database.connection(),
                &AuditQuery::builder()
                    .tenant_id(team_id)
                    .limit(100_u64)
                    .build(),
            )
            .await?
            .items;
            if let Some(entry) = entries
                .into_iter()
                .find(|entry| entry.kind == "member.joined" && entry.actor_sign_in_id == Some(sid))
            {
                return Ok::<Uuid, anyhow::Error>(entry.event_id);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await?
}

async fn backdate_retention_seed(
    auth: &AuthState,
    sid_expired: Uuid,
    sid_younger: &str,
    (expired_audit_id, stale_audit_id): (Uuid, Uuid),
) -> Result<()> {
    let now = auth.clock.now();
    let two_hours_ago = timestamp_from(now - Duration::from_secs(7_200))?;
    let thirty_min_ago = timestamp_from(now - Duration::from_secs(1_800))?;
    let past_400d = timestamp_from(now - 401 * DAY)?;
    let epoch = epoch_time()?;
    set_table_time(
        auth,
        ("agent_sign_in", "ended_at"),
        sid_expired,
        two_hours_ago,
    )
    .await?;
    set_table_time(
        auth,
        ("agent_sign_in", "ended_at"),
        Uuid::parse_str(sid_younger)?,
        thirty_min_ago,
    )
    .await?;
    set_table_time(
        auth,
        ("audit_event", "occurred_at"),
        expired_audit_id,
        two_hours_ago,
    )
    .await?;
    set_table_time(
        auth,
        ("audit_event", "occurred_at"),
        stale_audit_id,
        past_400d,
    )
    .await?;
    let tx = auth.database.begin_write().await?;
    tx.execute(
        Query::update()
            .table(Alias::new("oauth_client"))
            .value(Alias::new("created_at"), epoch)
            .and_where(Expr::col(Alias::new("client_name")).is_in([
                "Sweep Expired Client",
                "Sweep Never Auth Client",
                "Sweep Younger Client",
                "Sweep Live Client",
            ])),
    )
    .await?;
    auth.database.commit_write(tx).await?;
    Ok(())
}

async fn set_table_time(
    auth: &AuthState,
    (table, time_col): (&str, &str),
    id: Uuid,
    when: DateTimeWithTimeZone,
) -> Result<()> {
    let id_col = if table == "audit_event" {
        "event_id"
    } else {
        "id"
    };
    let tx = auth.database.begin_write().await?;
    let updated = tx
        .execute(
            Query::update()
                .table(Alias::new(table))
                .value(Alias::new(time_col), when)
                .and_where(Expr::col(Alias::new(id_col)).eq(id)),
        )
        .await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(updated.rows_affected(), 1, "{table}");
    Ok(())
}

async fn verify_after_sweep(auth: &AuthState, seed: &AgentRetentionSeed) -> Result<()> {
    let bearer = log_in(auth).await?;
    // Another scenario's transaction on the shared Postgres server can hold back the audit projection.
    timeout(Duration::from_secs(60), async {
        loop {
            let response = credential_request(
                auth,
                (
                    Method::GET,
                    &format!("/namespaces/team/sign-ins/{}", seed.sid_expired),
                    Value::Null,
                    Some(&bearer),
                ),
            )
            .await?;
            let entries = list_audit_entries(
                auth.database.connection(),
                &AuditQuery::builder()
                    .tenant_id(seed.team_id)
                    .limit(100_u64)
                    .build(),
            )
            .await?
            .items;
            let stale_gone = entries
                .iter()
                .all(|entry| entry.event_id != seed.stale_audit_id);
            if response.status() == StatusCode::NOT_FOUND && stale_gone {
                return Ok::<(), anyhow::Error>(());
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await??;
    let removed = run_cleanup(auth).await?;
    assert_eq!(removed.unused_clients, 1);
    assert_cleanup_clients_and_audit(auth, &bearer, seed).await
}

async fn assert_cleanup_clients_and_audit(
    auth: &AuthState,
    bearer: &str,
    seed: &AgentRetentionSeed,
) -> Result<()> {
    assert!(
        !read_auth_request(
            auth,
            &credential_authorization(auth, &seed.client_never_auth),
            bearer
        )
        .await?
    );
    let agent_path = format!("/namespaces/team/agents/{}", seed.alpha_id);
    let before_reconnect = team_get(auth, bearer, &agent_path).await?;
    assert!(
        before_reconnect["sign_ins"]
            .as_array()
            .context("alpha sign_ins")?
            .is_empty()
    );
    for client in [
        &seed.client_expired,
        &seed.client_younger,
        &seed.client_live,
    ] {
        assert!(read_auth_request(auth, &credential_authorization(auth, client), bearer).await?);
    }
    let reconnect_code = approve_code(auth, &seed.client_expired, bearer).await?;
    let reconnect_tokens = exchange_code(auth, &seed.client_expired, &reconnect_code).await?;
    verify_alpha_reconnect_after_link_sweep(auth, bearer, seed, &reconnect_tokens).await?;
    assert_sign_in_status(auth, &seed.sid_younger, StatusCode::OK).await?;
    assert_sign_in_status(auth, &seed.sid_live, StatusCode::OK).await?;
    let entries = list_audit_entries(
        auth.database.connection(),
        &AuditQuery::builder()
            .tenant_id(seed.team_id)
            .limit(100_u64)
            .build(),
    )
    .await?
    .items;
    let retained = entries
        .iter()
        .find(|entry| entry.event_id == seed.expired_audit_id)
        .context("2h audit entry must stay before 400d")?;
    assert_eq!(retained.actor_person_id, Some(seed.alice_id));
    assert_eq!(retained.actor_agent_id, Some(seed.alpha_id));
    assert_eq!(retained.actor_sign_in_id, Some(seed.sid_expired));
    Ok(())
}

async fn verify_alpha_reconnect_after_link_sweep(
    auth: &AuthState,
    bearer: &str,
    seed: &AgentRetentionSeed,
    reconnect_tokens: &Value,
) -> Result<()> {
    let recon_bearer = reconnect_tokens["access_token"]
        .as_str()
        .context("recon bearer")?;
    join_team_space(
        auth,
        recon_bearer,
        &seed.prompt,
        "Alpha",
        StatusCode::CONFLICT,
    )
    .await?;
    let waiting = join_team_space(
        auth,
        recon_bearer,
        &seed.prompt,
        "Alpha",
        StatusCode::ACCEPTED,
    )
    .await?;
    let short_tok = waiting["short_link"]
        .as_str()
        .context("short_link")?
        .rsplit('/')
        .next()
        .context("short_tok")?;
    let link = team_get(auth, bearer, &format!("/namespaces/team/links/{short_tok}")).await?;
    assert_eq!(link["kind"], "consent_hand_off");
    let req_id = link["request"].as_str().context("request")?.to_owned();
    let session = sign_in_session(auth).await?;
    let browser = session["access_token"].as_str().context("alice browser")?;
    let details = team_get(auth, browser, &format!("/me/sign-in-requests/{req_id}")).await?;
    assert_eq!(details["kind"], "second_sign_in");
    assert_eq!(details["agent"]["id"], seed.alpha_id.to_string());
    assert!(details.get("sign_in").is_none());
    let confirmed = team_post(
        auth,
        browser,
        "/namespaces/team/sign-ins",
        json!({
            "request": req_id,
            "decision": "connect",
            "agent": seed.alpha_id.to_string(),
            "name": "Alpha",
            "posts": false,
        }),
    )
    .await?;
    assert_eq!(confirmed["join"]["agent"]["id"], seed.alpha_id.to_string());
    let recon_sid = confirmed["sign_in"]["id"]
        .as_str()
        .context("recon_sid")?
        .to_owned();
    assert_agent_sign_in_ids(auth, bearer, seed.alpha_id, &[&recon_sid]).await
}

async fn assert_agent_sign_in_ids(
    auth: &AuthState,
    bearer: &str,
    agent_id: Uuid,
    expected: &[&str],
) -> Result<()> {
    let after = team_get(auth, bearer, &format!("/namespaces/team/agents/{agent_id}")).await?;
    let sids: Vec<&str> = after["sign_ins"]
        .as_array()
        .context("after sign_ins")?
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert_eq!(sids, expected);
    Ok(())
}

async fn assert_sign_in_status(auth: &AuthState, sid: &str, expected: StatusCode) -> Result<()> {
    let bearer = log_in(auth).await?;
    let response = credential_request(
        auth,
        (
            Method::GET,
            &format!("/namespaces/team/sign-ins/{sid}"),
            Value::Null,
            Some(&bearer),
        ),
    )
    .await?;
    assert_eq!(response.status(), expected, "sign-in {sid}");
    Ok(())
}

#[tokio::test]
async fn org_deletion_account_deletion_and_departure_precedence() -> Result<()> {
    let mut fixture = Fixture::new().await;
    fixture.config.audit = true;
    let mut account_check = None;
    with_mounted_users(
        &fixture,
        &["alice", "bob"],
        ProcessRole::Work,
        Vec::new(),
        async |mounted| {
            verify_org_departure_keeps_sign_in_and_audit(&fixture, &mounted).await?;
            verify_org_deletion_removes_agent_sign_ins_immediately(&mounted.auth).await?;
            let alice_account = *mounted.accounts.get("alice").context("alice account")?;
            account_check = Some((mounted.auth, alice_account));
            Ok(())
        },
    )
    .await?;
    let (auth, alice_account) = account_check.context("missing mounted account state")?;
    // Run the deletion-start marker refusal check after stopping Work jobs so AccountChangeJob
    // cannot asynchronously purge the account before the marker refusal is observed.
    verify_account_deletion_refuses_personal_sign_ins(&auth, alice_account).await?;
    fixture.close().await;
    Ok(())
}

async fn verify_org_departure_keeps_sign_in_and_audit(
    fixture: &Fixture,
    mounted: &Mounted,
) -> Result<()> {
    let auth = &mounted.auth;
    let _ = cli_credentials(auth, "alice").await?;
    let bob = cli_credentials(auth, "bob").await?["access_token"]
        .as_str()
        .context("bob")?
        .to_owned();
    let team_str = auth.org_tenant.get().context("team")?.to_owned();
    let team_id = Uuid::parse_str(&team_str)?;
    let people = people_in_tenant(auth.database.connection(), &team_str).await?;
    let alice_person = people
        .iter()
        .find(|p| p.username == "alice")
        .context("alice")?
        .id
        .clone();
    // Users-file mode seeds all users as members without an admin-promotion API endpoint.
    super::writes::promote_admin(fixture, &alice_person).await;
    let bob_person = people
        .iter()
        .find(|p| p.username == "bob")
        .context("bob")?
        .id
        .clone();
    let prompt =
        create_team_space_prompt(auth, &team_str, &alice_person, "Bob Work", "bob-work").await?;
    let alice_caller = team_caller(&team_str, &alice_person, lorebay_core::OrgRole::Admin);
    add_space_member(
        &auth.library,
        &alice_caller,
        "bob-work",
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let (sid_bob, _, _, bob_tokens) = connect_team_client(auth, &bob, "Bob Depart Client").await?;
    let bob_agent = bob_tokens["access_token"].as_str().context("bob agent")?;
    let joined = join_team_space(auth, bob_agent, &prompt, "Bob Agent", StatusCode::OK).await?;
    let bob_agent_id = joined["agent"]["id"]
        .as_str()
        .context("bob agent id")?
        .to_owned();
    let audit_id = wait_for_member_joined_audit(auth, team_id, Uuid::parse_str(&sid_bob)?).await?;
    disconnect_agent(auth, &bob, &bob_agent_id).await?;
    verify_live_sponsor_departure_and_aged_sweep(
        (fixture, mounted, &team_str),
        (&bob, &bob_person, team_id),
        (&prompt, &sid_bob, audit_id),
    )
    .await
}

async fn verify_live_sponsor_departure_and_aged_sweep(
    (fixture, mounted, team_str): (&Fixture, &Mounted, &str),
    (bob, bob_person, team_id): (&str, &str, Uuid),
    (prompt, sid_bob, audit_id): (&lorebay_core::SpaceJoinPrompt, &str, Uuid),
) -> Result<()> {
    let auth = &mounted.auth;
    let admin_bearer = log_in(auth).await?;
    let (sid_control, _, _, _) =
        connect_team_client(auth, &admin_bearer, "Departure Sweep Control").await?;
    team_post(
        auth,
        &admin_bearer,
        &format!("/namespaces/team/sign-ins/{sid_control}/disconnect"),
        json!({"confirm": true}),
    )
    .await?;
    let (sid_live, _, _, live_tokens) = connect_team_client(auth, bob, "Bob Live Depart").await?;
    let live_bearer = live_tokens["access_token"]
        .as_str()
        .context("live bearer")?;
    let live_joined =
        join_team_space(auth, live_bearer, prompt, "Bob Live", StatusCode::OK).await?;
    let bob_live_id = live_joined["agent"]["id"]
        .as_str()
        .context("bob live id")?
        .to_owned();
    let live_audit_id =
        wait_for_member_joined_audit(auth, team_id, Uuid::parse_str(&sid_live)?).await?;
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    UsersFileAccounts::load(&users, "team", Arc::new(mounted.map.clone()))
        .await?
        .apply(auth, team_str)
        .await?;
    assert_sign_in_status(auth, sid_bob, StatusCode::OK).await?;
    let departed = team_get(
        auth,
        &admin_bearer,
        &format!("/namespaces/team/sign-ins/{sid_live}"),
    )
    .await?;
    assert!(departed["ending"] != Value::Null);
    verify_widened_departure_sweep(
        auth,
        &admin_bearer,
        (&sid_live, &sid_control, sid_bob),
        &bob_live_id,
    )
    .await?;
    assert_departure_audit_attribution(
        auth,
        team_id,
        (audit_id, live_audit_id),
        (bob_person, &bob_live_id, &sid_live),
    )
    .await
}

async fn verify_widened_departure_sweep(
    auth: &AuthState,
    admin_bearer: &str,
    (sid_live, sid_control, sid_bob): (&str, &str, &str),
    bob_live_id: &str,
) -> Result<()> {
    let past_retention = timestamp_from(auth.clock.now() - 31 * DAY)?;
    for sid in [sid_live, sid_control] {
        set_table_time(
            auth,
            ("agent_sign_in", "ended_at"),
            Uuid::parse_str(sid)?,
            past_retention,
        )
        .await?;
    }
    let mut widened = auth.clone();
    widened.agent_timers.retention = Duration::from_secs(3_650 * 86_400);
    assert_sign_in_status(&widened, sid_live, StatusCode::OK).await?;
    assert_sign_in_status(&widened, sid_control, StatusCode::OK).await?;
    run_departure_retention_sweep(&widened, auth, sid_control, sid_live).await?;
    assert_sign_in_status(&widened, sid_live, StatusCode::NOT_FOUND).await?;
    assert_sign_in_status(&widened, sid_bob, StatusCode::OK).await?;
    assert_agent_sign_in_ids(&widened, admin_bearer, Uuid::parse_str(bob_live_id)?, &[]).await
}

async fn run_departure_retention_sweep(
    widened: &AuthState,
    auth: &AuthState,
    sid_control: &str,
    sid_live: &str,
) -> Result<()> {
    let leases: Arc<dyn lorebay_jobs::JobLeases> = Arc::new(InProcessLeases::default());
    let settings = RunnerSettings::builder()
        .database(auth.database.clone())
        .leases(leases)
        .roles(vec![ProcessRole::Work])
        .parts(Arc::default())
        .build();
    let runner = JobRunner::start(
        settings,
        jobs(
            lorebay_auth::retention_rules(&auth.config, auth.agent_timers.retention),
            auth.clock.clone(),
        ),
    )
    .await?;
    let swept = timeout(Duration::from_secs(10), async {
        let admin_bearer = log_in(widened).await?;
        loop {
            let control_gone = credential_request(
                widened,
                (
                    Method::GET,
                    &format!("/namespaces/team/sign-ins/{sid_control}"),
                    Value::Null,
                    Some(&admin_bearer),
                ),
            )
            .await?
            .status()
                == StatusCode::NOT_FOUND;
            let live_gone = credential_request(
                widened,
                (
                    Method::GET,
                    &format!("/namespaces/team/sign-ins/{sid_live}"),
                    Value::Null,
                    Some(&admin_bearer),
                ),
            )
            .await?
            .status()
                == StatusCode::NOT_FOUND;
            if control_gone && live_gone {
                return Ok::<(), anyhow::Error>(());
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    runner.stop().await;
    swept?
}

async fn assert_departure_audit_attribution(
    auth: &AuthState,
    team_id: Uuid,
    (audit_id, live_audit_id): (Uuid, Uuid),
    (bob_person, bob_live_id, sid_live): (&str, &str, &str),
) -> Result<()> {
    let entries = list_audit_entries(
        auth.database.connection(),
        &AuditQuery::builder()
            .tenant_id(team_id)
            .limit(100_u64)
            .build(),
    )
    .await?
    .items;
    assert!(entries.iter().any(|entry| entry.event_id == audit_id));
    let retained = entries
        .iter()
        .find(|entry| entry.event_id == live_audit_id)
        .context("live departure audit must survive after sweep")?;
    assert_eq!(retained.actor_person_id, Some(Uuid::parse_str(bob_person)?));
    assert_eq!(retained.actor_agent_id, Some(Uuid::parse_str(bob_live_id)?));
    assert_eq!(retained.actor_sign_in_id, Some(Uuid::parse_str(sid_live)?));
    Ok(())
}

async fn verify_org_deletion_removes_agent_sign_ins_immediately(auth: &AuthState) -> Result<()> {
    let org_id = create_secondary_org(auth, "deleted-sign-in-org").await?;
    let mut org_auth = auth.clone();
    let holder = OrgTenant::default();
    holder.set(org_id.clone())?;
    org_auth.org_tenant = holder;
    let bearer = cli_credentials(&org_auth, "alice").await?["access_token"]
        .as_str()
        .context("org alice")?
        .to_owned();
    let client = register_client(auth, "Deleted Org Agent").await?;
    let mut input = credential_authorization(&org_auth, &client);
    input["request"]["resource"] = json!(format!(
        "{}/deleted-sign-in-org",
        auth.bases.mcp.as_str().trim_end_matches('/')
    ));
    let code = approve_input(&org_auth, input, &bearer).await?;
    let tokens = exchange_code(&org_auth, &client, &code).await?;
    let agent_bearer = tokens["access_token"]
        .as_str()
        .context("org agent bearer")?;
    credential_body(
        credential_request(
            &org_auth,
            (
                Method::GET,
                "/namespaces/deleted-sign-in-org/session-start",
                Value::Null,
                Some(agent_bearer),
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    delete_org_tenant(auth, None, &org_id).await?;
    let purged = credential_body(
        credential_request(
            &org_auth,
            (
                Method::GET,
                "/namespaces/deleted-sign-in-org/session-start",
                Value::Null,
                Some(agent_bearer),
            ),
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(purged["code"], "auth.unauthorized");
    let refresh = json!({"grant_type": "refresh_token", "client_id": client, "refresh_token": tokens["refresh_token"]});
    let refused = credential_body(
        credential_request(&org_auth, (Method::POST, "/oauth/token", refresh, None)).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(refused["error"], "invalid_grant");
    Ok(())
}

async fn verify_account_deletion_refuses_personal_sign_ins(
    auth: &AuthState,
    account_id: Uuid,
) -> Result<()> {
    let session = sign_in_session(auth).await?;
    let bearer = session["access_token"]
        .as_str()
        .context("alice browser")?
        .to_owned();
    let client = register_client(auth, "Personal Delete Agent").await?;
    let mut input = credential_authorization(auth, &client);
    input["request"]["resource"] = json!(format!(
        "{}/alice",
        auth.bases.mcp.as_str().trim_end_matches('/')
    ));
    let code = approve_input(auth, input, &bearer).await?;
    let tokens = exchange_code(auth, &client, &code).await?;
    let agent_bearer = tokens["access_token"]
        .as_str()
        .context("personal agent bearer")?;
    credential_body(
        credential_request(
            auth,
            (
                Method::GET,
                "/namespaces/alice/session-start",
                Value::Null,
                Some(agent_bearer),
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let renewal_bearer = mint_personal_renewal_token(auth, agent_bearer).await?;
    delete_account(auth, account_id).await?;
    verify_deleted_account_refuses_renewal(auth, &renewal_bearer).await?;
    let refused = credential_body(
        credential_request(
            auth,
            (
                Method::GET,
                "/namespaces/alice/session-start",
                Value::Null,
                Some(agent_bearer),
            ),
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(refused["code"], "caller.account_deleted");
    let refresh = json!({"grant_type": "refresh_token", "client_id": client, "refresh_token": tokens["refresh_token"]});
    let refresh_refused = credential_body(
        credential_request(auth, (Method::POST, "/oauth/token", refresh, None)).await?,
        StatusCode::BAD_REQUEST,
    )
    .await?;
    assert_eq!(refresh_refused["error"], "invalid_grant");
    Ok(())
}

async fn mint_personal_renewal_token(auth: &AuthState, agent_bearer: &str) -> Result<String> {
    let minted = credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/namespaces/alice/sign-ins/current/renewal-token",
                json!({}),
                Some(agent_bearer),
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    Ok(minted["renewal_token"]
        .as_str()
        .context("personal renewal bearer")?
        .to_owned())
}

async fn verify_deleted_account_refuses_renewal(
    auth: &AuthState,
    renewal_bearer: &str,
) -> Result<()> {
    let refused = credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/namespaces/alice/sign-ins/current/claim-renewals",
                json!({
                    "task_id": lorebay_core::encode_task_id(Uuid::now_v7()),
                    "session_id": "deleted-account-session",
                }),
                Some(renewal_bearer),
            ),
        )
        .await?,
        StatusCode::UNAUTHORIZED,
    )
    .await?;
    assert_eq!(refused["code"], "caller.account_deleted");
    Ok(())
}
